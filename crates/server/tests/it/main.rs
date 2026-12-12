extern crate alloc;

use core::time::Duration;
use std::fs;
use std::path::{Path, PathBuf};

use api::{
    AchievementState, ArticleSummary, AttemptResult, Category, Counts, DomainLibrary, Error,
    ErrorCode, LeaderboardEntry, Mark, NewAttempt, ParagraphIdx, PassageId, PassageResponse,
    Player, PlayerId, Profile, Resume, Revision, Stats,
};
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use serde::Serialize;
use serde::de::DeserializeOwned;
use server::{AppState, CorpusIndex, Judge, ProblemSet, Store, router};
use tower::ServiceExt;

mod code;
mod text;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

fn fixture(name: &str) -> PathBuf {
    Path::new(FIXTURES).join(name)
}

fn app(store: &Store, corpus: &Path) -> Router {
    let corpus = CorpusIndex::load(corpus).expect("the fixture corpus loads");
    let problems = ProblemSet::load(&fixture("problems")).expect("the fixture problem set loads");
    let judge = Judge::new(std::env::temp_dir().join("typologym-no-judge.sock"));
    router(AppState::new(
        store.clone(),
        corpus,
        problems,
        judge,
        fixture("site"),
    ))
}

fn fresh() -> (Store, Router) {
    let store = Store::open_in_memory().expect("an in-memory store opens");
    let router = app(&store, &fixture("corpus"));
    (store, router)
}

fn wikipedia() -> PathBuf {
    fixture("corpus").join("wikipedia")
}

fn updated_corpus(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = fs::remove_dir_all(&dir);
    let domain = dir.join("wikipedia");
    fs::create_dir_all(&domain).expect("the target tmpdir is writable");
    fs::copy(wikipedia().join("domain.toml"), domain.join("domain.toml"))
        .expect("the fixture manifest copies");
    for lang in ["de", "en"] {
        fs::create_dir_all(domain.join(lang)).expect("the target tmpdir is writable");
        for entry in fs::read_dir(wikipedia().join(lang)).expect("the fixture corpus exists") {
            let path = entry.expect("the fixture corpus is readable").path();
            let text = fs::read_to_string(&path).expect("a fixture file is UTF-8");
            let text = text.replace("revision: 1000\n", "revision: 1001\n");
            let name = path.file_name().expect("a directory entry has a name");
            fs::write(domain.join(lang).join(name), text).expect("the target tmpdir is writable");
        }
    }
    dir
}

#[derive(Debug, Clone, Copy)]
struct Close(f64);

impl PartialEq for Close {
    fn eq(&self, other: &Self) -> bool {
        (self.0 - other.0).abs() <= 1e-12 * self.0.abs().max(other.0.abs())
    }
}

struct Response {
    status: StatusCode,
    body: Vec<u8>,
}

impl Response {
    fn json<T: DeserializeOwned>(&self) -> T {
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!("{error}: {}", String::from_utf8_lossy(&self.body));
        })
    }

    fn error(&self) -> ErrorCode {
        self.json::<Error>().code
    }
}

async fn send(router: &Router, method: &str, uri: &str, body: Option<String>) -> Response {
    let builder = Request::builder().method(method).uri(uri);
    let request = match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body)),
        None => builder.body(Body::empty()),
    }
    .expect("the test request is well formed");
    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("the router is infallible");
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the response body is complete")
        .to_vec();
    Response { status, body }
}

async fn get(router: &Router, uri: &str) -> Response {
    send(router, "GET", uri, None).await
}

async fn post(router: &Router, uri: &str, body: &impl Serialize) -> Response {
    send(
        router,
        "POST",
        uri,
        Some(serde_json::to_string(body).expect("a request body serializes")),
    )
    .await
}

async fn put(router: &Router, uri: &str, body: &impl Serialize) -> Response {
    send(
        router,
        "PUT",
        uri,
        Some(serde_json::to_string(body).expect("a request body serializes")),
    )
    .await
}

async fn new_player(router: &Router, name: &str) -> Player {
    let response = post(router, "/api/players", &serde_json::json!({ "name": name })).await;
    assert_eq!(response.status, StatusCode::CREATED, "{name}");
    response.json()
}

async fn passage(router: &Router, id: &str) -> PassageResponse {
    let response = get(router, &format!("/api/passages/{id}")).await;
    assert_eq!(response.status, StatusCode::OK, "{id}");
    response.json()
}

async fn finished(router: &Router, player: PlayerId, id: &str, secs: u64) -> NewAttempt {
    let passage = passage(router, id).await;
    let starts = passage.passage.paragraph_starts().len();
    let first = passage.passage.first_paragraph().get();
    NewAttempt {
        player,
        passage: passage.id,
        revision: passage.revision,
        counts: Counts {
            typed: u32::try_from(passage.passage.typable_len())
                .expect("a fixture passage fits u32"),
            errors: 3,
            elapsed: Duration::from_secs(secs),
        },
        completed: true,
        start_paragraph: ParagraphIdx::from(first),
        end_paragraph: ParagraphIdx::from(
            first + u32::try_from(starts).expect("a fixture passage fits u32") - 1,
        ),
    }
}

async fn record(router: &Router, attempt: &NewAttempt) -> AttemptResult {
    let response = post(router, "/api/attempts", attempt).await;
    assert_eq!(
        response.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response.body)
    );
    response.json()
}

async fn profile_of(router: &Router, player: PlayerId) -> Profile {
    let response = get(router, &format!("/api/players/{player}/stats")).await;
    assert_eq!(response.status, StatusCode::OK);
    response.json()
}

fn section(profile: Profile, domain: &str) -> Stats {
    profile
        .domains
        .into_iter()
        .find(|stats| stats.domain.as_str() == domain)
        .unwrap_or_else(|| panic!("the profile has a section for {domain}"))
}

async fn stats_of(router: &Router, player: PlayerId) -> Stats {
    section(profile_of(router, player).await, "wikipedia")
}

async fn leaderboard(router: &Router, id: &str) -> Vec<LeaderboardEntry> {
    let response = get(router, &format!("/api/leaderboard/{id}")).await;
    assert_eq!(response.status, StatusCode::OK, "{id}");
    response.json()
}
