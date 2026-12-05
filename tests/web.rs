//! End-to-end tests through the router: real pages, real storage (in
//! memory), and a scripted model instead of the network.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use bridge::agent::chaos::{Chaos, ChaosMode, ChaosSwitch};
use bridge::agent::scripted::Scripted;
use bridge::agent::{Agent, LlmClient, LlmError, Policy};
use bridge::app::{App, Clock};
use bridge::domain::catalog::Catalog;
use bridge::store::Store;

/// A model that answers every task with a fixed, valid reply.
fn good_model() -> Scripted {
    Scripted::responder(|request| {
        let reply = match request.task {
            "intake" => json!({
                "name": "Ana",
                "summary": "Backend developer with eight years of Java.",
                "skills": [
                    {"name": "Java", "level": 5, "years": 8, "evidence": "eight years of Java"},
                    {"name": "Spring Boot", "level": 4, "years": 6, "evidence": "Spring Boot services"}
                ],
                "goal_hint": "Move to Go backends"
            }),
            "explain_step" => json!({
                "skip": ["Static types: you know them from Java"],
                "focus": ["Interfaces are satisfied implicitly"],
                "first_session": "Write a tiny HTTP handler with net/http.",
                "pitfall": "Reaching for classes and inheritance."
            }),
            "make_quiz" => json!({"questions": ["Q1?", "Q2?", "Q3?"]}),
            "grade_answers" => json!({
                "marks": [
                    {"correct": true, "feedback": "Right."},
                    {"correct": true, "feedback": "Right."},
                    {"correct": false, "feedback": "Close."}
                ],
                "summary": "Solid."
            }),
            "argue_order" => json!({
                "verdict": "disagree",
                "argument": "It pushes back the basics you need first.",
                "risk": "You stall on syntax.",
                "suggestion": "Do one more fundamentals session first."
            }),
            "explain_replan" => json!({"message": "Your path changed because you changed it."}),
            "parse_goal" => json!({
                "title": "Learn Rust",
                "targets": [{"name": "Rust", "level": 3, "why": "the goal", "parent": "", "related": ["Golang"]}]
            }),
            _ => return Err(LlmError::Empty),
        };
        Ok(reply.to_string())
    })
}

fn app_with(client: Arc<dyn LlmClient>, chaos: ChaosSwitch) -> Router {
    let policy = Policy {
        timeout: Duration::from_millis(200),
        backoff: Duration::from_millis(1),
        ..Policy::default()
    };
    let app = App {
        catalog: Arc::new(Catalog::builtin().unwrap()),
        store: Store::in_memory().unwrap(),
        agent: Arc::new(Agent::new(
            Arc::new(Chaos::new(client, chaos.clone())),
            policy,
        )),
        chaos,
        clock: Clock::default(),
    };
    bridge::web::router(app)
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, String, Option<String>) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let location = response
        .headers()
        .get(header::LOCATION)
        .map(|v| v.to_str().unwrap().to_owned());
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(body.to_vec()).unwrap(), location)
}

async fn get(app: &Router, path: &str) -> (StatusCode, String) {
    let (status, body, _) = send(app, Request::get(path).body(Body::empty()).unwrap()).await;
    (status, body)
}

async fn post_form(app: &Router, path: &str, form: &str) -> (StatusCode, String, Option<String>) {
    let request = Request::post(path)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(form.to_owned()))
        .unwrap();
    send(app, request).await
}

async fn json_request(app: &Router, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let (status, body, _) = send(app, request).await;
    (status, serde_json::from_str(&body).unwrap())
}

/// Creates the demo learner and returns its page path.
async fn demo(app: &Router) -> String {
    let (status, _, location) = post_form(app, "/demo", "").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    location.unwrap()
}

