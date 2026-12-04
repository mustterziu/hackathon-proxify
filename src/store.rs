//! SQLite persistence. A learner is one JSON document: profile plus journey.
//! Queries run on tokio's blocking pool so they never stall the async runtime.

use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, OptionalExtension, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::domain::profile::{Profile, ProfileId};
use crate::domain::progress::Journey;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Learner {
    pub profile: Profile,
    #[serde(default)]
    pub journey: Journey,
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("stored document is not valid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("database task stopped unexpectedly")]
    Task(#[from] tokio::task::JoinError),
}

#[derive(Clone)]
pub struct Store {
    conn: Arc<Mutex<Connection>>,
}

const MIGRATIONS: &[&str] = &["CREATE TABLE learners (
        id TEXT PRIMARY KEY,
        doc TEXT NOT NULL,
        updated_at TEXT NOT NULL DEFAULT (datetime('now'))
     );
     CREATE TABLE notes (
        key TEXT PRIMARY KEY,
        doc TEXT NOT NULL,
        created_at TEXT NOT NULL DEFAULT (datetime('now'))
     );"];

impl Store {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self, StoreError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self, StoreError> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let applied = usize::try_from(version).unwrap_or(0);
        for (i, migration) in (1_i64..).zip(MIGRATIONS).skip(applied) {
            let tx = conn.transaction()?;
            tx.execute_batch(migration)?;
            tx.pragma_update(None, "user_version", i)?;
            tx.commit()?;
        }
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    async fn with_conn<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, StoreError> {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let conn = conn.lock().expect("database lock poisoned");
            f(&conn)
        })
        .await?
    }

    pub async fn save(&self, learner: &Learner) -> Result<(), StoreError> {
        let id = learner.profile.id.to_string();
        let doc = serde_json::to_string(learner)?;
        self.with_conn(move |conn| {
            conn.execute(
                "INSERT INTO learners (id, doc) VALUES (?1, ?2)
                 ON CONFLICT(id) DO UPDATE SET doc = excluded.doc, updated_at = datetime('now')",
                params![id, doc],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn get(&self, id: ProfileId) -> Result<Option<Learner>, StoreError> {
        let id = id.to_string();
        self.with_conn(move |conn| {
            let doc: Option<String> = conn
                .query_row("SELECT doc FROM learners WHERE id = ?1", [id], |r| r.get(0))
                .optional()?;
            Ok(doc.map(|d| serde_json::from_str(&d)).transpose()?)
        })
        .await
    }

    /// Every learner, most recently changed first.
    pub async fn list(&self) -> Result<Vec<Learner>, StoreError> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare("SELECT doc FROM learners ORDER BY updated_at DESC")?;
            let docs = stmt.query_map([], |r| r.get::<_, String>(0))?;
            docs.map(|doc| Ok(serde_json::from_str(&doc?)?)).collect()
        })
        .await
    }

    pub async fn delete(&self, id: ProfileId) -> Result<bool, StoreError> {
        let id = id.to_string();
        self.with_conn(move |conn| {
            conn.execute("DELETE FROM notes WHERE key LIKE ?1 || '/%'", [&id])?;
            Ok(conn.execute("DELETE FROM learners WHERE id = ?1", [&id])? > 0)
        })
        .await
    }

    /// A cached agent answer, such as a step note.
    pub async fn note<T: DeserializeOwned + Send + 'static>(
        &self,
        key: String,
    ) -> Result<Option<T>, StoreError> {
        self.with_conn(move |conn| {
            let doc: Option<String> = conn
                .query_row("SELECT doc FROM notes WHERE key = ?1", [key], |r| r.get(0))
                .optional()?;
            Ok(doc.map(|d| serde_json::from_str(&d)).transpose()?)
        })
        .await
    }

    pub async fn put_note<T: Serialize>(&self, key: String, value: &T) -> Result<(), StoreError> {
        let doc = serde_json::to_string(value)?;
        self.with_conn(move |conn| {
            conn.execute(
                "INSERT OR REPLACE INTO notes (key, doc) VALUES (?1, ?2)",
                params![key, doc],
            )?;
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::profile::Goal;

    fn learner(name: &str) -> Learner {
        Learner {
            profile: Profile::new(
                name,
                Goal::Role {
                    role_id: "backend-go".into(),
                },
            ),
            journey: Journey::default(),
        }
    }

    #[tokio::test]
    async fn saves_lists_and_deletes_learners() {
        let store = Store::in_memory().unwrap();
        let ada = learner("Ada");
        store.save(&ada).await.unwrap();
        store.save(&learner("Grace")).await.unwrap();

        assert_eq!(store.get(ada.profile.id).await.unwrap(), Some(ada.clone()));
        assert_eq!(store.list().await.unwrap().len(), 2);

        let mut renamed = ada.clone();
        renamed.profile.name = "Ada L.".into();
        store.save(&renamed).await.unwrap();
        assert_eq!(store.list().await.unwrap().len(), 2);

        store
            .put_note(format!("{}/step", ada.profile.id), &"note")
            .await
            .unwrap();
        assert!(store.delete(ada.profile.id).await.unwrap());
        assert!(store.get(ada.profile.id).await.unwrap().is_none());
        let note: Option<String> = store
            .note(format!("{}/step", ada.profile.id))
            .await
            .unwrap();
        assert!(note.is_none(), "notes go with the learner");
    }

    #[tokio::test]
    async fn migrations_run_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bridge.db");
        let store = Store::open(&path).unwrap();
        store.save(&learner("Ada")).await.unwrap();
        drop(store);
        let reopened = Store::open(&path).unwrap();
        assert_eq!(reopened.list().await.unwrap().len(), 1);
    }
}
