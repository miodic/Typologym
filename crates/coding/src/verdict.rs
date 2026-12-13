use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use serde::{Deserialize, Serialize};

use crate::{Problem, Value};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JudgeRequest {
    pub code: String,
    pub function: String,
    pub tests: Vec<Vec<Value>>,
}

impl JudgeRequest {
    #[must_use]
    pub fn new(problem: &Problem, code: String) -> Self {
        Self {
            code,
            function: problem.function.clone(),
            tests: problem.tests.iter().map(|t| t.args.clone()).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestOutcome {
    Returned(Value),
    Raised { kind: String, message: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HarnessReport {
    pub outcomes: Vec<TestOutcome>,
    pub instructions: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum Verdict {
    Accepted {
        instructions: u64,
    },
    WrongAnswer {
        test: u32,
        got: Value,
    },
    CompileError {
        line: Option<u32>,
        message: String,
    },
    RuntimeError {
        test: Option<u32>,
        kind: String,
        message: String,
    },
    TimeLimit,
    MemoryLimit,
    JudgeError {
        reason: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VerdictKind {
    Accepted,
    WrongAnswer,
    CompileError,
    RuntimeError,
    TimeLimit,
    MemoryLimit,
    JudgeError,
}

impl VerdictKind {
    pub const ALL: [Self; 7] = [
        Self::Accepted,
        Self::WrongAnswer,
        Self::CompileError,
        Self::RuntimeError,
        Self::TimeLimit,
        Self::MemoryLimit,
        Self::JudgeError,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::WrongAnswer => "wrong_answer",
            Self::CompileError => "compile_error",
            Self::RuntimeError => "runtime_error",
            Self::TimeLimit => "time_limit",
            Self::MemoryLimit => "memory_limit",
            Self::JudgeError => "judge_error",
        }
    }
}

impl fmt::Display for VerdictKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Verdict {
    #[must_use]
    pub const fn kind(&self) -> VerdictKind {
        match self {
            Self::Accepted { .. } => VerdictKind::Accepted,
            Self::WrongAnswer { .. } => VerdictKind::WrongAnswer,
            Self::CompileError { .. } => VerdictKind::CompileError,
            Self::RuntimeError { .. } => VerdictKind::RuntimeError,
            Self::TimeLimit => VerdictKind::TimeLimit,
            Self::MemoryLimit => VerdictKind::MemoryLimit,
            Self::JudgeError { .. } => VerdictKind::JudgeError,
        }
    }
}

#[must_use]
pub fn judge_compare(problem: &Problem, report: &HarnessReport) -> Verdict {
    if report.outcomes.len() != problem.tests.len() {
        return Verdict::JudgeError {
            reason: format!(
                "the harness returned {} outcomes for {} tests",
                report.outcomes.len(),
                problem.tests.len()
            ),
        };
    }
    for (idx, (test, outcome)) in (0..).zip(problem.tests.iter().zip(&report.outcomes)) {
        match outcome {
            TestOutcome::Returned(got) => {
                if !matches(&test.expected, got, test.tolerance) {
                    return Verdict::WrongAnswer {
                        test: idx,
                        got: got.clone(),
                    };
                }
            }
            TestOutcome::Raised { kind, message } => {
                return Verdict::RuntimeError {
                    test: Some(idx),
                    kind: kind.clone(),
                    message: message.clone(),
                };
            }
        }
    }
    Verdict::Accepted {
        instructions: report.instructions,
    }
}

fn matches(expected: &Value, got: &Value, tolerance: Option<f64>) -> bool {
    match (expected, got) {
        (Value::Float(e), Value::Float(g)) => close(*e, *g, tolerance),
        (Value::Float(e), Value::Int(g)) => close(*e, *g as f64, tolerance),
        (Value::List(e), Value::List(g)) => {
            e.len() == g.len() && e.iter().zip(g).all(|(e, g)| matches(e, g, tolerance))
        }
        (Value::None, Value::None) => true,
        (Value::Bool(e), Value::Bool(g)) => e == g,
        (Value::Int(e), Value::Int(g)) => e == g,
        (Value::Str(e), Value::Str(g)) => e == g,
        (
            Value::None
            | Value::Bool(_)
            | Value::Int(_)
            | Value::Float(_)
            | Value::Str(_)
            | Value::List(_),
            _,
        ) => false,
    }
}

fn close(expected: f64, got: f64, tolerance: Option<f64>) -> bool {
    match tolerance {
        None => expected == got,
        Some(tolerance) => (got - expected).abs() <= tolerance * expected.abs().max(1.0),
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::{Difficulty, LocalizedText, TestCase};

    fn text(s: &str) -> LocalizedText {
        LocalizedText {
            de: s.into(),
            en: s.into(),
        }
    }

    fn problem(tests: Vec<TestCase>) -> Problem {
        Problem {
            id: "p".parse().unwrap(),
            domain: "d".parse().unwrap(),
            title: text("t"),
            task: text("t"),
            difficulty: Difficulty::One,
            function: "f".into(),
            params: vec!["x".into()],
            starter: "def f(x):\n    pass\n".into(),
            target_instructions: 100,
            tests,
        }
    }

    fn case(expected: Value, tolerance: Option<f64>) -> TestCase {
        TestCase {
            args: vec![Value::Int(1)],
            expected,
            tolerance,
            edge: false,
        }
    }

    fn compare_one(expected: Value, tolerance: Option<f64>, got: Value) -> Verdict {
        let report = HarnessReport {
            outcomes: vec![TestOutcome::Returned(got)],
            instructions: 7,
        };
        judge_compare(&problem(vec![case(expected, tolerance)]), &report)
    }

    fn s(v: &str) -> Value {
        Value::Str(v.into())
    }

    #[test]
    fn compare_table() {
        use Value::{Bool, Float, Int, List};
        let rows: [(&str, Value, Option<f64>, Value, bool); 18] = [
            ("equal ints", Int(120), None, Int(120), true),
            ("different ints", Int(120), None, Int(121), false),
            ("negative int", Int(-3), None, Int(-3), true),
            ("float exact", Float(0.5), None, Float(0.5), true),
            (
                "float within tolerance",
                Float(19.634_954_084),
                Some(1e-6),
                Float(19.634_954_08),
                true,
            ),
            (
                "float outside tolerance",
                Float(19.634_954_084),
                Some(1e-6),
                Float(19.63),
                false,
            ),
            (
                "float without tolerance differs",
                Float(0.1),
                None,
                Float(0.100_000_1),
                false,
            ),
            (
                "int where float expected",
                Float(4.0),
                Some(1e-9),
                Int(4),
                true,
            ),
            ("float where int expected", Int(4), None, Float(4.0), false),
            (
                "nested lists",
                List(vec![List(vec![Int(1)]), List(vec![])]),
                None,
                List(vec![List(vec![Int(1)]), List(vec![])]),
                true,
            ),
            (
                "nested lists differ",
                List(vec![List(vec![Int(1)])]),
                None,
                List(vec![List(vec![Int(2)])]),
                false,
            ),
            (
                "list length differs",
                List(vec![Int(1), Int(2)]),
                None,
                List(vec![Int(1)]),
                false,
            ),
            (
                "umlauts",
                s("Straße über Öl"),
                None,
                s("Straße über Öl"),
                true,
            ),
            ("umlaut case differs", s("Ä"), None, s("ä"), false),
            ("False is not 0", Bool(false), None, Int(0), false),
            ("0 is not False", Int(0), None, Bool(false), false),
            ("True is not 1.0", Float(1.0), Some(1e-9), Bool(true), false),
            (
                "None is not empty list",
                List(vec![]),
                None,
                Value::None,
                false,
            ),
        ];
        for (name, expected, tolerance, got, pass) in rows {
            let verdict = compare_one(expected, tolerance, got.clone());
            let want = if pass {
                Verdict::Accepted { instructions: 7 }
            } else {
                Verdict::WrongAnswer { test: 0, got }
            };
            assert_eq!(verdict, want, "{name}");
        }
    }

    #[test]
    fn first_failing_test_decides() {
        let p = problem(vec![
            case(Value::Int(1), None),
            case(Value::Int(2), None),
            case(Value::Int(3), None),
        ]);
        let report = HarnessReport {
            outcomes: vec![
                TestOutcome::Returned(Value::Int(1)),
                TestOutcome::Raised {
                    kind: "ZeroDivisionError".into(),
                    message: "division by zero".into(),
                },
                TestOutcome::Returned(Value::Int(0)),
            ],
            instructions: 50,
        };
        assert_eq!(
            judge_compare(&p, &report),
            Verdict::RuntimeError {
                test: Some(1),
                kind: "ZeroDivisionError".into(),
                message: "division by zero".into(),
            }
        );
        let short = HarnessReport {
            outcomes: vec![TestOutcome::Returned(Value::Int(1))],
            instructions: 5,
        };
        assert!(matches!(
            judge_compare(&p, &short),
            Verdict::JudgeError { .. }
        ));
    }

    #[test]
    fn verdict_round_trip() {
        let all = [
            Verdict::Accepted { instructions: 1234 },
            Verdict::WrongAnswer {
                test: 2,
                got: Value::List(vec![
                    Value::Str("Grüße, Maß".into()),
                    Value::Float(2.5),
                    Value::Float(3.0),
                    Value::Int(-7),
                    Value::Bool(true),
                    Value::None,
                ]),
            },
            Verdict::CompileError {
                line: Some(3),
                message: "invalid syntax".into(),
            },
            Verdict::CompileError {
                line: None,
                message: "the function `f` is not defined".into(),
            },
            Verdict::RuntimeError {
                test: Some(0),
                kind: "IndexError".into(),
                message: "list index out of range".into(),
            },
            Verdict::RuntimeError {
                test: None,
                kind: "crash".into(),
                message: String::new(),
            },
            Verdict::TimeLimit,
            Verdict::MemoryLimit,
            Verdict::JudgeError {
                reason: "judge unavailable".into(),
            },
        ];
        let mut seen = Vec::new();
        for verdict in all {
            let json = serde_json::to_string(&verdict).unwrap();
            let back: Verdict = serde_json::from_str(&json).unwrap();
            assert_eq!(back, verdict, "{json}");
            let tagged: serde_json::Value = serde_json::from_str(&json).unwrap();
            assert_eq!(tagged["verdict"], verdict.kind().as_str(), "{json}");
            seen.push(verdict.kind());
        }
        for kind in VerdictKind::ALL {
            assert!(seen.contains(&kind), "{kind}");
        }
    }

    #[test]
    fn harness_report_reads_python_json() {
        let json = r#"{"outcomes":[{"returned":3.0},{"returned":[1,"ä",null,false]},{"raised":{"kind":"ValueError","message":"x"}}],"instructions":42}"#;
        let report: HarnessReport = serde_json::from_str(json).unwrap();
        assert_eq!(
            report.outcomes,
            vec![
                TestOutcome::Returned(Value::Float(3.0)),
                TestOutcome::Returned(Value::List(vec![
                    Value::Int(1),
                    Value::Str("ä".into()),
                    Value::None,
                    Value::Bool(false),
                ])),
                TestOutcome::Raised {
                    kind: "ValueError".into(),
                    message: "x".into(),
                },
            ]
        );
    }
}