/// The first step key linked from a learner page.
fn first_step(page: &str) -> String {
    let at = page.find("/steps/").unwrap() + "/steps/".len();
    page[at..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect()
}

#[tokio::test]
async fn demo_learner_shows_profile_gaps_path_and_schedule() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let learner = demo(&app).await;
    let (status, page) = get(&app, &learner).await;
    assert_eq!(status, StatusCode::OK);
    for expected in [
        "Sam",
        "Backend Engineer (Go)",
        "Gap analysis",
        "Learning path",
        "Next five days",
        "Golang",
    ] {
        assert!(
            page.contains(expected),
            "learner page is missing {expected:?}"
        );
    }
    // Knowing TypeScript and Node.js makes some steps cheaper.
    assert!(page.contains("thanks to"));
}

#[tokio::test]
async fn step_page_shows_the_agent_note_with_its_source() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let learner = demo(&app).await;
    let (_, page) = get(&app, &learner).await;
    let (status, step) = get(&app, &format!("{learner}/steps/{}", first_step(&page))).await;
    assert_eq!(status, StatusCode::OK);
    assert!(step.contains("Interfaces are satisfied implicitly"));
    assert!(step.contains("badge ai"));
}

#[tokio::test]
async fn with_the_model_down_every_feature_still_answers() {
    let chaos = ChaosSwitch::default();
    let app = app_with(Arc::new(good_model()), chaos.clone());
    let learner = demo(&app).await;
    let (_, page) = get(&app, &learner).await;
    let step = format!("{learner}/steps/{}", first_step(&page));

    for mode in [
        ChaosMode::Timeout,
        ChaosMode::Overloaded,
        ChaosMode::Garbage,
        ChaosMode::WrongShape,
    ] {
        chaos.set(mode);
        let (status, body) = get(&app, &step).await;
        assert_eq!(status, StatusCode::OK, "step page failed under {mode}");
        assert!(
            body.contains("badge fallback"),
            "no fallback badge under {mode}"
        );

        let (status, body, _) = post_form(&app, &format!("{step}/quiz"), "").await;
        assert_eq!(status, StatusCode::OK, "quiz failed under {mode}");
        assert!(
            body.contains("self-check"),
            "quiz did not fall back under {mode}"
        );
    }

    // The agent page shows what happened.
    let (_, status_page) = get(&app, "/agent").await;
    assert!(status_page.contains("explain_step"));
    assert!(status_page.contains("Open") || status_page.contains("recent failure"));
}

#[tokio::test]
async fn passing_a_graded_check_completes_the_step() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let learner = demo(&app).await;
    let (_, page) = get(&app, &learner).await;
    let key = first_step(&page);
    let step = format!("{learner}/steps/{key}");

    let (_, quiz, _) = post_form(&app, &format!("{step}/quiz"), "").await;
    assert!(quiz.contains("Q1?"));
    let form =
        "graded=true&question=Q1%3F&answer=a&question=Q2%3F&answer=b&question=Q3%3F&answer=c";
    let (status, graded, _) = post_form(&app, &format!("{step}/answers"), form).await;
    assert_eq!(status, StatusCode::OK);
    assert!(graded.contains("2/3"));
    assert!(graded.contains("passed"));

    let id = learner.trim_start_matches("/learners/");
    let (_, view) = json_request(&app, "GET", &format!("/api/learners/{id}"), Value::Null).await;
    assert!(
        view["completed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|k| k == &json!(key))
    );
}

