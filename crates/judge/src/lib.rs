extern crate alloc;

use alloc::borrow::ToOwned as _;
use core::fmt;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

mod coding_standin;
mod sandbox;
mod server;

use coding_standin as coding;
pub use coding_standin::{
    HarnessReport, JudgeRequest, Problem, TestCase, TestOutcome, Value, Verdict,
};
use sandbox::Exit;
pub use sandbox::{Sandbox, landlock_abi};
pub use server::{bind, serve};

pub const DEFAULT_SOCKET: &str = "/run/typologym/judge.sock";

pub const USAGE: &str = "usage: typologym-judge --python PATH [--socket PATH]";

const MESSAGE_CAP: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub socket: PathBuf,
    pub python: PathBuf,
}

impl Config {
    pub fn from_args(args: impl IntoIterator<Item = OsString>) -> Result<Self, Error> {
        let mut socket = PathBuf::from(DEFAULT_SOCKET);
        let mut python = None;
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--socket") => {
                    socket = args.next().ok_or(Error::MissingValue("--socket"))?.into();
                }
                Some("--python") => {
                    python = Some(args.next().ok_or(Error::MissingValue("--python"))?.into());
                }
                _ => return Err(Error::UnknownArgument(arg)),
            }
        }
        Ok(Self {
            socket,
            python: python.ok_or(Error::MissingPython)?,
        })
    }
}

#[derive(Debug)]
pub enum Error {
    UnknownArgument(OsString),
    MissingValue(&'static str),
    MissingPython,
    Python {
        path: PathBuf,
        source: io::Error,
    },
    PythonLayout {
        path: PathBuf,
    },
    UnsupportedArch(&'static str),
    LibraryDir {
        path: PathBuf,
        source: landlock::PathFdError,
    },
    Landlock(landlock::RulesetError),
    Seccomp(seccompiler::BackendError),
    SelfTest {
        verdict: Verdict,
    },
    SocketInUse {
        path: PathBuf,
    },
    Bind {
        path: PathBuf,
        source: io::Error,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownArgument(arg) => write!(f, "unknown argument `{}`", arg.display()),
            Self::MissingValue(flag) => write!(f, "`{flag}` needs a path after it"),
            Self::MissingPython => f.write_str("`--python` names no interpreter"),
            Self::Python { path, .. } => {
                write!(f, "resolving the interpreter {} failed", path.display())
            }
            Self::PythonLayout { path } => write!(
                f,
                "the interpreter {} lies outside a `<root>/bin/` directory",
                path.display()
            ),
            Self::UnsupportedArch(arch) => write!(
                f,
                "the sandbox has no seccomp filter for the architecture `{arch}`"
            ),
            Self::LibraryDir { path, .. } => {
                write!(
                    f,
                    "opening {} for the Landlock ruleset failed",
                    path.display()
                )
            }
            Self::Landlock(_) => f.write_str("building the Landlock ruleset failed"),
            Self::Seccomp(_) => f.write_str("building the seccomp filter failed"),
            Self::SelfTest { verdict } => write!(
                f,
                "the self-test submission was judged {verdict:?} instead of accepted"
            ),
            Self::SocketInUse { path } => {
                write!(f, "another judge already listens on {}", path.display())
            }
            Self::Bind { path, .. } => write!(f, "listening on {} failed", path.display()),
        }
    }
}

impl core::error::Error for Error {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Python { source, .. } | Self::Bind { source, .. } => Some(source),
            Self::LibraryDir { source, .. } => Some(source),
            Self::Landlock(source) => Some(source),
            Self::Seccomp(source) => Some(source),
            Self::UnknownArgument(_)
            | Self::MissingValue(_)
            | Self::MissingPython
            | Self::PythonLayout { .. }
            | Self::UnsupportedArch(_)
            | Self::SelfTest { .. }
            | Self::SocketInUse { .. } => None,
        }
    }
}

impl From<landlock::RulesetError> for Error {
    fn from(source: landlock::RulesetError) -> Self {
        Self::Landlock(source)
    }
}

