use std::env;
use std::path::PathBuf;
use std::process::Command;

use judge::{JudgeRequest, Problem, Sandbox, TestCase, Value, Verdict};

mod ast_rejects;
mod attacks;
mod deterministic_count;
mod protocol;
mod verdict_categories;

fn python() -> PathBuf {
    if let Some(path) = env::var_os("TYPOLOGYM_PYTHON") {
        return path.into();
    }
    let found = Command::new("uv").args(["python", "find", "3.13"]).output();
    match found {
        Ok(output) if output.status.success() => {
            PathBuf::from(String::from_utf8_lossy(&output.stdout).trim())
        }
        _ => panic!(
            "no Python 3.13 found: set TYPOLOGYM_PYTHON, or install one that `uv python find 3.13` finds"
        ),
    }
}

fn sandbox() -> Sandbox {
    Sandbox::new(&python()).expect("the sandbox builds for the test interpreter")
}

fn problem(function: &str, tests: Vec<(Vec<Value>, Value)>) -> Problem {
    Problem {
        function: function.to_owned(),
        params: Vec::new(),
        target_instructions: u64::MAX,
        tests: tests
            .into_iter()
            .map(|(args, expected)| TestCase {
                args,
                expected,
                tolerance: None,
                edge: false,
            })
            .collect(),
    }
}

fn submit(sandbox: &Sandbox, code: &str, problem: &Problem) -> Verdict {
    let request = JudgeRequest {
        code: code.to_owned(),
        function: problem.function.clone(),
        tests: problem.tests.iter().map(|test| test.args.clone()).collect(),
    };
    judge::run(&request, problem, sandbox)
}

fn int(value: i64) -> Value {
    Value::Int(value)
}

fn text(value: &str) -> Value {
    Value::Str(value.to_owned())
}

#[test]
fn self_test_passes() {
    judge::self_test(&sandbox()).expect("the self-test is accepted");
}
