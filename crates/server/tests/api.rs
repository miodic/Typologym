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
use server::{AppState, CorpusIndex, Store, router};
use tower::ServiceExt;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

fn fixture(name: &str) -> PathBuf {
    Path::new(FIXTURES).join(name)
}

fn app(store: &Store, corpus: &Path) -> Router {
    let corpus = CorpusIndex::load(corpus).expect("the fixture corpus loads");
    router(AppState::new(store.clone(), corpus, fixture("site")))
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

#[tokio::test]
async fn player_name_rules() {
    let (_, router) = fresh();
    let long = "a".repeat(33);
    let longest = "ä".repeat(32);
    let cases: [(&str, Option<&str>); 8] = [
        ("", None),
        ("   ", None),
        (&long, None),
        ("a\u{1}b", None),
        ("tab\there", None),
        (&longest, Some(&longest)),
        ("  Jörg Müßig ", Some("Jörg Müßig")),
        ("Ägäis", Some("Ägäis")),
    ];
    for (name, accepted) in cases {
        let response = post(
            &router,
            "/api/players",
            &serde_json::json!({ "name": name }),
        )
        .await;
        match accepted {
            Some(stored) => {
                assert_eq!(response.status, StatusCode::CREATED, "{name:?}");
                assert_eq!(response.json::<Player>().name.as_str(), stored);
            }
            None => {
                assert_eq!(response.status, StatusCode::BAD_REQUEST, "{name:?}");
                assert_eq!(response.error(), ErrorCode::InvalidName, "{name:?}");
            }
        }
    }
    let malformed = send(&router, "POST", "/api/players", Some("{".to_string())).await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    assert_eq!(malformed.error(), ErrorCode::InvalidName);
}

#[tokio::test]
async fn create_and_list_players() {
    let (_, router) = fresh();
    let created = new_player(&router, "User").await;
    assert_eq!(created.name.as_str(), "User");
    assert_eq!(created.lang, api::Lang::De);
    let other = new_player(&router, "Ada").await;
    let players: Vec<Player> = get(&router, "/api/players").await.json();
    assert_eq!(players, vec![other, created]);
}

#[tokio::test]
async fn name_unique_ignoring_case() {
    let (_, router) = fresh();
    new_player(&router, "ärger").await;
    for name in ["Ärger", " ÄRGER "] {
        let response = post(
            &router,
            "/api/players",
            &serde_json::json!({ "name": name }),
        )
        .await;
        assert_eq!(response.status, StatusCode::CONFLICT, "{name}");
        assert_eq!(response.error(), ErrorCode::NameTaken);
    }
    let players: Vec<Player> = get(&router, "/api/players").await.json();
    assert_eq!(players.len(), 1);
}

#[tokio::test]
async fn set_language() {
    let (_, router) = fresh();
    let player = new_player(&router, "User").await;
    let uri = format!("/api/players/{}/lang", player.id);
    let response = put(&router, &uri, &serde_json::json!({ "lang": "en" })).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json::<Player>().lang, api::Lang::En);
    let players: Vec<Player> = get(&router, "/api/players").await.json();
    assert_eq!(players[0].lang, api::Lang::En);
    let unknown = put(
        &router,
        "/api/players/999/lang",
        &serde_json::json!({ "lang": "en" }),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.error(), ErrorCode::NotFound);
    let bad = put(&router, &uri, &serde_json::json!({ "lang": "fr" })).await;
    assert_eq!(bad.status, StatusCode::NOT_FOUND);
    assert_eq!(bad.error(), ErrorCode::NotFound);
}

