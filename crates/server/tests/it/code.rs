use alloc::sync::Arc;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Mutex;
use std::thread;

use api::{
    Achievement, CodeDomainSummary, CodeProfile, JudgeStatus, ProblemView, Submission,
    SubmissionResult, Value, Verdict,
};
use server::{Judge, ProblemSet};

use super::*;

const SUBMISSIONS: &str = "/api/code/submissions";

fn problems() -> ProblemSet {
    ProblemSet::load(&fixture("problems")).expect("the fixture problem set loads")
}

fn socket_path(test: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("typologym-{}-{test}.sock", std::process::id()));
    let _ = fs::remove_file(&path);
    path
}

#[derive(Debug, Clone, Default)]
struct Requests(Arc<Mutex<Vec<serde_json::Value>>>);

impl Requests {
    fn taken(&self) -> Vec<serde_json::Value> {
        self.0.lock().expect("the fake judge never panics").clone()
    }
}

fn fake_judge(test: &str, verdicts: Vec<Verdict>) -> (PathBuf, Requests) {
    let path = socket_path(test);
    let listener = UnixListener::bind(&path).expect("the fake judge binds");
    let requests = Requests::default();
    let seen = requests.clone();
    thread::spawn(move || {
        let mut verdicts = verdicts.into_iter();
        let mut held: Vec<UnixStream> = Vec::new();
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut line = String::new();
            let read = BufReader::new(&stream).read_line(&mut line);
            if read.is_err() {
                continue;
            }
            let request: serde_json::Value =
                serde_json::from_str(&line).unwrap_or(serde_json::Value::Null);
            if request.get("ping").is_some() {
                let _ = stream.write_all(b"{\"pong\":true}\n");
                continue;
            }
            seen.0
                .lock()
                .expect("the fake judge never panics")
                .push(request);
            match verdicts.next() {
                Some(verdict) => {
                    let mut answer = serde_json::to_vec(&verdict).expect("a verdict serializes");
                    answer.push(b'\n');
                    let _ = stream.write_all(&answer);
                }
                None => held.push(stream),
            }
        }
    });
    (path, requests)
}

fn code_app(store: &Store, judge: Judge) -> Router {
    let corpus = CorpusIndex::load(&fixture("corpus")).expect("the fixture corpus loads");
    router(AppState::new(
        store.clone(),
        corpus,
        problems(),
        judge,
        fixture("site"),
    ))
}

fn submission(player: PlayerId, domain: &str, problem: &str, first: bool) -> Submission {
    Submission {
        player,
        domain: domain.parse().expect("a fixture domain id"),
        problem: problem.parse().expect("a fixture problem id"),
        code: "def f():\n    pass\n".to_string(),
        elapsed_ms: 42_000,
        first_submission: first,
    }
}

async fn submit(router: &Router, submission: &Submission) -> SubmissionResult {
    let response = post(router, SUBMISSIONS, submission).await;
    assert_eq!(
        response.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response.body)
    );
    response.json()
}

fn ids(earned: &[Achievement]) -> Vec<&str> {
    earned.iter().map(|a| a.id.as_str()).collect()
}

async fn code_profile(router: &Router, player: PlayerId) -> CodeProfile {
    let response = get(router, &format!("/api/players/{player}/code")).await;
    assert_eq!(response.status, StatusCode::OK);
    response.json()
}

