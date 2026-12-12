#![no_std]

extern crate alloc;

mod code;
mod text;

use alloc::string::String;
use core::fmt;

use serde::{Deserialize, Serialize};

pub use code::{CodeCounts, ProblemRef, code_achievements, earned_code};
pub use coding::LocalizedText;
pub use text::{TextCounts, category_slot, earned_text, text_achievements};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AchievementId(String);

impl AchievementId {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for AchievementId {
    fn from(id: String) -> Self {
        Self(id)
    }
}

impl fmt::Display for AchievementId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Achievement {
    pub id: AchievementId,
    pub title: LocalizedText,
    pub condition: LocalizedText,
}
