use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::thread;

use serde_json::json;

use super::*;

fn start() -> PathBuf {
    let path = env::temp_dir().join(format!("typologym-judge-test-{}.sock", std::process::id()));
    let listener = judge::bind(&path).expect("the test socket binds");
    let sandbox = sandbox();
    thread::spawn(move || judge::serve(&listener, &sandbox));
    path
}

fn ask(stream: &mut BufReader<UnixStream>, line: &str) -> serde_json::Value {
    let writer = stream.get_mut();
    writer
        .write_all(line.as_bytes())
        .expect("the request is written");
    writer.write_all(b"\n").expect("the request is written");
    let mut answer = String::new();
    stream.read_line(&mut answer).expect("the answer is read");
    serde_json::from_str(&answer).expect("the answer is JSON")
}

fn verdict(answer: serde_json::Value) -> Verdict {
    serde_json::from_value(answer).expect("the answer is a verdict")
}

#[test]
fn protocol() {
    let path = start();
    let mut stream = BufReader::new(UnixStream::connect(&path).expect("the judge accepts"));

    assert_eq!(ask(&mut stream, r#"{"ping":true}"#), json!({"pong": true}));

    let answer = verdict(ask(&mut stream, "{not json"));
    assert!(matches!(answer, Verdict::JudgeError { .. }), "{answer:?}");
    let answer = verdict(ask(&mut stream, r#"{"code":"def f():\n    return 1\n"}"#));
    assert!(matches!(answer, Verdict::JudgeError { .. }), "{answer:?}");

    let problem = problem("f", vec![(vec![int(2)], int(3))]);
    let request = json!({"code": "def f(x):\n    return x + 1\n", "problem": problem});
    let answer = verdict(ask(&mut stream, &request.to_string()));
    assert!(matches!(answer, Verdict::Accepted { .. }), "{answer:?}");

    assert_eq!(ask(&mut stream, r#"{"ping":true}"#), json!({"pong": true}));

    let second = BufReader::new(UnixStream::connect(&path).expect("the judge accepts"));
    let mut second = second;
    assert_eq!(ask(&mut second, r#"{"ping":true}"#), json!({"pong": true}));
    let _ = std::fs::remove_file(&path);
}
