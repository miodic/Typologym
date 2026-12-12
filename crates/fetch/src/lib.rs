//! The corpus fetcher, which fills a domain directory under `corpus/` from Wikipedia.
//!
//! `sources` reads the source list, `client` talks to Wikimedia one request at a time, `extract` turns Parsoid HTML into corpus blocks, `update` looks up and renders one source, and `run` drives every source through a failure queue.
//! Every request goes through one `Client`, so its cadence holds for the whole run; the client never retries, and a rate limit only widens the spacing before the next request.
//! `store` writes an article to a temporary file, records its checksum in the domain's manifest, and only then renames it into place.
//! `extract` and `render` touch no network and no file, so the tests share them with the fetcher.

extern crate alloc;

mod client;
mod extract;
pub mod geography;
mod queue;
mod run;
mod sources;
mod store;
mod update;
pub mod vital;
mod wikidata;

use core::fmt;
use core::num::NonZeroU32;
use std::io;
use std::path::PathBuf;

use corpus::{Domain, InvalidValue, Lang, Qid, TopicId};

pub use client::Client;
pub(crate) use extract::extract;
pub use queue::PERSISTENT_ATTEMPTS;
pub(crate) use queue::{Failure, Queue};
pub use run::{Options, Summary, Verified, run, verify};
pub(crate) use sources::slug;
pub use sources::{Source, parse_sources};
pub(crate) use update::{BATCH, Found, fetch_html, header, lookup, render};
pub use ureq::config::IpFamily;

pub type Result<T> = core::result::Result<T, Error>;

pub fn parse_domain(src: &str) -> core::result::Result<Domain, toml::de::Error> {
    toml::from_str(src)
}

#[derive(Debug)]
pub enum Error {
    Network {
        url: String,
        source: Box<ureq::Error>,
    },
    Status {
        url: String,
        status: u16,
    },
    Response {
        url: String,
        problem: String,
    },
    MissingArticle {
        lang: Lang,
        title: String,
    },
    Source {
        line: NonZeroU32,
        problem: SourceProblem,
    },
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Manifest {
        path: PathBuf,
        source: Box<toml::de::Error>,
    },
    WrongItem {
        title: String,
        expected: Qid,
        found: Qid,
    },
    NoItem {
        title: String,
    },
    Rendered {
        path: PathBuf,
        problem: String,
    },
    Corrupt {
        path: PathBuf,
        problem: String,
    },
    ShortLookup {
        asked: usize,
        answered: usize,
    },
    Deadline,
    Index {
        problem: String,
    },
}

impl Error {
    #[must_use]
    pub(crate) const fn failure(&self) -> Failure {
        match self {
            Self::Network { .. }
            | Self::Response { .. }
            | Self::Io { .. }
            | Self::Corrupt { .. }
            | Self::Deadline => Failure::Transient,
            Self::Status { status, .. } => {
                if matches!(*status, 408 | 425 | 429) || *status >= 500 {
                    Failure::Transient
                } else {
                    Failure::Permanent
                }
            }
            Self::MissingArticle { .. }
            | Self::Source { .. }
            | Self::Manifest { .. }
            | Self::WrongItem { .. }
            | Self::NoItem { .. }
            | Self::Rendered { .. }
            | Self::ShortLookup { .. }
            | Self::Index { .. } => Failure::Permanent,
        }
    }
}

#[derive(Debug)]
pub enum SourceProblem {
    Shape,
    Topic(InvalidValue),
    UnknownTopic(TopicId),
    Qid(InvalidValue),
    SameFile { first: NonZeroU32, slug: String },
    NoFileName,
    FileName(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network { url, .. } => write!(f, "request to {url} failed"),
            Self::Status { url, status } => write!(f, "{url} answered HTTP {status}"),
            Self::Response { url, problem } => write!(f, "{url} answered {problem}"),
            Self::MissingArticle { lang, title } => {
                write!(f, "{lang}.wikipedia.org has no article for `{title}`")
            }
            Self::Source { line, problem } => match problem {
                SourceProblem::Shape => write!(
                    f,
                    "line {line} of the source list is not `topic: English title`"
                ),
                SourceProblem::Topic(invalid) => {
                    write!(f, "line {line} of the source list: {invalid}")
                }
                SourceProblem::UnknownTopic(topic) => write!(
                    f,
                    "line {line} of the source list names the topic `{topic}`, which domain.toml does not declare"
                ),
                SourceProblem::Qid(invalid) => {
                    write!(f, "line {line} of the source list: {invalid} after `|`")
                }
                SourceProblem::SameFile { first, slug } => write!(
                    f,
                    "line {line} of the source list repeats the file name `{slug}` of line {first}"
                ),
                SourceProblem::NoFileName => write!(
                    f,
                    "line {line} of the source list has a title with no ASCII letter or digit"
                ),
                SourceProblem::FileName(file) => write!(
                    f,
                    "line {line} of the source list names the file `{file}`, which is not lowercase ASCII letters, digits, and `-`"
                ),
            },
            Self::Io { path, .. } => write!(f, "{} could not be accessed", path.display()),
            Self::Manifest { path, .. } => {
                write!(f, "{} is not a valid domain manifest", path.display())
            }
            Self::WrongItem {
                title,
                expected,
                found,
            } => write!(
                f,
                "the English article `{title}` belongs to {found} and not to {expected}"
            ),
            Self::NoItem { title } => {
                write!(f, "the English article `{title}` has no Wikidata item")
            }
            Self::Rendered { path, problem } => {
                write!(f, "the article rendered for {} {problem}", path.display())
            }
            Self::Corrupt { path, problem } => {
                write!(f, "{} {problem}", path.display())
            }
            Self::ShortLookup { asked, answered } => {
                write!(f, "a lookup of {asked} sources returned {answered} results")
            }
            Self::Deadline => write!(f, "the next request would start after the deadline"),
            Self::Index { problem } => write!(f, "the index could not be built: {problem}"),
        }
    }
}

impl core::error::Error for Error {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Network { source, .. } => Some(source.as_ref()),
            Self::Io { source, .. } => Some(source),
            Self::Manifest { source, .. } => Some(source.as_ref()),
            Self::Status { .. }
            | Self::Response { .. }
            | Self::MissingArticle { .. }
            | Self::Source { .. }
            | Self::WrongItem { .. }
            | Self::NoItem { .. }
            | Self::Rendered { .. }
            | Self::Corrupt { .. }
            | Self::ShortLookup { .. }
            | Self::Deadline
            | Self::Index { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deterministic_failure_is_permanent() {
        let path = || PathBuf::from("corpus/geography/en/andorra.txt");
        let cases = [
            (
                Error::Rendered {
                    path: path(),
                    problem: "has no text".to_string(),
                },
                Failure::Permanent,
            ),
            (
                Error::NoItem {
                    title: "Andorra".to_string(),
                },
                Failure::Permanent,
            ),
            (
                Error::ShortLookup {
                    asked: 50,
                    answered: 49,
                },
                Failure::Permanent,
            ),
            (
                Error::Corrupt {
                    path: path(),
                    problem: "differs from the bytes written".to_string(),
                },
                Failure::Transient,
            ),
            (
                Error::Response {
                    url: "u".to_string(),
                    problem: "HTML that ends before </html>".to_string(),
                },
                Failure::Transient,
            ),
            (Error::Deadline, Failure::Transient),
        ];
        for (error, failure) in cases {
            assert_eq!(error.failure(), failure, "{error}");
        }
    }
}