#[tokio::test]
async fn articles_by_language() {
    let (_, router) = fresh();
    let de: Vec<ArticleSummary> = get(&router, "/api/articles?lang=de").await.json();
    assert_eq!(de.len(), 1);
    let article = &de[0];
    assert_eq!(article.qid.to_string(), "Q11982");
    assert_eq!(article.lang, api::Lang::De);
    assert_eq!(article.domain.as_str(), "wikipedia");
    assert_eq!(article.topic.as_str(), "biology");
    assert_eq!(article.title, "Fotosynthese");
    let offered: Vec<Category> = article.categories.iter().map(|(c, _)| *c).collect();
    assert_eq!(offered, Category::ALL);
    for (category, len) in &article.categories {
        let passage = passage(&router, &format!("wikipedia/Q11982/de/{category}")).await;
        assert_eq!(passage.passage.typable_len(), *len as usize, "{category}");
    }
    let en: Vec<ArticleSummary> = get(&router, "/api/articles?lang=en").await.json();
    let titles: Vec<&str> = en.iter().map(|a| a.title.as_str()).collect();
    assert_eq!(titles, ["Photosynthesis", "Entropy"]);
    assert!(en.iter().all(|a| a.lang == api::Lang::En));
    let entropy: Vec<Category> = en[1].categories.iter().map(|(c, _)| *c).collect();
    assert_eq!(entropy, [Category::Medium, Category::Marathon]);
    let unknown = get(&router, "/api/articles?lang=fr").await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn passage_by_id() {
    let (_, router) = fresh();
    let short = passage(&router, "wikipedia/Q11982/en/short").await;
    assert_eq!(short.id.to_string(), "wikipedia/Q11982/en/short");
    assert_eq!(short.title, "Photosynthesis");
    assert_eq!(
        short.url,
        "https://en.wikipedia.org/w/index.php?title=Photosynthesis&oldid=1000"
    );
    assert_eq!(short.revision, Revision::from(1000));
    assert_eq!(short.license, "CC BY-SA 4.0");
    assert!(short.passage.typable_len() >= 200);
    assert_eq!(short.passage.paragraph_starts(), &[0]);
    let marathon = passage(&router, "wikipedia/Q11982/en/marathon").await;
    assert_eq!(marathon.passage.paragraph_starts().len(), 4);
    for missing in [
        "wikipedia/Q48235/en/short",
        "wikipedia/Q48235/de/medium",
        "wikipedia/Q999/en/short",
        "wikipedia/Q11982/en/tiny",
        "wikipedia/Q11982/fr/short",
        "11982/en/short",
        "Q11982/en/short",
        "poetry/Q11982/en/short",
        "Wikipedia/Q11982/en/short",
    ] {
        let response = get(&router, &format!("/api/passages/{missing}")).await;
        assert_eq!(response.status, StatusCode::NOT_FOUND, "{missing}");
        assert_eq!(response.error(), ErrorCode::NotFound, "{missing}");
    }
}

#[tokio::test]
async fn record_attempt_and_best() {
    let (store, router) = fresh();
    let player = new_player(&router, "User").await.id;
    let first = finished(&router, player, "wikipedia/Q11982/en/short", 60).await;
    let result = record(&router, &first).await;
    assert!(result.personal_best);
    assert_eq!(result.previous_best_wpm, None);
    assert_eq!(Close(result.attempt.wpm), Close(first.counts.wpm()));
    assert_eq!(
        Close(result.attempt.accuracy),
        Close(first.counts.accuracy())
    );
    assert_eq!(result.attempt.title, "Photosynthesis");
    assert_eq!(result.attempt.passage, first.passage);
    assert!(result.attempt.ended_ms > 1_700_000_000_000);
    let first_wpm = result.attempt.wpm;

    let slower = finished(&router, player, "wikipedia/Q11982/en/short", 120).await;
    let result = record(&router, &slower).await;
    assert!(!result.personal_best);
    assert_eq!(result.previous_best_wpm, Some(first_wpm));

    let faster = finished(&router, player, "wikipedia/Q11982/en/short", 30).await;
    let result = record(&router, &faster).await;
    assert!(result.personal_best);
    assert_eq!(result.previous_best_wpm, Some(first_wpm));

    let updated = app(&store, &updated_corpus("record_attempt_and_best"));
    let newer = finished(&updated, player, "wikipedia/Q11982/en/short", 600).await;
    assert_eq!(newer.revision, Revision::from(1001));
    let result = record(&updated, &newer).await;
    assert!(result.personal_best);
    assert_eq!(result.previous_best_wpm, None);
}

#[tokio::test]
async fn attempt_validation() {
    let (_, router) = fresh();
    let player = new_player(&router, "User").await.id;
    let short = finished(&router, player, "wikipedia/Q11982/en/short", 60).await;
    let marathon = finished(&router, player, "wikipedia/Q11982/en/marathon", 6000).await;
    let stopped = NewAttempt {
        completed: false,
        counts: Counts {
            typed: 100,
            ..marathon.counts
        },
        end_paragraph: ParagraphIdx::from(0),
        ..marathon
    };
    let typed = short.counts.typed;
    let cases = [
        (
            "old revision",
            NewAttempt {
                revision: Revision::from(999),
                ..short
            },
        ),
        (
            "typed above the passage",
            NewAttempt {
                counts: Counts {
                    typed: typed + 1,
                    ..short.counts
                },
                ..short
            },
        ),
        (
            "typed above the marathon",
            NewAttempt {
                counts: Counts {
                    typed: marathon.counts.typed + 1,
                    ..marathon.counts
                },
                completed: false,
                ..marathon
            },
        ),
        (
            "completed short of the length",
            NewAttempt {
                counts: Counts {
                    typed: typed - 1,
                    ..short.counts
                },
                ..short
            },
        ),
        (
            "completed before the last paragraph",
            NewAttempt {
                end_paragraph: ParagraphIdx::from(2),
                ..marathon
            },
        ),
        (
            "end before start",
            NewAttempt {
                start_paragraph: ParagraphIdx::from(2),
                end_paragraph: ParagraphIdx::from(1),
                ..stopped
            },
        ),
        (
            "end past the article",
            NewAttempt {
                end_paragraph: ParagraphIdx::from(4),
                ..stopped
            },
        ),
        (
            "start past the article",
            NewAttempt {
                start_paragraph: ParagraphIdx::from(4),
                end_paragraph: ParagraphIdx::from(4),
                ..stopped
            },
        ),
        (
            "short not starting at its paragraph",
            NewAttempt {
                start_paragraph: ParagraphIdx::from(1),
                end_paragraph: ParagraphIdx::from(1),
                ..short
            },
        ),
        (
            "stopped outside a marathon",
            NewAttempt {
                completed: false,
                ..short
            },
        ),
        (
            "category not offered",
            NewAttempt {
                passage: PassageId {
                    category: Category::Short,
                    ..entropy_id()
                },
                ..short
            },
        ),
        (
            "unknown player",
            NewAttempt {
                player: PlayerId::from(999),
                ..short
            },
        ),
    ];
    for (name, attempt) in cases {
        let response = post(&router, "/api/attempts", &attempt).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{name}");
        assert_eq!(response.error(), ErrorCode::InvalidAttempt, "{name}");
    }
    let malformed = send(&router, "POST", "/api/attempts", Some("{}".to_string())).await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    assert_eq!(malformed.error(), ErrorCode::InvalidAttempt);
    assert!(stats_of(&router, player).await.history.is_empty());
    record(&router, &short).await;
    record(&router, &stopped).await;
    assert_eq!(stats_of(&router, player).await.history.len(), 2);
}

fn entropy_id() -> PassageId {
    "wikipedia/Q48235/en/medium"
        .parse()
        .expect("the id is well formed")
}

#[tokio::test]
async fn marathon_outside_bests() {
    let (_, router) = fresh();
    let player = new_player(&router, "User").await.id;
    let marathon = finished(&router, player, "wikipedia/Q11982/en/marathon", 6000).await;
    let stopped = NewAttempt {
        completed: false,
        counts: Counts {
            typed: 400,
            ..marathon.counts
        },
        end_paragraph: ParagraphIdx::from(1),
        ..marathon
    };
    let result = record(&router, &stopped).await;
    assert!(!result.personal_best);
    assert_eq!(result.previous_best_wpm, None);
    let stats = stats_of(&router, player).await;
    assert_eq!(stats.history.len(), 1);
    assert!(!stats.history[0].completed);
    assert_eq!(stats.history[0].end_paragraph, ParagraphIdx::from(1));
    assert!(stats.bests.is_empty());
    assert!(stats.category_bests.is_empty());
    assert!(stats.collection.is_empty());

    let result = record(&router, &marathon).await;
    assert!(!result.personal_best);
    let stats = stats_of(&router, player).await;
    assert_eq!(stats.history.len(), 2);
    assert!(stats.bests.is_empty());
    assert!(stats.category_bests.is_empty());
    assert_eq!(stats.collection.len(), 1);
    assert_eq!(stats.collection[0].longest, Category::Marathon);
    assert!(
        leaderboard(&router, "wikipedia/Q11982/en/marathon")
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn stats() {
    let (_, router) = fresh();
    let player = new_player(&router, "User").await.id;
    let other = new_player(&router, "Ada").await.id;
    let en_short = finished(&router, player, "wikipedia/Q11982/en/short", 60).await;
    let en_short_fast = finished(&router, player, "wikipedia/Q11982/en/short", 30).await;
    let en_medium = finished(&router, player, "wikipedia/Q11982/en/medium", 50).await;
    let de_short = finished(&router, player, "wikipedia/Q11982/de/short", 20).await;
    let entropy = finished(&router, player, "wikipedia/Q48235/en/medium", 10).await;
    let posted = [en_short, en_short_fast, en_medium, de_short, entropy];
    for attempt in &posted {
        record(&router, attempt).await;
    }
    record(
        &router,
        &finished(&router, other, "wikipedia/Q11982/en/long", 600).await,
    )
    .await;

    let stats = stats_of(&router, player).await;
    let history: Vec<PassageId> = stats.history.iter().map(|a| a.passage).collect();
    let newest_first: Vec<PassageId> = posted.iter().rev().map(|a| a.passage).collect();
    assert_eq!(history, newest_first);
    assert_eq!(stats.history[1].title, "Fotosynthese");

    let mut bests: Vec<(String, Close)> = stats
        .bests
        .iter()
        .map(|best| (best.passage.to_string(), Close(best.wpm)))
        .collect();
    bests.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        bests,
        [
            (
                "wikipedia/Q11982/de/short".to_string(),
                Close(de_short.counts.wpm())
            ),
            (
                "wikipedia/Q11982/en/medium".to_string(),
                Close(en_medium.counts.wpm())
            ),
            (
                "wikipedia/Q11982/en/short".to_string(),
                Close(en_short_fast.counts.wpm())
            ),
            (
                "wikipedia/Q48235/en/medium".to_string(),
                Close(entropy.counts.wpm())
            ),
        ]
    );
    let en_best = stats
        .bests
        .iter()
        .find(|best| best.passage == en_short.passage)
        .unwrap();
    assert_eq!(en_best.title, "Photosynthesis");
    assert_eq!(
        Close(en_best.accuracy),
        Close(en_short_fast.counts.accuracy())
    );

    let short_best = de_short.counts.wpm().max(en_short_fast.counts.wpm());
    let medium_best = en_medium.counts.wpm().max(entropy.counts.wpm());
    assert_eq!(
        stats
            .category_bests
            .iter()
            .map(|&(category, wpm)| (category, Close(wpm)))
            .collect::<Vec<_>>(),
        [
            (Category::Short, Close(short_best)),
            (Category::Medium, Close(medium_best))
        ]
    );

    let collection: Vec<(String, &str, Category)> = stats
        .collection
        .iter()
        .map(|c| (c.qid.to_string(), c.title.as_str(), c.longest))
        .collect();
    assert_eq!(
        collection,
        [
            ("Q11982".to_string(), "Fotosynthese", Category::Medium),
            ("Q48235".to_string(), "Entropy", Category::Medium),
        ]
    );
    assert_eq!(stats.collection[0].topic.as_str(), "biology");

    let unknown = get(&router, "/api/players/999/stats").await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn leaderboard_current_revision() {
    let (store, router) = fresh();
    let old = new_player(&router, "Old").await.id;
    let ada = new_player(&router, "Ada").await.id;
    let bob = new_player(&router, "Bob").await.id;
    record(
        &router,
        &finished(&router, old, "wikipedia/Q11982/en/short", 10).await,
    )
    .await;
    let before = leaderboard(&router, "wikipedia/Q11982/en/short").await;
    assert_eq!(before.len(), 1);

    let updated = app(&store, &updated_corpus("leaderboard_current_revision"));
    let ada_slow = finished(&updated, ada, "wikipedia/Q11982/en/short", 90).await;
    let ada_fast = finished(&updated, ada, "wikipedia/Q11982/en/short", 40).await;
    let bob_run = finished(&updated, bob, "wikipedia/Q11982/en/short", 60).await;
    for attempt in [&ada_slow, &ada_fast, &bob_run] {
        record(&updated, attempt).await;
    }
    let board = leaderboard(&updated, "wikipedia/Q11982/en/short").await;
    let rows: Vec<(&str, Close)> = board
        .iter()
        .map(|e| (e.name.as_str(), Close(e.wpm)))
        .collect();
    assert_eq!(
        rows,
        [
            ("Ada", Close(ada_fast.counts.wpm())),
            ("Bob", Close(bob_run.counts.wpm()))
        ]
    );
    assert!(
        leaderboard(&updated, "wikipedia/Q11982/de/short")
            .await
            .is_empty()
    );
    let missing = get(&updated, "/api/leaderboard/wikipedia/Q48235/en/short").await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
}

async fn resume_of(router: &Router, player: PlayerId, lang: &str) -> Vec<Resume> {
    let response = get(router, &format!("/api/players/{player}/resume?lang={lang}")).await;
    assert_eq!(
        response.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response.body)
    );
    response.json()
}

async fn marathon_run(
    router: &Router,
    player: PlayerId,
    from: u32,
    end: Option<u32>,
) -> NewAttempt {
    let response = get(
        router,
        &format!("/api/passages/wikipedia/Q11982/en/marathon?from={from}"),
    )
    .await;
    assert_eq!(response.status, StatusCode::OK, "from {from}");
    let passage: PassageResponse = response.json();
    let paragraphs = u32::try_from(passage.passage.paragraph_starts().len())
        .expect("a fixture passage fits u32");
    let typable = u32::try_from(passage.passage.typable_len()).expect("a fixture passage fits u32");
    NewAttempt {
        player,
        passage: passage.id,
        revision: passage.revision,
        counts: Counts {
            typed: if end.is_some() { 10 } else { typable },
            errors: 1,
            elapsed: Duration::from_secs(30),
        },
        completed: end.is_none(),
        start_paragraph: ParagraphIdx::from(from),
        end_paragraph: ParagraphIdx::from(end.unwrap_or(from + paragraphs - 1)),
    }
}

#[tokio::test]
async fn resume_point() {
    let (store, router) = fresh();
    let player = new_player(&router, "User").await.id;
    let other = new_player(&router, "Ada").await.id;
    assert!(resume_of(&router, player, "en").await.is_empty());

    record(&router, &marathon_run(&router, player, 0, Some(1)).await).await;
    let qid = "Q11982".parse().unwrap();
    let at = |from: u32| Resume {
        domain: "wikipedia".parse().unwrap(),
        qid,
        lang: api::Lang::En,
        from: ParagraphIdx::from(from),
        total: 4,
    };
    assert_eq!(resume_of(&router, player, "en").await, [at(1)]);
    assert!(resume_of(&router, player, "de").await.is_empty());
    assert!(resume_of(&router, other, "en").await.is_empty());

    record(&router, &marathon_run(&router, player, 1, Some(2)).await).await;
    assert_eq!(
        resume_of(&router, player, "en").await,
        [at(2)],
        "the newest stopped attempt decides"
    );

    record(&router, &marathon_run(&router, player, 2, None).await).await;
    assert!(
        resume_of(&router, player, "en").await.is_empty(),
        "a newer completed marathon leaves no resume point"
    );

    record(&router, &marathon_run(&router, other, 0, Some(3)).await).await;
    assert_eq!(resume_of(&router, other, "en").await, [at(3)]);
    let updated = app(&store, &updated_corpus("resume_point"));
    assert!(
        resume_of(&updated, other, "en").await.is_empty(),
        "an attempt on an older revision gives none"
    );

    let unknown = get(&router, "/api/players/999/resume?lang=en").await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    let bad_lang = get(&router, &format!("/api/players/{player}/resume?lang=fr")).await;
    assert_eq!(bad_lang.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn marathon_from_paragraph() {
    let (_, router) = fresh();
    let full = passage(&router, "wikipedia/Q11982/en/marathon")
        .await
        .passage;
    let starts = full.paragraph_starts().to_vec();
    assert_eq!(starts.len(), 4);
    for from in 0..4_u32 {
        let response = get(
            &router,
            &format!("/api/passages/wikipedia/Q11982/en/marathon?from={from}"),
        )
        .await;
        assert_eq!(response.status, StatusCode::OK, "from {from}");
        let tail: PassageResponse = response.json();
        assert_eq!(tail.id.to_string(), "wikipedia/Q11982/en/marathon");
        assert_eq!(tail.passage.first_paragraph(), ParagraphIdx::from(from));
        let skipped = from as usize;
        assert_eq!(tail.passage.paragraph_starts().len(), 4 - skipped);
        assert!(
            full.tokens().ends_with(tail.passage.tokens()),
            "from {from}"
        );
        assert_eq!(
            tail.passage.tokens().len(),
            full.tokens().len() - starts[skipped],
            "from {from} starts at the start of paragraph {from}"
        );
    }
    for missing in [
        "wikipedia/Q11982/en/marathon?from=4",
        "wikipedia/Q11982/en/marathon?from=-1",
        "wikipedia/Q11982/en/marathon?from=x",
        "wikipedia/Q11982/en/short?from=0",
        "wikipedia/Q11982/en/short?from=1",
    ] {
        let response = get(&router, &format!("/api/passages/{missing}")).await;
        assert_eq!(response.status, StatusCode::NOT_FOUND, "{missing}");
        assert_eq!(response.error(), ErrorCode::NotFound, "{missing}");
    }
}

#[tokio::test]
async fn static_fallback() {
    let (_, router) = fresh();
    let index = fs::read(fixture("site").join("index.html")).unwrap();
    for uri in ["/", "/index.html", "/library/Q11982", "/no/such/file.js"] {
        let response = get(&router, uri).await;
        assert_eq!(response.status, StatusCode::OK, "{uri}");
        assert_eq!(response.body, index, "{uri}");
    }
    let api = get(&router, "/api/no-such-route").await;
    assert_eq!(api.status, StatusCode::NOT_FOUND);
    assert_eq!(api.error(), ErrorCode::NotFound);
}

#[tokio::test]
async fn migration_from_empty() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("migration_from_empty");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("typologym.db");
    let version = |path: &Path| -> u32 {
        let connection = rusqlite::Connection::open(path).unwrap();
        connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap()
    };

    let store = Store::open(&path).unwrap();
    let first = new_player(&app(&store, &fixture("corpus")), "User").await;
    drop(store);
    assert_eq!(version(&path), SCHEMA_VERSION);

    let store = Store::open(&path).unwrap();
    assert_eq!(version(&path), SCHEMA_VERSION);
    let players: Vec<Player> = get(&app(&store, &fixture("corpus")), "/api/players")
        .await
        .json();
    assert_eq!(players, vec![first]);
    let journal: String = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(journal, "wal");
}

const POETRY: &str = r#"
id = "poetry"
license = "CC0 1.0"
license_url = "https://creativecommons.org/publicdomain/zero/1.0/"
name = { de = "Gedichte", en = "Poems" }
description = { de = "Alte Gedichte", en = "Old poems" }

[[topics]]
id = "ballads"
name = { de = "Balladen", en = "Ballads" }
"#;

const BALLAD: &str = "title: Der Erlkönig\nqid: Q1\nlang: de\ntopic: ballads\nrevision: 1\nurl: https://example.org/erlkoenig\nlicense: CC0 1.0\n\nWer reitet so spät durch Nacht und Wind? Es ist der Vater mit seinem Kind. Er hat den Knaben wohl in dem Arm, er fasst ihn sicher, er hält ihn warm. Mein Sohn, was birgst du so bang dein Gesicht? Siehst, Vater, du den Erlkönig nicht?\n";

fn two_domains(test: &str) -> PathBuf {
    let dir = updated_corpus(test);
    let poetry = dir.join("poetry");
    fs::create_dir_all(poetry.join("de")).expect("the target tmpdir is writable");
    fs::write(poetry.join("domain.toml"), POETRY).expect("the target tmpdir is writable");
    fs::write(poetry.join("de").join("erlkoenig.txt"), BALLAD)
        .expect("the target tmpdir is writable");
    fs::write(poetry.join("de").join("notes.md"), "not a text")
        .expect("the target tmpdir is writable");
    fs::write(dir.join("README.md"), "outside every domain")
        .expect("the target tmpdir is writable");
    fs::create_dir_all(dir.join("en")).expect("the target tmpdir is writable");
    fs::write(dir.join("en").join("stray.txt"), "not an article")
        .expect("the target tmpdir is writable");
    dir
}

fn load_error(dir: &Path) -> String {
    let error = CorpusIndex::load(dir).expect_err("the corpus is invalid");
    let mut message = error.to_string();
    let mut source = core::error::Error::source(&error);
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    message
}

#[tokio::test]
async fn domain_layout() {
    let dir = two_domains("domain_layout");
    let index = CorpusIndex::load(&dir).expect("two domains load");
    assert_eq!(index.len(), 4);
    let ids: Vec<&str> = index.domains().iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["poetry", "wikipedia"]);
    assert_eq!(index.skipped(), [dir.join("en")]);

    let store = Store::open_in_memory().unwrap();
    let router = app(&store, &dir);
    let domains: Vec<api::Domain> = get(&router, "/api/domains").await.json();
    assert_eq!(domains[0].name.en, "Poems");
    let topics: Vec<&str> = domains[1].topics.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(
        topics,
        [
            "biology",
            "physics",
            "chemistry",
            "earth-science",
            "mathematics",
            "computer-science"
        ]
    );
    let de: Vec<ArticleSummary> = get(&router, "/api/articles?lang=de").await.json();
    let listed: Vec<(&str, &str, &str)> = de
        .iter()
        .map(|a| (a.domain.as_str(), a.topic.as_str(), a.title.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            ("poetry", "ballads", "Der Erlkönig"),
            ("wikipedia", "biology", "Fotosynthese")
        ]
    );
    let ballad = passage(&router, "poetry/Q1/de/short").await;
    assert_eq!(ballad.id.to_string(), "poetry/Q1/de/short");
    assert_eq!(ballad.title, "Der Erlkönig");
    assert_eq!(
        get(&router, "/api/passages/poetry/Q11982/de/short")
            .await
            .status,
        StatusCode::NOT_FOUND
    );

    let player = new_player(&router, "User").await.id;
    let attempt = finished(&router, player, "poetry/Q1/de/short", 60).await;
    let result = record(&router, &attempt).await;
    assert_eq!(result.attempt.passage.to_string(), "poetry/Q1/de/short");

    let undeclared = two_domains("domain_layout_undeclared");
    fs::write(
        undeclared.join("poetry").join("de").join("erlkoenig.txt"),
        BALLAD.replace("topic: ballads", "topic: biology"),
    )
    .unwrap();
    let message = load_error(&undeclared);
    assert!(message.contains("erlkoenig.txt"), "{message}");
    assert!(message.contains("`biology`"), "{message}");
    assert!(message.contains("`poetry`"), "{message}");

    let renamed = two_domains("domain_layout_renamed");
    fs::write(
        renamed.join("poetry").join("domain.toml"),
        POETRY.replace("id = \"poetry\"", "id = \"poems\""),
    )
    .unwrap();
    let message = load_error(&renamed);
    assert!(message.contains("`poems`"), "{message}");

    let broken = two_domains("domain_layout_broken");
    fs::write(
        broken.join("poetry").join("domain.toml"),
        POETRY.replace("license_url", "licence_url"),
    )
    .unwrap();
    let message = load_error(&broken);
    assert!(message.contains("domain.toml"), "{message}");
    assert!(message.contains("licence_url"), "{message}");
}

#[tokio::test]
async fn score_ranking() {
    let (_, router) = fresh();
    let ada = new_player(&router, "Ada").await.id;
    let bob = new_player(&router, "Bob").await.id;
    let id = "wikipedia/Q11982/en/short";
    let fast = finished(&router, ada, id, 30).await;
    assert!(record(&router, &fast).await.personal_best);
    let mut flawless = finished(&router, ada, id, 120).await;
    flawless.counts.errors = 0;
    let result = record(&router, &flawless).await;
    assert!(result.personal_best, "accuracy ranks before WPM");
    assert_eq!(
        result.previous_best_wpm.map(Close),
        Some(Close(fast.counts.wpm()))
    );
    let faster = finished(&router, ada, id, 20).await;
    assert!(!record(&router, &faster).await.personal_best);
    let mut flawless_slower = finished(&router, ada, id, 240).await;
    flawless_slower.counts.errors = 0;
    assert!(!record(&router, &flawless_slower).await.personal_best);

    record(&router, &finished(&router, bob, id, 10).await).await;
    let board = leaderboard(&router, id).await;
    let rows: Vec<(&str, Close)> = board
        .iter()
        .map(|e| (e.name.as_str(), Close(e.wpm)))
        .collect();
    assert_eq!(
        rows,
        [
            ("Ada", Close(flawless.counts.wpm())),
            (
                "Bob",
                Close(finished(&router, bob, id, 10).await.counts.wpm())
            )
        ]
    );
    let stats = stats_of(&router, ada).await;
    let best = stats
        .bests
        .iter()
        .find(|b| b.passage.to_string() == id)
        .expect("the passage has a best");
    assert_eq!(Close(best.wpm), Close(flawless.counts.wpm()));
    assert_eq!(Close(best.accuracy), Close(1.0));
}

const SCHEMA_VERSION: u32 = 2;

const V1_SCHEMA: &str = "
    CREATE TABLE players (
        id INTEGER PRIMARY KEY,
        name TEXT NOT NULL,
        name_key TEXT NOT NULL UNIQUE,
        lang TEXT NOT NULL,
        created_ms INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE attempts (
        id INTEGER PRIMARY KEY,
        player_id INTEGER NOT NULL REFERENCES players(id),
        qid INTEGER NOT NULL,
        lang TEXT NOT NULL,
        category TEXT NOT NULL,
        revision INTEGER NOT NULL,
        typed INTEGER NOT NULL,
        errors INTEGER NOT NULL,
        elapsed_ms INTEGER NOT NULL,
        wpm REAL NOT NULL,
        accuracy REAL NOT NULL,
        completed INTEGER NOT NULL,
        start_paragraph INTEGER NOT NULL,
        end_paragraph INTEGER NOT NULL,
        ended_ms INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX attempts_player ON attempts(player_id, ended_ms);
    CREATE INDEX attempts_passage ON attempts(qid, lang, category, revision);
    INSERT INTO players (id, name, name_key, lang, created_ms)
        VALUES (1, 'User', 'user', 'en', 0);
    INSERT INTO attempts (player_id, qid, lang, category, revision, typed, errors, elapsed_ms,
            wpm, accuracy, completed, start_paragraph, end_paragraph, ended_ms)
        VALUES (1, 11982, 'en', 'short', 1000, 300, 3, 60000, 60.0, 0.99, 1, 0, 0, 1700000000000);
    PRAGMA user_version = 1;
";

fn earned(result: &AttemptResult) -> Vec<&str> {
    result.earned.iter().map(|a| a.id.as_str()).collect()
}

fn mark(attempt: &NewAttempt) -> (Close, Close) {
    (
        Close(attempt.counts.wpm()),
        Close(attempt.counts.accuracy()),
    )
}

fn closes(mark: Option<Mark>) -> Option<(Close, Close)> {
    mark.map(|mark| (Close(mark.wpm), Close(mark.accuracy)))
}

#[tokio::test]
async fn migration_v1_to_v2() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("migration_v1_to_v2");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("typologym.db");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(V1_SCHEMA)
        .unwrap();

    let store = Store::open(&path).unwrap();
    let version: u32 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
    let router = app(&store, &fixture("corpus"));
    let players: Vec<Player> = get(&router, "/api/players").await.json();
    assert_eq!(players.len(), 1);
    assert_eq!(players[0].challenge, None);
    let user = players[0].id;
    let stats = stats_of(&router, user).await;
    assert_eq!(stats.history.len(), 1);
    assert_eq!(
        stats.history[0].passage.to_string(),
        "wikipedia/Q11982/en/short"
    );
    assert_eq!(stats.bests.len(), 1);
    assert_eq!(
        leaderboard(&router, "wikipedia/Q11982/en/short")
            .await
            .len(),
        1
    );
    let attempt = finished(&router, user, "wikipedia/Q11982/en/short", 600).await;
    let result = record(&router, &attempt).await;
    assert_eq!(result.previous_best_wpm.map(Close), Some(Close(60.0)));
    assert!(earned(&result).contains(&"first-passage"));
}

#[tokio::test]
async fn stats_per_domain() {
    let dir = two_domains("stats_per_domain");
    fs::write(
        dir.join("poetry").join("de").join("erlkoenig.txt"),
        BALLAD
            .replace("qid: Q1\n", "qid: Q11982\n")
            .replace("revision: 1\n", "revision: 2000\n"),
    )
    .unwrap();
    let store = Store::open_in_memory().unwrap();
    let router = app(&store, &dir);
    let player = new_player(&router, "User").await.id;
    let other = new_player(&router, "Ada").await.id;
    let poem = finished(&router, player, "poetry/Q11982/de/short", 60).await;
    let wiki = finished(&router, player, "wikipedia/Q11982/de/short", 30).await;
    assert!(record(&router, &poem).await.personal_best);
    let result = record(&router, &wiki).await;
    assert!(
        result.personal_best,
        "a best in another domain is no previous best"
    );
    assert_eq!(result.previous_best_wpm, None);
    let ada = finished(&router, other, "wikipedia/Q11982/de/short", 90).await;
    record(&router, &ada).await;

    let profile = profile_of(&router, player).await;
    let domains: Vec<&str> = profile.domains.iter().map(|s| s.domain.as_str()).collect();
    assert_eq!(domains, ["poetry", "wikipedia"]);
    assert_eq!(
        profile.total,
        api::Totals {
            chars_typed: u64::from(poem.counts.typed + wiki.counts.typed),
            time_typed_ms: 90_000,
        }
    );
    let poetry = section(profile.clone(), "poetry");
    let passages = |stats: &Stats| -> Vec<String> {
        stats
            .history
            .iter()
            .map(|a| a.passage.to_string())
            .collect()
    };
    assert_eq!(passages(&poetry), ["poetry/Q11982/de/short"]);
    assert_eq!(poetry.bests.len(), 1);
    assert_eq!(Close(poetry.bests[0].wpm), Close(poem.counts.wpm()));
    assert_eq!(poetry.collection.len(), 1);
    assert_eq!(poetry.collection[0].title, "Der Erlkönig");
    assert_eq!(poetry.collection[0].topic.as_str(), "ballads");
    let wikipedia = section(profile, "wikipedia");
    assert_eq!(passages(&wikipedia), ["wikipedia/Q11982/de/short"]);
    assert_eq!(wikipedia.bests.len(), 1);
    assert_eq!(Close(wikipedia.bests[0].wpm), Close(wiki.counts.wpm()));
    assert_eq!(wikipedia.collection[0].title, "Fotosynthese");

    let board = |entries: Vec<LeaderboardEntry>| -> Vec<(String, Close)> {
        entries
            .into_iter()
            .map(|e| (e.name.to_string(), Close(e.wpm)))
            .collect()
    };
    assert_eq!(
        board(leaderboard(&router, "poetry/Q11982/de/short").await),
        [("User".to_string(), Close(poem.counts.wpm()))]
    );
    assert_eq!(
        board(leaderboard(&router, "wikipedia/Q11982/de/short").await),
        [
            ("User".to_string(), Close(wiki.counts.wpm())),
            ("Ada".to_string(), Close(ada.counts.wpm()))
        ]
    );
}

#[tokio::test]
async fn library_marks() {
    let (_, router) = fresh();
    let ada = new_player(&router, "Ada").await.id;
    let bob = new_player(&router, "Bob").await.id;
    let id = "wikipedia/Q11982/en/short";
    let bob_run = finished(&router, bob, id, 60).await;
    record(&router, &bob_run).await;
    let first = finished(&router, ada, id, 120).await;
    assert_eq!(
        record(&router, &first).await.challenge_met,
        None,
        "no challenge is set"
    );
    let response = put(
        &router,
        &format!("/api/players/{ada}/challenge"),
        &serde_json::json!({ "challenge": bob }),
    )
    .await;
    assert_eq!(response.status, StatusCode::OK);
    let slow = finished(&router, ada, id, 90).await;
    assert_eq!(record(&router, &slow).await.challenge_met, Some(false));
    let fast = finished(&router, ada, id, 30).await;
    let result = record(&router, &fast).await;
    assert_eq!(result.challenge_met, Some(true));
    assert!(earned(&result).contains(&"challenge-met"));
    let medium = finished(&router, ada, "wikipedia/Q11982/en/medium", 600).await;
    assert_eq!(
        record(&router, &medium).await.challenge_met,
        None,
        "the challenge has no best on the medium passage"
    );

    let library = |uri: String| {
        let router = router.clone();
        async move {
            let response = get(&router, &uri).await;
            assert_eq!(
                response.status,
                StatusCode::OK,
                "{uri}: {}",
                String::from_utf8_lossy(&response.body)
            );
            response.json::<DomainLibrary>()
        }
    };
    let mine = library(format!(
        "/api/domains/wikipedia/library?player={ada}&lang=en"
    ))
    .await;
    assert_eq!(mine.domain.as_str(), "wikipedia");
    assert_eq!(mine.challenge, Some(bob));
    let topics: Vec<(&str, u32, u32)> = mine
        .topics
        .iter()
        .map(|t| (t.topic.as_str(), t.tried, t.total))
        .collect();
    assert_eq!(
        topics,
        [
            ("biology", 1, 1),
            ("physics", 0, 1),
            ("chemistry", 0, 0),
            ("earth-science", 0, 0),
            ("mathematics", 0, 0),
            ("computer-science", 0, 0)
        ]
    );
    let titles: Vec<&str> = mine.articles.iter().map(|a| a.title.as_str()).collect();
    assert_eq!(titles, ["Photosynthesis", "Entropy"]);
    let photo = &mine.articles[0];
    assert!(photo.last_played_ms.is_some());
    assert_eq!(mine.articles[1].last_played_ms, None);
    let offered: Vec<Category> = photo.categories.iter().map(|c| c.0).collect();
    assert_eq!(offered, Category::ALL);
    let short = photo.categories[0].2;
    assert_eq!(closes(short.mine), Some(mark(&fast)), "the best by Score");
    assert_eq!(closes(short.challenge), Some(mark(&bob_run)));
    let medium_mark = photo.categories[1].2;
    assert_eq!(closes(medium_mark.mine), Some(mark(&medium)));
    assert_eq!(medium_mark.challenge, None);
    assert!(
        mine.articles[1]
            .categories
            .iter()
            .all(|c| c.2 == api::CategoryMark::default())
    );

    let theirs = library(format!(
        "/api/domains/wikipedia/library?player={bob}&lang=en"
    ))
    .await;
    assert_eq!(theirs.challenge, None);
    let short = theirs.articles[0].categories[0].2;
    assert_eq!(closes(short.mine), Some(mark(&bob_run)));
    assert_eq!(short.challenge, None);

    let anonymous = library("/api/domains/wikipedia/library".to_string()).await;
    let rows: Vec<(&str, api::Lang)> = anonymous
        .articles
        .iter()
        .map(|a| (a.title.as_str(), a.lang))
        .collect();
    assert_eq!(
        rows,
        [
            ("Fotosynthese", api::Lang::De),
            ("Photosynthesis", api::Lang::En),
            ("Entropy", api::Lang::En)
        ]
    );
    assert!(anonymous.topics.iter().all(|t| t.tried == 0));
    assert!(anonymous.articles.iter().all(|a| {
        a.last_played_ms.is_none()
            && a.categories
                .iter()
                .all(|c| c.2 == api::CategoryMark::default())
    }));

    for missing in [
        "/api/domains/poetry/library".to_string(),
        "/api/domains/Wiki/library".to_string(),
        "/api/domains/wikipedia/library?player=999".to_string(),
        "/api/domains/wikipedia/library?player=x".to_string(),
        "/api/domains/wikipedia/library?lang=fr".to_string(),
    ] {
        let response = get(&router, &missing).await;
        assert_eq!(response.status, StatusCode::NOT_FOUND, "{missing}");
        assert_eq!(response.error(), ErrorCode::NotFound, "{missing}");
    }
}

#[tokio::test]
async fn challenge_rules() {
    let (_, router) = fresh();
    let ada = new_player(&router, "Ada").await.id;
    let bob = new_player(&router, "Bob").await.id;
    let uri = format!("/api/players/{ada}/challenge");
    let set = |challenge: serde_json::Value| {
        let (router, uri) = (router.clone(), uri.clone());
        async move {
            put(
                &router,
                &uri,
                &serde_json::json!({ "challenge": challenge }),
            )
            .await
        }
    };
    let itself = set(serde_json::json!(ada)).await;
    assert_eq!(itself.status, StatusCode::BAD_REQUEST);
    assert_eq!(itself.error(), ErrorCode::InvalidChallenge);
    let unknown = set(serde_json::json!(999)).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.error(), ErrorCode::NotFound);
    let nobody = put(
        &router,
        "/api/players/999/challenge",
        &serde_json::json!({ "challenge": bob }),
    )
    .await;
    assert_eq!(nobody.status, StatusCode::NOT_FOUND);
    let malformed = send(&router, "PUT", &uri, Some("{".to_string())).await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    assert_eq!(malformed.error(), ErrorCode::InvalidChallenge);

    let response = set(serde_json::json!(bob)).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json::<Player>().challenge, Some(bob));
    let players: Vec<Player> = get(&router, "/api/players").await.json();
    let challenges: Vec<Option<PlayerId>> = players.iter().map(|p| p.challenge).collect();
    assert_eq!(challenges, [Some(bob), None]);

    let cleared = set(serde_json::Value::Null).await;
    assert_eq!(cleared.status, StatusCode::OK);
    assert_eq!(cleared.json::<Player>().challenge, None);
    let players: Vec<Player> = get(&router, "/api/players").await.json();
    assert!(players.iter().all(|p| p.challenge.is_none()));
}

#[tokio::test]
async fn achievements_earned_once() {
    let (_, router) = fresh();
    let ada = new_player(&router, "Ada").await.id;
    let uri = format!("/api/players/{ada}/achievements");
    let listed: Vec<AchievementState> = get(&router, &uri).await.json();
    assert_eq!(listed.len(), 32);
    assert!(listed.iter().all(|a| a.earned_ms.is_none()));

    let id = "wikipedia/Q11982/en/short";
    let first = record(&router, &finished(&router, ada, id, 600).await).await;
    assert!(earned(&first).contains(&"first-passage"));
    assert!(!earned(&first).contains(&"improved"));
    let shown = first
        .earned
        .iter()
        .find(|a| a.id.as_str() == "first-passage")
        .expect("the answer carries the achievement");
    assert_eq!(shown.title.en, "First passage");
    assert_eq!(shown.condition.de, "Schließe einen Abschnitt ab.");
    let second = record(&router, &finished(&router, ada, id, 500).await).await;
    assert!(second.personal_best);
    assert!(!earned(&second).contains(&"first-passage"));
    assert!(earned(&second).contains(&"improved"));
    let third = record(&router, &finished(&router, ada, id, 400).await).await;
    assert!(third.personal_best);
    assert!(earned(&third).is_empty(), "{:?}", third.earned);

    let listed: Vec<AchievementState> = get(&router, &uri).await.json();
    let earned_ms = |id: &str| {
        listed
            .iter()
            .find(|a| a.achievement.id.as_str() == id)
            .unwrap_or_else(|| panic!("{id} is listed"))
            .earned_ms
    };
    assert_eq!(earned_ms("first-passage"), Some(first.attempt.ended_ms));
    assert_eq!(earned_ms("improved"), Some(second.attempt.ended_ms));
    assert_eq!(earned_ms("first-marathon"), None);
    let unknown = get(&router, "/api/players/999/achievements").await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
}
