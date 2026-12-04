//! A client that replays canned answers. Used by tests, and handy for
//! working on the UI without spending tokens.

use std::collections::VecDeque;
use std::sync::Mutex;

use async_trait::async_trait;

use super::client::{LlmClient, LlmError, LlmRequest, LlmResponse};

type Responder = Box<dyn Fn(&LlmRequest) -> Result<String, LlmError> + Send + Sync>;

pub struct Scripted {
    queue: Mutex<VecDeque<Result<String, LlmError>>>,
    responder: Option<Responder>,
    seen: Mutex<Vec<LlmRequest>>,
}

impl Scripted {
    /// Answers with each reply in turn, then fails with `Empty`.
    pub fn replies(replies: impl IntoIterator<Item = Result<String, LlmError>>) -> Self {
        Self {
            queue: Mutex::new(replies.into_iter().collect()),
            responder: None,
            seen: Mutex::new(Vec::new()),
        }
    }

    /// Answers every request with a function of it.
    pub fn responder(
        f: impl Fn(&LlmRequest) -> Result<String, LlmError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
            responder: Some(Box::new(f)),
            seen: Mutex::new(Vec::new()),
        }
    }

    /// The requests received so far.
    pub fn seen(&self) -> Vec<LlmRequest> {
        self.seen.lock().expect("lock poisoned").clone()
    }
}

#[async_trait]
impl LlmClient for Scripted {
    fn label(&self) -> String {
        "scripted".into()
    }

    async fn complete(&self, request: &LlmRequest) -> Result<LlmResponse, LlmError> {
        self.seen
            .lock()
            .expect("lock poisoned")
            .push(request.clone());
        let next = self.queue.lock().expect("lock poisoned").pop_front();
        let text = match (next, &self.responder) {
            (Some(reply), _) => reply?,
            (None, Some(responder)) => responder(request)?,
            (None, None) => return Err(LlmError::Empty),
        };
        Ok(LlmResponse {
            text,
            model: "scripted".into(),
        })
    }
}
