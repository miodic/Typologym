//! The corpus fetcher, which fills `corpus/` from Wikipedia.
//!
//! `sources` reads the source list, `client` talks to Wikimedia one request at a time, `extract` turns Parsoid HTML into corpus blocks, and `update` ties them together for one source.
//! Every request goes through one `Client`, so the spacing between requests and the retry on a rate limit hold for the whole run.
//! `extract` and `render` touch no network and no file, so the tests and a run over cached HTML share them with the fetcher.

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

pub use client::{Cadence, CadenceChange, Client};
pub use extract::extract;
pub use queue::{ATTEMPTS, Failure, Moved, Queue};
pub use run::{Options, Summary, Verified, run, verify};
pub use sources::{Source, parse_sources, slug};
pub use store::{MANIFEST, Manifest};
pub use update::{BATCH, Found, Remote, fetch_html, header, lookup, render};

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
    Corrupt {
        path: PathBuf,
        problem: String,
    },
    Index {
        problem: String,
    },
}

impl Error {
    #[must_use]
    pub const fn failure(&self) -> Failure {
        match self {
            Self::Network { .. }
            | Self::Response { .. }
            | Self::Io { .. }
            | Self::Corrupt { .. } => Failure::Transient,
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
            Self::Corrupt { path, problem } => {
                write!(f, "{} {problem}", path.display())
            }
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
            | Self::Corrupt { .. }
            | Self::Index { .. } => None,
        }
    }
}
