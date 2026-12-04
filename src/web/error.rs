use axum::Json;
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use serde_json::json;

use crate::app::AppError;

/// Errors from page handlers, shown as a small HTML page.
#[derive(Debug, thiserror::Error)]
pub enum WebError {
    #[error(transparent)]
    App(#[from] AppError),
    #[error("could not render the page: {0}")]
    Render(#[from] askama::Error),
}

impl From<crate::store::StoreError> for WebError {
    fn from(e: crate::store::StoreError) -> Self {
        WebError::App(e.into())
    }
}

impl From<crate::domain::graph::GraphError> for WebError {
    fn from(e: crate::domain::graph::GraphError) -> Self {
        WebError::App(e.into())
    }
}

impl WebError {
    fn status(&self) -> StatusCode {
        match self {
            WebError::App(AppError::NotFound) => StatusCode::NOT_FOUND,
            WebError::App(AppError::BadRequest(_)) => StatusCode::BAD_REQUEST,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn public_message(&self) -> String {
        match self {
            WebError::App(AppError::NotFound) => "That page doesn't exist.".into(),
            WebError::App(AppError::BadRequest(msg)) => msg.clone(),
            _ => "Something went wrong on our side. It has been logged.".into(),
        }
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

impl IntoResponse for WebError {
    fn into_response(self) -> Response {
        let status = self.status();
        if status.is_server_error() {
            tracing::error!(error = %self, "request failed");
        }
        let body = format!(
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
             <title>{code} · Bridge</title><link rel=\"stylesheet\" href=\"/static/app.css\"></head>\
             <body><main class=\"narrow\"><h1>{code}</h1><p>{msg}</p>\
             <p><a class=\"button\" href=\"/\">Back to learners</a></p></main></body></html>",
            code = status.as_u16(),
            msg = escape(&self.public_message()),
        );
        (status, Html(body)).into_response()
    }
}

/// Errors from API handlers, as `{"error": "..."}`.
#[derive(Debug)]
pub struct ApiError(pub AppError);

impl<E: Into<AppError>> From<E> for ApiError {
    fn from(e: E) -> Self {
        ApiError(e.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message) = match &self.0 {
            AppError::NotFound => (StatusCode::NOT_FOUND, "not found".to_owned()),
            AppError::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg.clone()),
            other => {
                tracing::error!(error = %other, "api request failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal error".to_owned(),
                )
            }
        };
        (status, Json(json!({ "error": message }))).into_response()
    }
}