#[derive(Serialize)]
struct HarnessInput<'a> {
    code: &'a str,
    function: &'a str,
    tests: &'a [Vec<Value>],
    seccomp2: &'a str,
    checks: bool,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum HarnessOutput {
    Ok {
        outcomes: Vec<RawOutcome>,
        instructions: u64,
    },
    CompileError {
        line: u32,
        message: String,
    },
    RuntimeError {
        kind: String,
        message: String,
    },
    MemoryLimit,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawOutcome {
    Returned(Value),
    Raised { kind: String, message: String },
}

impl From<RawOutcome> for TestOutcome {
    fn from(raw: RawOutcome) -> Self {
        match raw {
            RawOutcome::Returned(value) => Self::Returned(value),
            RawOutcome::Raised { kind, message } => Self::Raised { kind, message },
        }
    }
}

pub fn run(request: &JudgeRequest, problem: &Problem, config: &Sandbox) -> Verdict {
    if request.tests.len() != problem.tests.len() {
        return judge_error(format_args!(
            "the request holds {} tests and the problem {}",
            request.tests.len(),
            problem.tests.len()
        ));
    }
    let input = HarnessInput {
        code: &request.code,
        function: &request.function,
        tests: &request.tests,
        seccomp2: config.stage2_hex(),
        checks: config.checks(),
    };
    let input = match serde_json::to_vec(&input) {
        Ok(input) => input,
        Err(error) => {
            return judge_error(format_args!("encoding the harness input failed: {error}"));
        }
    };
    match config.execute(&input) {
        Exit::Output(stdout) => judge_output(&stdout, problem),
        Exit::Signal(libc::SIGXCPU | libc::SIGKILL) | Exit::WallLimit => Verdict::TimeLimit,
        Exit::Signal(signal) => Verdict::RuntimeError {
            test: None,
            kind: "crash".to_owned(),
            message: format!("the interpreter was killed by signal {signal}"),
        },
        Exit::OutputLimit => Verdict::RuntimeError {
            test: None,
            kind: "OutputLimit".to_owned(),
            message: format!("the returned values exceeded {} bytes", sandbox::STDOUT_CAP),
        },
        Exit::Failed { code, stderr } => judge_error(format_args!(
            "the harness exited with code {code:?}: {}",
            tail(stderr.trim_end(), MESSAGE_CAP)
        )),
        Exit::Start(error) => judge_error(format_args!("starting the interpreter failed: {error}")),
    }
}

fn judge_output(stdout: &[u8], problem: &Problem) -> Verdict {
    let output = match serde_json::from_slice::<HarnessOutput>(stdout) {
        Ok(output) => output,
        Err(error) => return judge_error(format_args!("the harness answer is malformed: {error}")),
    };
    match output {
        HarnessOutput::Ok {
            outcomes,
            instructions,
        } => {
            if outcomes.len() != problem.tests.len() {
                return judge_error(format_args!(
                    "the harness answered {} of {} tests",
                    outcomes.len(),
                    problem.tests.len()
                ));
            }
            let report = HarnessReport {
                outcomes: outcomes.into_iter().map(TestOutcome::from).collect(),
                instructions,
            };
            coding::judge_compare(problem, &report)
        }
        HarnessOutput::CompileError { line, message } => Verdict::CompileError { line, message },
        HarnessOutput::RuntimeError { kind, message } => Verdict::RuntimeError {
            test: None,
            kind,
            message,
        },
        HarnessOutput::MemoryLimit => Verdict::MemoryLimit,
    }
}

fn judge_error(reason: fmt::Arguments<'_>) -> Verdict {
    Verdict::JudgeError {
        reason: reason.to_string(),
    }
}

fn tail(text: &str, max: usize) -> &str {
    let mut start = text.len().saturating_sub(max);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

pub fn self_test(sandbox: &Sandbox) -> Result<(), Error> {
    let problem = self_test_problem();
    let request = JudgeRequest {
        code: "import math\n\ndef add(a, b):\n    return math.floor(a) + b\n".to_owned(),
        function: problem.function.clone(),
        tests: problem.tests.iter().map(|test| test.args.clone()).collect(),
    };
    match run(&request, &problem, sandbox) {
        Verdict::Accepted { .. } => Ok(()),
        verdict => Err(Error::SelfTest { verdict }),
    }
}

fn self_test_problem() -> Problem {
    let test = |a: i64, b: i64| TestCase {
        args: vec![Value::Int(a), Value::Int(b)],
        expected: Value::Int(a + b),
        tolerance: None,
        edge: false,
    };
    Problem {
        function: "add".to_owned(),
        params: vec!["a".to_owned(), "b".to_owned()],
        target_instructions: 100,
        tests: vec![test(1, 2), test(-3, 3)],
    }
}

pub const fn verdict_kind(verdict: &Verdict) -> &'static str {
    match verdict {
        Verdict::Accepted { .. } => "accepted",
        Verdict::WrongAnswer { .. } => "wrong-answer",
        Verdict::CompileError { .. } => "compile-error",
        Verdict::RuntimeError { .. } => "runtime-error",
        Verdict::TimeLimit => "time-limit",
        Verdict::MemoryLimit => "memory-limit",
        Verdict::JudgeError { .. } => "judge-error",
    }
}
