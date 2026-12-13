//! The shared JSON types of the server and the UI.

#![no_std]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::str::FromStr;

use serde::{Deserialize, Serialize};

pub use achievements::{Achievement, AchievementId};
pub use coding::{
    Difficulty, Domain as CodeDomain, DomainId as CodeDomainId, ProblemId, Value, Verdict,
    VerdictKind,
};
pub use corpus::{
    Category, Domain, DomainId, InvalidValue, Lang, LocalizedText, ParagraphIdx, Passage, Qid,
    Revision, TopicId, TopicInfo,
};
pub use typing::Counts;

pub const NAME_MAX_CHARS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PlayerId(i64);

impl PlayerId {
    #[must_use]
    pub const fn get(self) -> i64 {
        self.0
    }
}

impl From<i64> for PlayerId {
    fn from(id: i64) -> Self {
        Self(id)
    }
}

impl FromStr for PlayerId {
    type Err = InvalidValue;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.parse()
            .map(Self)
            .map_err(|_| InvalidValue::new("player id", s))
    }
}

impl fmt::Display for PlayerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PlayerName(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidName {
    Empty,
    TooLong { chars: usize },
    Control { ch: char },
}

impl fmt::Display for InvalidName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("a player name is empty after trimming"),
            Self::TooLong { chars } => write!(
                f,
                "a player name of {chars} characters exceeds the maximum {NAME_MAX_CHARS}"
            ),
            Self::Control { ch } => {
                write!(f, "a player name holds the control character {ch:?}")
            }
        }
    }
}

impl core::error::Error for InvalidName {}

impl PlayerName {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn key(&self) -> String {
        self.0.to_lowercase()
    }
}

impl TryFrom<String> for PlayerName {
    type Error = InvalidName;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        let trimmed = name.trim();
        if let Some(ch) = trimmed.chars().find(|ch| ch.is_control()) {
            return Err(InvalidName::Control { ch });
        }
        match trimmed.chars().count() {
            0 => Err(InvalidName::Empty),
            chars if chars > NAME_MAX_CHARS => Err(InvalidName::TooLong { chars }),
            _ if trimmed.len() == name.len() => Ok(Self(name)),
            _ => Ok(Self(String::from(trimmed))),
        }
    }
}

impl From<PlayerName> for String {
    fn from(name: PlayerName) -> Self {
        name.0
    }
}

