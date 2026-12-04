//! HTTP layer: server-rendered pages for people, a JSON API for scripts.

mod api;
mod error;
mod pages;
mod views;

use axum::Router;
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use tower_http::trace::TraceLayer;

use crate::app::App;

/// The stylesheet ships inside the binary, so the server runs from any directory.
async fn stylesheet() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=300"),
        ],
        include_str!("../../static/app.css"),
    )
}

pub fn router(app: App) -> Router {
    let learner = "/learners/{id}";
    let step = "/learners/{id}/steps/{key}";
    Router::new()
        .route("/", get(pages::home))
        .route("/new", get(pages::new_learner))
        .route("/intake", post(pages::intake))
        .route("/demo", post(pages::demo))
        .route("/learners", post(pages::create_learner))
        .route(learner, get(pages::learner))
        .route(&format!("{learner}/profile"), get(pages::profile))
        .route(&format!("{learner}/details"), post(pages::edit_details))
        .route(&format!("{learner}/reset"), post(pages::reset_progress))
        .route(&format!("{learner}/delete"), post(pages::delete_learner))
        .route(&format!("{learner}/skills"), post(pages::set_skill))
        .route(
            &format!("{learner}/skills/{{skill}}/remove"),
            post(pages::remove_skill),
        )
        .route(&format!("{learner}/goal"), post(pages::set_goal))
        .route(&format!("{learner}/minutes"), post(pages::set_minutes))
        .route(&format!("{learner}/gaps/add"), post(pages::add_gap))
        .route(
            &format!("{learner}/gaps/{{skill}}/remove"),
            post(pages::remove_gap),
        )
        .route(
            &format!("{learner}/gaps/{{skill}}/restore"),
            post(pages::restore_gap),
        )
        .route(step, get(pages::step))
        .route(&format!("{step}/log"), post(pages::log_minutes))
        .route(&format!("{step}/complete"), post(pages::complete))
        .route(&format!("{step}/reopen"), post(pages::reopen))
        .route(&format!("{step}/quiz"), post(pages::quiz))
        .route(&format!("{step}/answers"), post(pages::answers))
        .route(
            &format!("{step}/move"),
            get(pages::move_form).post(pages::argue),
        )
        .route(&format!("{step}/move/apply"), post(pages::apply_move))
        .route("/agent", get(pages::agent_status))
        .route("/agent/chaos", post(pages::set_chaos))
        .route("/agent/reset", post(pages::reset_agent))
        .route("/clock", post(pages::clock))
        .route("/api/skills", get(api::skills))
        .route("/api/roles", get(api::roles))
        .route(
            "/api/learners",
            get(api::learners).post(api::create_learner),
        )
        .route("/api/learners/{id}", get(api::learner))
        .route(
            "/api/learners/{id}/steps/{key}/complete",
            post(api::complete_step),
        )
        .route("/api/intake", post(api::intake))
        .route("/api/agent", get(api::agent))
        .route("/api/agent/chaos", put(api::set_chaos))
        .route("/static/app.css", get(stylesheet))
        .layer(TraceLayer::new_for_http())
        .with_state(app)
}