#[tokio::test]
async fn moving_a_step_before_its_prerequisite_is_blocked() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let learner = demo(&app).await;
    let id = learner.trim_start_matches("/learners/");
    let (_, view) = json_request(&app, "GET", &format!("/api/learners/{id}"), Value::Null).await;
    let steps = view["path"]["steps"].as_array().unwrap();
    // A step that depends on something, moved in front of that dependency.
    let dependent = steps
        .iter()
        .find(|s| !s["depends_on"].as_array().unwrap().is_empty())
        .unwrap();
    let key = dependent["key"].as_str().unwrap();
    let before = dependent["depends_on"][0].as_str().unwrap();

    let (status, page, _) = post_form(
        &app,
        &format!("{learner}/steps/{key}/move"),
        &format!("before={before}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("Not possible"));
}

#[tokio::test]
async fn the_agent_argues_about_a_legal_move() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let learner = demo(&app).await;
    let id = learner.trim_start_matches("/learners/");
    let (_, view) = json_request(&app, "GET", &format!("/api/learners/{id}"), Value::Null).await;
    let steps = view["path"]["steps"].as_array().unwrap();
    // The last step with no prerequisites can move to the front.
    let free = steps
        .iter()
        .rev()
        .find(|s| s["depends_on"].as_array().unwrap().is_empty())
        .unwrap();
    let key = free["key"].as_str().unwrap();
    let first = steps[0]["key"].as_str().unwrap();
    assert_ne!(key, first, "demo path should have a movable step");

    let (_, page, _) = post_form(
        &app,
        &format!("{learner}/steps/{key}/move"),
        &format!("before={first}&reason=work"),
    )
    .await;
    assert!(page.contains("pushes back the basics"));
    let (status, _, location) = post_form(
        &app,
        &format!("{learner}/steps/{key}/move/apply"),
        &format!("before={first}"),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.as_deref(), Some(learner.as_str()));

    let (_, view) = json_request(&app, "GET", &format!("/api/learners/{id}"), Value::Null).await;
    assert_eq!(view["path"]["steps"][0]["key"], json!(key));
}

#[tokio::test]
async fn a_missed_day_moves_the_finish_date_and_says_so() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let learner = demo(&app).await;
    let (_, page) = get(&app, &learner).await;
    let step = format!("{learner}/steps/{}", first_step(&page));
    post_form(&app, &format!("{step}/log"), "minutes=20").await;
    // Studied today; tomorrow is still fine; the day after, one day was missed.
    for _ in 0..2 {
        let (status, _, _) = post_form(&app, "/clock", "action=advance&back=/").await;
        assert_eq!(status, StatusCode::SEE_OTHER);
    }
    let (_, page) = get(&app, &learner).await;
    assert!(page.contains("behind plan"));
    assert!(page.contains("You missed 1 day"));
}

#[tokio::test]
async fn intake_drafts_a_profile_from_a_bio() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let (status, page, _) = post_form(&app, "/intake", "bio=Eight+years+of+Java").await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("value=\"Ana\""));
    assert!(page.contains("Spring Boot"));
    assert!(page.contains("Move to Go backends"));
}