impl fmt::Display for PlayerName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Player {
    pub id: PlayerId,
    pub name: PlayerName,
    pub lang: Lang,
    pub challenge: Option<PlayerId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewPlayer {
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetLang {
    pub lang: Lang,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeRequest {
    pub challenge: Option<PlayerId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PassageId {
    pub domain: DomainId,
    pub qid: Qid,
    pub lang: Lang,
    pub category: Category,
}

impl FromStr for PassageId {
    type Err = InvalidValue;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut parts = s.split('/');
        let (Some(domain), Some(qid), Some(lang), Some(category), None) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            return Err(InvalidValue::new("passage id", s));
        };
        Ok(Self {
            domain: domain.parse()?,
            qid: qid.parse()?,
            lang: lang.parse()?,
            category: category.parse()?,
        })
    }
}

impl fmt::Display for PassageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}/{}/{}/{}",
            self.domain, self.qid, self.lang, self.category
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArticleSummary {
    pub domain: DomainId,
    pub qid: Qid,
    pub lang: Lang,
    pub topic: TopicId,
    pub title: String,
    pub categories: Vec<(Category, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassageResponse {
    pub id: PassageId,
    pub title: String,
    pub url: String,
    pub revision: Revision,
    pub license: String,
    pub passage: Passage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewAttempt {
    pub player: PlayerId,
    pub passage: PassageId,
    pub revision: Revision,
    pub counts: Counts,
    pub completed: bool,
    pub start_paragraph: ParagraphIdx,
    pub end_paragraph: ParagraphIdx,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attempt {
    pub passage: PassageId,
    pub title: String,
    pub counts: Counts,
    pub wpm: f64,
    pub accuracy: f64,
    pub completed: bool,
    pub start_paragraph: ParagraphIdx,
    pub end_paragraph: ParagraphIdx,
    pub ended_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AttemptResult {
    pub attempt: Attempt,
    pub personal_best: bool,
    pub previous_best_wpm: Option<f64>,
    pub earned: Vec<Achievement>,
    pub challenge_met: Option<bool>,
    pub challenge_mark: Option<Mark>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Best {
    pub passage: PassageId,
    pub title: String,
    pub wpm: f64,
    pub accuracy: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collected {
    pub qid: Qid,
    pub topic: TopicId,
    pub title: String,
    pub longest: Category,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub domain: DomainId,
    pub history: Vec<Attempt>,
    pub bests: Vec<Best>,
    pub category_bests: Vec<(Lang, Category, f64)>,
    pub collection: Vec<Collected>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Totals {
    pub chars_typed: u64,
    pub time_typed_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub domains: Vec<Stats>,
    pub total: Totals,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub wpm: f64,
    pub accuracy: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct CategoryMark {
    pub mine: Option<Mark>,
    pub challenge: Option<Mark>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArticleRow {
    pub qid: Qid,
    pub lang: Lang,
    pub topic: TopicId,
    pub title: String,
    pub categories: Vec<(Category, u32, CategoryMark)>,
    pub last_played_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicProgress {
    pub topic: TopicId,
    pub tried: u32,
    pub total: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DomainLibrary {
    pub domain: DomainId,
    pub challenge: Option<PlayerId>,
    pub topics: Vec<TopicProgress>,
    pub articles: Vec<ArticleRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementState {
    pub achievement: Achievement,
    pub earned_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeaderboardEntry {
    pub name: PlayerName,
    pub wpm: f64,
    pub accuracy: f64,
    pub ended_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resume {
    pub domain: DomainId,
    pub qid: Qid,
    pub lang: Lang,
    pub from: ParagraphIdx,
    pub total: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeBest {
    pub time_ms: u64,
    pub instructions: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemSummary {
    pub id: ProblemId,
    pub title: LocalizedText,
    pub difficulty: Difficulty,
    pub target_instructions: u64,
    pub best: Option<CodeBest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeDomainSummary {
    pub domain: CodeDomain,
    pub problems: Vec<ProblemSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemView {
    pub domain: CodeDomainId,
    pub id: ProblemId,
    pub title: LocalizedText,
    pub task: LocalizedText,
    pub difficulty: Difficulty,
    pub function: String,
    pub params: Vec<String>,
    pub starter: String,
    pub target_instructions: u64,
    pub tests: u32,
}

/// The longest run a submission may report; the server rejects a larger `Submission::elapsed_ms`.
pub const MAX_ELAPSED_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Submission {
    pub player: PlayerId,
    pub domain: CodeDomainId,
    pub problem: ProblemId,
    pub code: String,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeSolve {
    pub elapsed_ms: u64,
    pub instructions: u64,
    pub efficient: bool,
    pub previous: Option<CodeBest>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FailingTest {
    pub args: Vec<Value>,
    pub expected: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubmissionResult {
    pub verdict: Verdict,
    pub solved: Option<CodeSolve>,
    pub earned: Vec<Achievement>,
    pub failing: Option<FailingTest>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "judge", rename_all = "snake_case")]
pub enum JudgeStatus {
    Ready,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeDomainProgress {
    pub domain: CodeDomainId,
    pub solved: u32,
    pub total: u32,
    pub bests: Vec<(ProblemId, CodeBest)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeProfile {
    pub domains: Vec<CodeDomainProgress>,
    pub achievements: Vec<AchievementState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidName,
    NameTaken,
    NotFound,
    InvalidAttempt,
    InvalidChallenge,
    InvalidSubmission,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Error {
    pub code: ErrorCode,
    pub detail: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.detail)
    }
}

impl core::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn player_name() {
        let accepted = [
            ("User", "User"),
            ("  Ärger  ", "Ärger"),
            ("ß", "ß"),
            (&"ö".repeat(32), &"ö".repeat(32)),
            (" a b ", "a b"),
        ];
        for (input, name) in accepted {
            let parsed = PlayerName::try_from(input.to_string()).unwrap();
            assert_eq!(parsed.as_str(), name);
        }
        let rejected = [
            ("", InvalidName::Empty),
            ("   ", InvalidName::Empty),
            ("\t\n", InvalidName::Empty),
            (&"a".repeat(33), InvalidName::TooLong { chars: 33 }),
            ("a\u{7}b", InvalidName::Control { ch: '\u{7}' }),
            ("a\nb", InvalidName::Control { ch: '\n' }),
        ];
        for (input, error) in rejected {
            assert_eq!(
                PlayerName::try_from(input.to_string()),
                Err(error),
                "{input:?}"
            );
        }
        let json: Result<PlayerName, _> = serde_json::from_str(r#""  ""#);
        assert!(json.is_err());
        let name = PlayerName::try_from("ÄRGER".to_string()).unwrap();
        assert_eq!(name.key(), "ärger");
    }

    #[test]
    fn passage_id() {
        let id: PassageId = "wikipedia/Q11982/de/short".parse().unwrap();
        assert_eq!(id.domain.as_str(), "wikipedia");
        assert_eq!(id.qid.to_string(), "Q11982");
        assert_eq!(id.lang, Lang::De);
        assert_eq!(id.category, Category::Short);
        assert_eq!(id.to_string(), "wikipedia/Q11982/de/short");
        for bad in [
            "",
            "Q11982/de/short",
            "wikipedia/Q11982/de",
            "wikipedia/Q11982/de/short/x",
            "wikipedia/11982/de/short",
            "wikipedia/Q11982/fr/short",
            "wikipedia/Q11982/de/tiny",
            "wikipedia/Q11982//short",
            "Wikipedia/Q11982/de/short",
            "/Q11982/de/short",
        ] {
            assert!(bad.parse::<PassageId>().is_err(), "{bad}");
        }
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(
            json,
            r#"{"domain":"wikipedia","qid":11982,"lang":"de","category":"short"}"#
        );
        assert_eq!(serde_json::from_str::<PassageId>(&json).unwrap(), id);
    }
}
