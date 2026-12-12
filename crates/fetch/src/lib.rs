//! The corpus fetcher, which fills `corpus/` from Wikipedia.
//!
//! `sources` reads the source list, `client` talks to Wikimedia one request at a time, `extract` turns Parsoid HTML into corpus blocks, and `update` ties them together for one source.
//! Every request goes through one `Client`, so the spacing between requests and the retry on a rate limit hold for the whole run.
//! `extract` and `render` touch no network and no file, so the tests and a run over cached HTML share them with the fetcher.

mod client;
mod extract;
mod sources;
mod update;

use core::fmt;
use core::num::NonZeroU32;
use std::io;
use std::path::PathBuf;

use corpus::{InvalidValue, Lang};

pub use client::{Client, USER_AGENT};
pub use extract::extract;
pub use sources::{Source, parse_sources, slug};
pub use update::{LICENSE, Remote, Written, header, render, update};

pub type Result<T> = core::result::Result<T, Error>;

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
}

#[derive(Debug)]
pub enum SourceProblem {
    Shape,
    Topic(InvalidValue),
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
            },
            Self::Io { path, .. } => write!(f, "{} could not be accessed", path.display()),
        }
    }
}

impl core::error::Error for Error {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Network { source, .. } => Some(source.as_ref()),
            Self::Io { source, .. } => Some(source),
            Self::Status { .. }
            | Self::Response { .. }
            | Self::MissingArticle { .. }
            | Self::Source { .. } => None,
        }
    }
}