#[tokio::test]
async fn problems_load() {
    let set = problems();
    assert_eq!(set.len(), 3);
    let domains: Vec<(&str, usize)> = set
        .domains()
        .map(|(domain, count)| (domain.id.as_str(), count))
        .collect();
    assert_eq!(domains, [("math", 2), ("strings", 1)]);

    let store = Store::open_in_memory().unwrap();
    let router = code_app(&store, Judge::new(socket_path("problems_load")));
    let listed: Vec<CodeDomainSummary> = get(&router, "/api/code/domains").await.json();
    let problems: Vec<(&str, Vec<(&str, u8)>)> = listed
        .iter()
        .map(|summary| {
            (
                summary.domain.id.as_str(),
                summary
                    .problems
                    .iter()
                    .map(|p| (p.id.as_str(), p.difficulty.get()))
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        problems,
        [
            ("math", vec![("factorial", 1), ("gcd", 2)]),
            ("strings", vec![("reverse", 1)])
        ]
    );
    assert!(
        listed
            .iter()
            .all(|d| d.problems.iter().all(|p| p.best.is_none()))
    );

    let copy = |test: &str| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
        let _ = fs::remove_dir_all(&dir);
        for domain in ["math", "strings"] {
            fs::create_dir_all(dir.join(domain)).unwrap();
            for entry in fs::read_dir(fixture("problems").join(domain)).unwrap() {
                let path = entry.unwrap().path();
                if path.is_file() {
                    fs::copy(&path, dir.join(domain).join(path.file_name().unwrap())).unwrap();
                }
            }
        }
        dir
    };
    let load_error = |dir: &Path| {
        let error = ProblemSet::load(dir).expect_err("the problem set is invalid");
        let mut message = error.to_string();
        let mut source = core::error::Error::source(&error);
        while let Some(cause) = source {
            message.push_str(": ");
            message.push_str(&cause.to_string());
            source = cause.source();
        }
        message
    };
    let broken = copy("problems_load_broken");
    let gcd = broken.join("math").join("gcd.toml");
    let text = fs::read_to_string(&gcd).unwrap();
    fs::write(&gcd, text.replace("difficulty = 2", "difficulty = 7")).unwrap();
    let message = load_error(&broken);
    assert!(message.contains("gcd.toml"), "{message}");
    assert!(message.contains('7'), "{message}");

    let moved = copy("problems_load_moved");
    let reverse = moved.join("strings").join("reverse.toml");
    let text = fs::read_to_string(&reverse).unwrap();
    fs::write(
        &reverse,
        text.replace("domain = \"strings\"", "domain = \"math\""),
    )
    .unwrap();
    let message = load_error(&moved);
    assert!(message.contains("reverse.toml"), "{message}");
    assert!(message.contains("`math`"), "{message}");

    let renamed = copy("problems_load_renamed");
    fs::rename(
        renamed.join("math").join("gcd.toml"),
        renamed.join("math").join("divisor.toml"),
    )
    .unwrap();
    let message = load_error(&renamed);
    assert!(message.contains("divisor.toml"), "{message}");
    assert!(message.contains("`gcd`"), "{message}");

    let missing = load_error(&fixture("no-such-problems"));
    assert!(missing.contains("no-such-problems"), "{missing}");
}

#[tokio::test]
async fn submission_accepted() {
    let (socket, requests) = fake_judge(
        "submission_accepted",
        vec![
            Verdict::Accepted { instructions: 900 },
            Verdict::Accepted { instructions: 200 },
        ],
    );
    let store = Store::open_in_memory().unwrap();
    let router = code_app(&store, Judge::new(socket));
    let ada = new_player(&router, "Ada").await.id;
    let first = submit(&router, &submission(ada, "math", "gcd", false)).await;
    assert_eq!(first.verdict, Verdict::Accepted { instructions: 900 });
    let solve = first.solved.expect("an accepted submission solves");
    assert_eq!(solve.elapsed_ms, 42_000);
    assert_eq!(solve.instructions, 900);
    assert!(!solve.efficient, "900 is above the target 250");
    assert_eq!(solve.previous, None);
    assert_eq!(first.failing, None);

    let mut faster = submission(ada, "math", "gcd", false);
    faster.elapsed_ms = 50_000;
    let second = submit(&router, &faster).await;
    let solve = second.solved.expect("an accepted submission solves");
    assert!(solve.efficient);
    assert_eq!(
        solve.previous,
        Some(api::CodeBest {
            time_ms: 42_000,
            instructions: 900
        })
    );

    let sent = requests.taken();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["code"], "def f():\n    pass\n");
    assert_eq!(sent[0]["problem"]["id"], "gcd");
    assert_eq!(
        sent[0]["problem"]["tests"].as_array().map(Vec::len),
        Some(5)
    );

    let listed: Vec<CodeDomainSummary> = get(&router, &format!("/api/code/domains?player={ada}"))
        .await
        .json();
    let gcd = listed[0]
        .problems
        .iter()
        .find(|p| p.id.as_str() == "gcd")
        .unwrap();
    assert_eq!(
        gcd.best,
        Some(api::CodeBest {
            time_ms: 42_000,
            instructions: 200
        })
    );
    let profile = code_profile(&router, ada).await;
    let math = &profile.domains[0];
    assert_eq!(math.domain.as_str(), "math");
    assert_eq!((math.solved, math.total), (1, 2));
    assert_eq!(math.bests.len(), 1);
    let unknown = get(&router, "/api/code/domains?player=999").await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn submission_wrong() {
    let (socket, _) = fake_judge(
        "submission_wrong",
        vec![
            Verdict::WrongAnswer {
                test: 1,
                got: Value::Str("tset".into()),
            },
            Verdict::CompileError {
                line: Some(2),
                message: "invalid syntax".into(),
            },
        ],
    );
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("submission_wrong");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("typologym.db");
    let store = Store::open(&path).unwrap();
    let router = code_app(&store, Judge::new(socket));
    let ada = new_player(&router, "Ada").await.id;
    let wrong = submit(&router, &submission(ada, "strings", "reverse", true)).await;
    assert!(matches!(
        wrong.verdict,
        Verdict::WrongAnswer { test: 1, .. }
    ));
    assert_eq!(wrong.solved, None);
    assert!(wrong.earned.is_empty());
    let failing = wrong.failing.expect("a wrong answer names its test");
    assert_eq!(failing.args, [Value::Str("Straße".into())]);
    assert_eq!(failing.expected, Value::Str("eßartS".into()));
    let broken = submit(&router, &submission(ada, "strings", "reverse", false)).await;
    assert!(matches!(broken.verdict, Verdict::CompileError { .. }));
    assert_eq!(broken.failing, None);

    let profile = code_profile(&router, ada).await;
    assert!(
        profile
            .domains
            .iter()
            .all(|d| d.solved == 0 && d.bests.is_empty())
    );
    assert!(profile.achievements.iter().all(|a| a.earned_ms.is_none()));
    assert_eq!(count(&path, "code_runs"), 2);
    assert_eq!(count(&path, "code_solves"), 0);

    for (name, body) in [
        (
            "unknown problem",
            serde_json::to_value(submission(ada, "strings", "palindrome", false)).unwrap(),
        ),
        (
            "unknown domain",
            serde_json::to_value(submission(ada, "poetry", "reverse", false)).unwrap(),
        ),
    ] {
        let response = post(&router, SUBMISSIONS, &body).await;
        assert_eq!(response.status, StatusCode::NOT_FOUND, "{name}");
    }
    let nobody = post(
        &router,
        SUBMISSIONS,
        &submission(PlayerId::from(999), "strings", "reverse", false),
    )
    .await;
    assert_eq!(nobody.status, StatusCode::BAD_REQUEST);
    assert_eq!(nobody.error(), ErrorCode::InvalidSubmission);
    let malformed = send(&router, "POST", SUBMISSIONS, Some("{".to_string())).await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    assert_eq!(malformed.error(), ErrorCode::InvalidSubmission);
}

fn count(path: &Path, table: &str) -> i64 {
    rusqlite::Connection::open(path)
        .expect("the test database opens")
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .expect("the table exists")
}

#[tokio::test]
async fn judge_down() {
    let store = Store::open_in_memory().unwrap();
    let router = code_app(&store, Judge::new(socket_path("judge_down")));
    let ada = new_player(&router, "Ada").await.id;
    let result = submit(&router, &submission(ada, "math", "gcd", true)).await;
    let Verdict::JudgeError { reason } = result.verdict else {
        panic!("{:?}", result.verdict);
    };
    assert!(reason.contains("judge_down.sock"), "{reason}");
    assert_eq!(result.solved, None);
    let status: JudgeStatus = get(&router, "/api/code/status").await.json();
    assert_eq!(status, JudgeStatus::Unavailable);
    assert_eq!(
        get(&router, "/api/code/status").await.body,
        br#"{"judge":"unavailable"}"#
    );

    let (socket, _) = fake_judge("judge_up", Vec::new());
    let router = code_app(&store, Judge::new(socket));
    let status: JudgeStatus = get(&router, "/api/code/status").await.json();
    assert_eq!(status, JudgeStatus::Ready);
}

#[tokio::test]
async fn judge_timeout() {
    let (socket, _) = fake_judge("judge_timeout", Vec::new());
    let store = Store::open_in_memory().unwrap();
    let judge = Judge::new(socket).with_answer_timeout(Duration::from_millis(300));
    let router = code_app(&store, judge);
    let ada = new_player(&router, "Ada").await.id;
    let result = submit(&router, &submission(ada, "math", "gcd", true)).await;
    let Verdict::JudgeError { reason } = result.verdict else {
        panic!("{:?}", result.verdict);
    };
    assert!(reason.contains("300 ms"), "{reason}");
}

#[tokio::test]
async fn code_achievements() {
    let accepted = Verdict::Accepted { instructions: 10 };
    let (socket, _) = fake_judge(
        "code_achievements",
        vec![accepted.clone(), accepted.clone(), accepted],
    );
    let store = Store::open_in_memory().unwrap();
    let router = code_app(&store, Judge::new(socket));
    let ada = new_player(&router, "Ada").await.id;
    let first = submit(&router, &submission(ada, "math", "factorial", true)).await;
    let earned = ids(&first.earned);
    let solve = first
        .earned
        .iter()
        .find(|a| a.id.as_str() == "first-solve")
        .expect("the answer carries the achievement");
    assert_eq!(solve.title.en, "First solve");
    for id in ["first-solve", "math-first", "first-try", "math-basics"] {
        assert!(earned.contains(&id), "{id} in {earned:?}");
    }
    assert!(!earned.contains(&"math-master"), "{earned:?}");
    let again = submit(&router, &submission(ada, "math", "factorial", true)).await;
    assert!(again.earned.is_empty(), "{:?}", again.earned);
    let gcd = submit(&router, &submission(ada, "math", "gcd", false)).await;
    let earned = ids(&gcd.earned);
    assert!(earned.contains(&"math-master"), "{earned:?}");
    assert!(earned.contains(&"math-efficient"), "{earned:?}");
    assert!(!earned.contains(&"first-solve"), "{earned:?}");

    let profile = code_profile(&router, ada).await;
    let earned_ms = |id: &str| {
        profile
            .achievements
            .iter()
            .find(|a| a.achievement.id.as_str() == id)
            .unwrap_or_else(|| panic!("{id} is listed"))
            .earned_ms
    };
    assert!(earned_ms("first-solve").is_some());
    assert!(earned_ms("strings-first").is_none());
    assert!(earned_ms("full-set").is_none());
    let text: Vec<api::AchievementState> =
        get(&router, &format!("/api/players/{ada}/achievements"))
            .await
            .json();
    assert!(
        text.iter().all(|a| a.earned_ms.is_none()),
        "code achievements stay out of the text list"
    );
    let unknown = get(&router, "/api/players/999/code").await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn no_expected_leak() {
    let store = Store::open_in_memory().unwrap();
    let router = code_app(&store, Judge::new(socket_path("no_expected_leak")));
    let response = get(&router, "/api/code/problems/strings/reverse").await;
    assert_eq!(response.status, StatusCode::OK);
    let body = String::from_utf8_lossy(&response.body).into_owned();
    for hidden in ["tsetrepus", "supertest", "eßartS", "expected", "args"] {
        assert!(!body.contains(hidden), "{hidden} leaks: {body}");
    }
    let view: ProblemView = response.json();
    assert_eq!(view.id.as_str(), "reverse");
    assert_eq!(view.domain.as_str(), "strings");
    assert_eq!(view.function, "reverse");
    assert_eq!(view.params, ["text"]);
    assert!(view.starter.starts_with("def reverse(text):"));
    assert_eq!(view.tests, 3);
    for missing in [
        "/api/code/problems/strings/palindrome",
        "/api/code/problems/poetry/reverse",
        "/api/code/problems/Strings/reverse",
    ] {
        let response = get(&router, missing).await;
        assert_eq!(response.status, StatusCode::NOT_FOUND, "{missing}");
        assert_eq!(response.error(), ErrorCode::NotFound, "{missing}");
    }
}
