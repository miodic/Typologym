//! The corpus: the text format of one article, its adaptation into typable text, and the passages cut from it.
//!
//! An `Article` that `parse` returns is canonical, and `write` writes the canonical form of any article, so `parse(write(a)) == a.canonical()`.
//! `Lang::is_typable` is the one definition of the typable set, and `adapt` emits `Span::Text` only from characters it accepts.
//! Paragraphs are numbered over the whole article from 0, in order, and a `ParagraphIdx` always counts in that numbering.

#![no_std]

extern crate alloc;

mod adapt;
mod article;
mod format;
mod passage;

use alloc::string::{String, ToString};
use core::fmt;
use core::num::NonZeroU32;
use core::str::FromStr;

use serde::{Deserialize, Serialize};

pub use adapt::{adapt, normalize_latex};
pub use article::{Article, Block, Header, HeadingLevel, Span};
pub use format::{ParseError, ParseErrorKind, parse, parse_header, write};
pub use passage::{Passage, Style, Token};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidValue {
    expected: &'static str,
    found: String,
}

impl InvalidValue {
    #[must_use]
    pub fn new(expected: &'static str, found: &str) -> Self {
        Self {
            expected,
            found: found.to_string(),
        }
    }

    #[must_use]
    pub const fn expected(&self) -> &'static str {
        self.expected
    }

    #[must_use]
    pub fn found(&self) -> &str {
        &self.found
    }
}

impl fmt::Display for InvalidValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` is not a valid {}", self.found, self.expected)
    }
}

impl core::error::Error for InvalidValue {}

pub const CC_BY_SA_4_0: &str = "CC BY-SA 4.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Lang {
    De,
    En,
}

impl Lang {
    pub const ALL: [Self; 2] = [Self::De, Self::En];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::De => "de",
            Self::En => "en",
        }
    }

    #[must_use]
    pub const fn is_typable(self, ch: char) -> bool {
        if ch == ' ' || ch.is_ascii_graphic() {
            return true;
        }
        match self {
            Self::De => matches!(ch, 'ä' | 'ö' | 'ü' | 'Ä' | 'Ö' | 'Ü' | 'ß'),
            Self::En => false,
        }
    }
}

impl FromStr for Lang {
    type Err = InvalidValue;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|lang| lang.as_str() == s)
            .ok_or_else(|| InvalidValue::new("language", s))
    }
}

impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Topic {
    Biology,
    Physics,
    Chemistry,
    EarthScience,
    Mathematics,
    ComputerScience,
}

impl Topic {
    pub const ALL: [Self; 6] = [
        Self::Biology,
        Self::Physics,
        Self::Chemistry,
        Self::EarthScience,
        Self::Mathematics,
        Self::ComputerScience,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Biology => "biology",
            Self::Physics => "physics",
            Self::Chemistry => "chemistry",
            Self::EarthScience => "earth-science",
            Self::Mathematics => "mathematics",
            Self::ComputerScience => "computer-science",
        }
    }
}

impl FromStr for Topic {
    type Err = InvalidValue;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|topic| topic.as_str() == s)
            .ok_or_else(|| InvalidValue::new("topic", s))
    }
}

impl fmt::Display for Topic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    Short,
    Medium,
    Long,
    Marathon,
}

impl Category {
    pub const ALL: [Self; 4] = [Self::Short, Self::Medium, Self::Long, Self::Marathon];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Short => "short",
            Self::Medium => "medium",
            Self::Long => "long",
            Self::Marathon => "marathon",
        }
    }
}

impl FromStr for Category {
    type Err = InvalidValue;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|category| category.as_str() == s)
            .ok_or_else(|| InvalidValue::new("length category", s))
    }
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Qid(NonZeroU32);

impl Qid {
    #[must_use]
    pub const fn get(self) -> NonZeroU32 {
        self.0
    }
}

impl From<NonZeroU32> for Qid {
    fn from(id: NonZeroU32) -> Self {
        Self(id)
    }
}

impl FromStr for Qid {
    type Err = InvalidValue;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidValue::new("Wikidata id", s);
        let digits = s.strip_prefix('Q').ok_or_else(invalid)?;
        if !is_canonical_decimal(digits) {
            return Err(invalid());
        }
        digits
            .parse::<NonZeroU32>()
            .map(Self)
            .map_err(|_| invalid())
    }
}

impl fmt::Display for Qid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Q{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Revision(u64);

impl Revision {
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl From<u64> for Revision {
    fn from(id: u64) -> Self {
        Self(id)
    }
}

impl fmt::Display for Revision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ParagraphIdx(u32);

impl ParagraphIdx {
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl From<u32> for ParagraphIdx {
    fn from(idx: u32) -> Self {
        Self(idx)
    }
}

impl fmt::Display for ParagraphIdx {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

fn is_canonical_decimal(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && bytes.iter().all(u8::is_ascii_digit)
        && (bytes.len() == 1 || bytes.first() != Some(&b'0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for lang in Lang::ALL {
            assert_eq!(lang.as_str().parse(), Ok(lang));
        }
        for topic in Topic::ALL {
            assert_eq!(topic.as_str().parse(), Ok(topic));
        }
        for category in Category::ALL {
            assert_eq!(category.as_str().parse(), Ok(category));
        }
        assert!("fr".parse::<Lang>().is_err());
    }

    #[test]
    fn qid_accepts_only_its_display_form() {
        let qid: Qid = "Q11982".parse().unwrap();
        assert_eq!(qid.to_string(), "Q11982");
        for bad in ["", "Q", "Q0", "Q012", "q1", "Q+1", "Q1a", "Q99999999999"] {
            assert!(bad.parse::<Qid>().is_err(), "{bad}");
        }
    }
}
