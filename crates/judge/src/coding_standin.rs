// Phase A stand-in for the protocol types of `coding`, shaped like the Interface of step 04.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<Value>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestCase {
    pub args: Vec<Value>,
    pub expected: Value,
    pub tolerance: Option<f64>,
    pub edge: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    pub function: String,
    pub params: Vec<String>,
    pub target_instructions: u64,
    pub tests: Vec<TestCase>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JudgeRequest {
    pub code: String,
    pub function: String,
    pub tests: Vec<Vec<Value>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TestOutcome {
    Returned(Value),
    Raised { kind: String, message: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct HarnessReport {
    pub outcomes: Vec<TestOutcome>,
    pub instructions: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Verdict {
    Accepted {
        instructions: u64,
    },
    WrongAnswer {
        test: u32,
        got: Value,
    },
    CompileError {
        line: u32,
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

pub(crate) fn judge_compare(problem: &Problem, report: &HarnessReport) -> Verdict {
    for (idx, (test, outcome)) in problem.tests.iter().zip(&report.outcomes).enumerate() {
        let test_idx = u32::try_from(idx).unwrap_or(u32::MAX);
        match outcome {
            TestOutcome::Returned(got) => {
                if !equal(got, &test.expected, test.tolerance) {
                    return Verdict::WrongAnswer {
                        test: test_idx,
                        got: got.clone(),
                    };
                }
            }
            TestOutcome::Raised { kind, message } => {
                return Verdict::RuntimeError {
                    test: Some(test_idx),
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

fn equal(got: &Value, expected: &Value, tolerance: Option<f64>) -> bool {
    match (got, expected) {
        (Value::Float(g), Value::Float(e)) => (g - e).abs() <= tolerance.unwrap_or(0.0),
        (Value::Int(g), Value::Float(e)) => (*g as f64 - e).abs() <= tolerance.unwrap_or(0.0),
        (Value::List(g), Value::List(e)) => {
            g.len() == e.len() && g.iter().zip(e).all(|(g, e)| equal(g, e, tolerance))
        }
        _ => got == expected,
    }
}
