#![no_std]

extern crate alloc;

mod problem;
mod verdict;

use alloc::string::String;
use core::fmt;
use core::str::FromStr;

use serde::{Deserialize, Serialize};

pub use problem::{Difficulty, InvalidDifficulty, Problem, TestCase, Value};
pub use verdict::{HarnessReport, JudgeRequest, TestOutcome, Verdict, judge_compare};

pub const SLUG_MAX_CHARS: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidSlug {
    expected: &'static str,
    found: String,
}

impl InvalidSlug {
    #[must_use]
    pub const fn expected(&self) -> &'static str {
        self.expected
    }

    #[must_use]
    pub fn found(&self) -> &str {
        &self.found
    }
}

impl fmt::Display for InvalidSlug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` is not a valid {}: use 1 to {SLUG_MAX_CHARS} lowercase ASCII letters, digits, and `-`",
            self.found, self.expected
        )
    }
}

impl core::error::Error for InvalidSlug {}

fn check_slug(s: String, expected: &'static str) -> Result<String, InvalidSlug> {
    let valid = !s.is_empty()
        && s.len() <= SLUG_MAX_CHARS
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if valid {
        Ok(s)
    } else {
        Err(InvalidSlug { expected, found: s })
    }
}

macro_rules! slug {
    ($name:ident, $what:literal) => {
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = InvalidSlug;

            fn try_from(s: String) -> Result<Self, Self::Error> {
                check_slug(s, $what).map(Self)
            }
        }

        impl FromStr for $name {
            type Err = InvalidSlug;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Self::try_from(String::from(s))
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> Self {
                id.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

slug!(DomainId, "code domain id");
slug!(ProblemId, "problem id");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalizedText {
    pub de: String,
    pub en: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Domain {
    pub id: DomainId,
    pub name: LocalizedText,
    pub description: LocalizedText,
    pub license: String,
    pub license_url: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        for ok in [
            "math",
            "a",
            "two-words",
            "x9",
            "abcdefghijabcdefghijabcdefghij12",
        ] {
            assert_eq!(ok.parse::<DomainId>().unwrap().as_str(), ok, "{ok}");
        }
        for bad in [
            "",
            "Math",
            "with_underscore",
            "ä",
            "a b",
            "abcdefghijabcdefghijabcdefghij123",
        ] {
            assert!(bad.parse::<ProblemId>().is_err(), "{bad}");
        }
    }
}