#[tokio::test]
async fn api_creates_a_learner_from_free_text_goal() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let (status, view) = json_request(
        &app,
        "POST",
        "/api/learners",
        json!({
            "name": "Kim",
            "skills": [{"name": "Golang", "level": 4, "years": 5}],
            "goal": {"kind": "text", "text": "I want to write Rust"}
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["goal"], json!("Rust at L3 Working"));
    // Rust is a custom skill; Go knowledge carries over to it.
    let first = &view["path"]["steps"][0];
    assert!(
        first["transfer"].is_object(),
        "expected a transfer from Go: {first}"
    );
}

#[tokio::test]
async fn api_rejects_bad_input_with_json_errors() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let (status, body) =
        json_request(&app, "PUT", "/api/agent/chaos", json!({"mode": "meteor"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("meteor"));

    let (status, _) = json_request(
        &app,
        "POST",
        "/api/learners",
        json!({"name": "X", "skills": [], "goal": {"kind": "role", "role_id": "astronaut"}}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = get(&app, "/learners/00000000-0000-0000-0000-000000000000").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn clock_form_refuses_offsite_redirects() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let (_, _, location) = post_form(&app, "/clock", "action=reset&back=//evil.example").await;
    assert_eq!(location.as_deref(), Some("/"));
}

#[tokio::test]
async fn user_text_is_escaped() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let (_, _, location) = post_form(
        &app,
        "/learners",
        "name=%3Cscript%3Ealert(1)%3C%2Fscript%3E&skill=Java&level=3&years=1&goal_kind=role&role_id=backend-go",
    )
    .await;
    let (_, page) = get(&app, &location.unwrap()).await;
    assert!(!page.contains("<script>alert(1)</script>"));
    assert!(page.contains("alert(1)"));
}

#[tokio::test]
async fn learners_can_be_edited_reset_and_deleted() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let learner = demo(&app).await;
    let id = learner.trim_start_matches("/learners/").to_owned();

    // The profile tab holds the management forms.
    let (status, page) = get(&app, &format!("{learner}/profile")).await;
    assert_eq!(status, StatusCode::OK);
    for expected in [
        "Save details",
        "Reset progress",
        "Delete learner",
        "Change goal",
    ] {
        assert!(
            page.contains(expected),
            "profile tab is missing {expected:?}"
        );
    }

    // Edit name, summary and daily minutes; an over-long name is cut.
    let long = "S".repeat(200);
    let form = format!("name={long}&summary=Moving+to+Go&minutes=45");
    let (status, _, location) = post_form(&app, &format!("{learner}/details"), &form).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.unwrap(), format!("{learner}/profile?saved=1"));
    let (_, view) = json_request(&app, "GET", &format!("/api/learners/{id}"), Value::Null).await;
    assert_eq!(view["profile"]["name"].as_str().unwrap().len(), 80);
    assert_eq!(view["profile"]["summary"], "Moving to Go");
    assert_eq!(view["profile"]["minutes_per_day"], 45);
    let (_, page) = get(&app, &format!("{learner}/profile?saved=1")).await;
    assert!(page.contains("Saved."));

    // Finish a step, then reset: progress goes, skills and goal stay.
    let (_, plan) = get(&app, &learner).await;
    let key = first_step(&plan);
    post_form(&app, &format!("{learner}/steps/{key}/complete"), "").await;
    let (_, view) = json_request(&app, "GET", &format!("/api/learners/{id}"), Value::Null).await;
    assert_eq!(view["completed"].as_array().unwrap().len(), 1);
    let (status, _, _) = post_form(&app, &format!("{learner}/reset"), "").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (_, view) = json_request(&app, "GET", &format!("/api/learners/{id}"), Value::Null).await;
    assert_eq!(view["completed"], json!([]));
    assert!(!view["profile"]["skills"].as_object().unwrap().is_empty());

    // Delete: gone from the list and from its own URL.
    let (status, _, location) = post_form(&app, &format!("{learner}/delete"), "").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.as_deref(), Some("/"));
    let (status, _) = get(&app, &learner).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, home) = get(&app, "/").await;
    assert!(!home.contains(&id));
}

#[tokio::test]
async fn an_unfinished_self_check_says_what_to_do() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let learner = demo(&app).await;
    let (_, page) = get(&app, &learner).await;
    let step = format!("{learner}/steps/{}", first_step(&page));
    let form = "graded=false&question=A&question=B&check=1";
    let (status, _, location) = post_form(&app, &format!("{step}/answers"), form).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let location = location.unwrap();
    assert!(location.ends_with("?unchecked=1"));
    let (_, body) = get(&app, &location).await;
    assert!(body.contains("Not finished yet"));
}

#[tokio::test]
async fn the_first_step_has_nowhere_earlier_to_go() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let learner = demo(&app).await;
    let (_, page) = get(&app, &learner).await;
    let (status, body) = get(&app, &format!("{learner}/steps/{}/move", first_step(&page))).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("nowhere earlier"));
}

