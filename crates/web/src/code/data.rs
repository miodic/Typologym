//! The data the code screens read: the shapes the server's code endpoints answer with.

use alloc::string::String;
use alloc::vec::Vec;

use coding::{Difficulty, DomainId, LocalizedText, ProblemId, Value, Verdict};
use corpus::Lang;

pub(crate) fn localized(text: &LocalizedText, lang: Lang) -> &str {
    match lang {
        Lang::De => &text.de,
        Lang::En => &text.en,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JudgeStatus {
    Ready,
    Unavailable,
}

/// A player's best on one problem: the best time and the fewest instructions, each over every accepted run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Best {
    pub(crate) time_ms: u64,
    pub(crate) instructions: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ProblemSummary {
    pub(crate) id: ProblemId,
    pub(crate) title: LocalizedText,
    pub(crate) difficulty: Difficulty,
    pub(crate) target_instructions: u64,
    pub(crate) best: Option<Best>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DomainSummary {
    pub(crate) id: DomainId,
    pub(crate) name: LocalizedText,
    pub(crate) problems: Vec<ProblemSummary>,
}

impl DomainSummary {
    pub(crate) fn solved(&self) -> usize {
        self.problems.iter().filter(|p| p.best.is_some()).count()
    }
}

/// A problem as the problem screen shows it: no test data.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ProblemView {
    pub(crate) domain: DomainId,
    pub(crate) id: ProblemId,
    pub(crate) title: LocalizedText,
    pub(crate) task: LocalizedText,
    pub(crate) difficulty: Difficulty,
    pub(crate) function: String,
    pub(crate) params: Vec<String>,
    pub(crate) starter: String,
    pub(crate) target_instructions: u64,
}

/// One submission of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Attempt {
    pub(crate) code: String,
    pub(crate) elapsed_ms: u64,
    pub(crate) first_submission: bool,
}

/// The test a wrong answer or a runtime error failed: its arguments and the value it expects.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FailingTest {
    pub(crate) args: Vec<Value>,
    pub(crate) expected: Value,
}

/// The run an accepted submission ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Solve {
    pub(crate) time_ms: u64,
    pub(crate) instructions: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SubmitResult {
    pub(crate) verdict: Verdict,
    pub(crate) failing: Option<FailingTest>,
    pub(crate) solved: Option<Solve>,
    /// The titles of the achievements this submission earned.
    pub(crate) earned: Vec<LocalizedText>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DomainProgress {
    pub(crate) name: LocalizedText,
    pub(crate) solved: u32,
    pub(crate) efficient: u32,
    pub(crate) total: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AchievementView {
    pub(crate) title: LocalizedText,
    pub(crate) condition: LocalizedText,
    /// Milliseconds since the Unix epoch.
    pub(crate) earned_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CodeProfile {
    pub(crate) domains: Vec<DomainProgress>,
    pub(crate) achievements: Vec<AchievementView>,
}