#[tokio::test]
async fn pages_say_what_works_with_and_without_ai() {
    let offline = app_with(
        Arc::new(bridge::agent::client::Offline),
        ChaosSwitch::default(),
    );
    let (_, home) = get(&offline, "/").await;
    assert!(home.contains("AI off"));
    assert!(home.contains("Running without AI"));
    assert!(home.contains("With an AI key"));
    let (_, new) = get(&offline, "/new").await;
    assert!(new.contains("keyword matching"));

    let online = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let (_, agent) = get(&online, "/agent").await;
    assert!(agent.contains("AI on"));
    assert!(agent.contains("AI is connected"));
}

#[tokio::test]
async fn backticks_in_model_text_become_code_and_stay_escaped() {
    let model = Scripted::responder(|request| match request.task {
        "make_quiz" => Ok(json!({"questions": [
            "What does `fmt.Println` print?", "Why <b>not</b> `panic`?", "Q3?"
        ]})
        .to_string()),
        _ => Err(LlmError::Empty),
    });
    let app = app_with(Arc::new(model), ChaosSwitch::default());
    let learner = demo(&app).await;
    let (_, page) = get(&app, &learner).await;
    let (_, quiz, _) = post_form(
        &app,
        &format!("{learner}/steps/{}/quiz", first_step(&page)),
        "",
    )
    .await;
    assert!(quiz.contains("<code>fmt.Println</code>"));
    assert!(quiz.contains("&lt;b&gt;not&lt;/b&gt;"));
    assert!(!quiz.contains("<b>not</b>"));
}

#[tokio::test]
async fn the_step_page_compares_the_ai_note_with_the_built_in_one() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let learner = demo(&app).await;
    let (_, page) = get(&app, &learner).await;
    let step = format!("{learner}/steps/{}", first_step(&page));

    let (_, plain) = get(&app, &step).await;
    assert!(plain.contains("Compare with the built-in answer"));

    let (status, both) = get(&app, &format!("{step}?compare=1")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(both.contains("Same step, with and without AI"));
    // The model's note and the fallback, on one page.
    assert!(both.contains("Interfaces are satisfied implicitly"));
    assert!(both.contains("Without a model"));
}

#[tokio::test]
async fn finishing_a_step_says_what_comes_next() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let learner = demo(&app).await;
    let (_, page) = get(&app, &learner).await;
    let key = first_step(&page);

    // Marked done by hand: the plan confirms it and names the next step.
    let (status, _, location) =
        post_form(&app, &format!("{learner}/steps/{key}/complete"), "").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let location = location.unwrap();
    assert!(location.ends_with(&format!("?done={key}")));
    let (_, plan) = get(&app, &location).await;
    assert!(plan.contains("is done. Next up:"));

    // Passed with a graded check: the result page links the next step.
    let next = first_step(&plan);
    let step = format!("{learner}/steps/{next}");
    let form =
        "graded=true&question=Q1%3F&answer=a&question=Q2%3F&answer=b&question=Q3%3F&answer=c";
    let (_, graded, _) = post_form(&app, &format!("{step}/answers"), form).await;
    assert!(graded.contains("Next up:"));

    // A made-up key in the query is ignored, not an error.
    let (status, plan) = get(&app, &format!("{learner}?done=999-9")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!plan.contains("is done."));
}

#[tokio::test]
async fn editing_gaps_returns_to_the_gap_section() {
    let app = app_with(Arc::new(good_model()), ChaosSwitch::default());
    let learner = demo(&app).await;
    let (_, page) = get(&app, &learner).await;
    assert!(page.contains(r#"id="gaps""#));
    let at = page.find("/gaps/").unwrap();
    let remove = page[..at].rfind('"').unwrap() + 1;
    let action = &page[remove..page[at..].find('"').unwrap() + at];
    assert!(
        action.ends_with("/remove"),
        "unexpected form action {action}"
    );

    let (status, _, location) = post_form(&app, action, "").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.unwrap(), format!("{learner}#gaps"));
    let (status, _, location) =
        post_form(&app, &format!("{learner}/gaps/add"), "skill=Redis&level=3").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.unwrap(), format!("{learner}#gaps"));
}
