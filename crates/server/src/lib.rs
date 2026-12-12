//! The Typologym server: the JSON API, the database, and the static site.

extern crate alloc;

use alloc::sync::Arc;
use core::fmt;
use core::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use api::{DomainId, Lang, Qid, TopicId};

mod attempt;
mod corpus_index;
mod library;
mod routes;
mod stats;
mod store;

pub use corpus_index::CorpusIndex;
pub use routes::router;
pub use store::Store;

pub const PORT: u16 = 8976;

pub const USAGE: &str =
    "usage: typologym [--lan] [--data-dir DIR] [--site-dir DIR] [--corpus-dir DIR]";

#[derive(Debug)]
pub enum Error {
    UnknownArgument(OsString),
    MissingValue(&'static str),
    DataDir {
        path: PathBuf,
        source: io::Error,
    },
    Database {
        path: PathBuf,
        source: rusqlite::Error,
    },
    JournalMode {
        path: PathBuf,
        mode: String,
    },
    SchemaTooNew {
        path: PathBuf,
        found: u32,
        known: u32,
    },
    ReadCorpus {
        path: PathBuf,
        source: io::Error,
    },
    ParseCorpus {
        path: PathBuf,
        source: corpus::ParseError,
    },
    Manifest {
        path: PathBuf,
        source: Box<toml::de::Error>,
    },
    DomainMismatch {
        path: PathBuf,
        id: DomainId,
    },
    UnknownTopic {
        path: PathBuf,
        topic: TopicId,
        domain: DomainId,
    },
    LangMismatch {
        path: PathBuf,
        header: Lang,
    },
    DuplicateArticle {
        path: PathBuf,
        qid: Qid,
        lang: Lang,
    },
    Runtime(io::Error),
    Signal(io::Error),
    Bind {
        addr: SocketAddr,
        source: io::Error,
    },
    Serve(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownArgument(arg) => write!(f, "unknown argument `{}`", arg.display()),
            Self::MissingValue(flag) => write!(f, "`{flag}` needs a directory after it"),
            Self::DataDir { path, .. } => {
                write!(f, "creating the data directory {} failed", path.display())
            }
            Self::Database { path, .. } => {
                write!(f, "opening the database {} failed", path.display())
            }
            Self::JournalMode { path, mode } => write!(
                f,
                "the database {} runs in journal mode `{mode}` instead of `wal`",
                path.display()
            ),
            Self::SchemaTooNew { path, found, known } => write!(
                f,
                "the database {} has schema version {found} and this build knows only up to {known}",
                path.display()
            ),
            Self::ReadCorpus { path, .. } => write!(f, "reading {} failed", path.display()),
            Self::ParseCorpus { path, .. } => write!(f, "parsing {} failed", path.display()),
            Self::Manifest { path, .. } => {
                write!(f, "{} is not a valid domain manifest", path.display())
            }
            Self::DomainMismatch { path, id } => write!(
                f,
                "{} declares the domain id `{id}`, which differs from the name of its directory",
                path.display()
            ),
            Self::UnknownTopic {
                path,
                topic,
                domain,
            } => write!(
                f,
                "{} names the topic `{topic}`, which the domain `{domain}` does not declare in its domain.toml",
                path.display()
            ),
            Self::LangMismatch { path, header } => write!(
                f,
                "{} declares the language `{header}` and lies in another language directory",
                path.display()
            ),
            Self::DuplicateArticle { path, qid, lang } => write!(
                f,
                "{} repeats the article {qid} in `{lang}`",
                path.display()
            ),
            Self::Runtime(_) => f.write_str("starting the async runtime failed"),
            Self::Signal(_) => f.write_str("listening for the shutdown signals failed"),
            Self::Bind { addr, .. } => write!(f, "listening on {addr} failed"),
            Self::Serve(_) => f.write_str("serving HTTP failed"),
        }
    }
}

impl core::error::Error for Error {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::DataDir { source, .. }
            | Self::ReadCorpus { source, .. }
            | Self::Bind { source, .. }
            | Self::Runtime(source)
            | Self::Signal(source)
            | Self::Serve(source) => Some(source),
            Self::Database { source, .. } => Some(source),
            Self::ParseCorpus { source, .. } => Some(source),
            Self::Manifest { source, .. } => Some(source.as_ref()),
            Self::UnknownArgument(_)
            | Self::MissingValue(_)
            | Self::JournalMode { .. }
            | Self::SchemaTooNew { .. }
            | Self::DomainMismatch { .. }
            | Self::UnknownTopic { .. }
            | Self::LangMismatch { .. }
            | Self::DuplicateArticle { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bind {
    Local,
    Lan,
}

impl Bind {
    #[must_use]
    pub const fn addr(self) -> SocketAddr {
        let ip = match self {
            Self::Local => Ipv4Addr::LOCALHOST,
            Self::Lan => Ipv4Addr::UNSPECIFIED,
        };
        SocketAddr::new(IpAddr::V4(ip), PORT)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub bind: Bind,
    pub data_dir: PathBuf,
    pub site_dir: PathBuf,
    pub corpus_dir: PathBuf,
}

impl Config {
    pub fn from_args(args: impl IntoIterator<Item = OsString>) -> Result<Self, Error> {
        let mut config = Self {
            bind: Bind::Local,
            data_dir: PathBuf::from("/var/lib/typologym"),
            site_dir: PathBuf::from("/usr/local/share/typologym/site"),
            corpus_dir: PathBuf::from("/usr/local/share/typologym/corpus"),
        };
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let (flag, slot) = match arg.to_str() {
                Some("--lan") => {
                    config.bind = Bind::Lan;
                    continue;
                }
                Some("--data-dir") => ("--data-dir", &mut config.data_dir),
                Some("--site-dir") => ("--site-dir", &mut config.site_dir),
                Some("--corpus-dir") => ("--corpus-dir", &mut config.corpus_dir),
                _ => return Err(Error::UnknownArgument(arg)),
            };
            *slot = args.next().ok_or(Error::MissingValue(flag))?.into();
        }
        Ok(config)
    }

    #[must_use]
    pub fn database(&self) -> PathBuf {
        self.data_dir.join("typologym.db")
    }
}

#[derive(Debug, Clone)]
pub struct AppState {
    store: Store,
    corpus: Arc<CorpusIndex>,
    site_dir: Arc<Path>,
}

impl AppState {
    #[must_use]
    pub fn new(store: Store, corpus: CorpusIndex, site_dir: PathBuf) -> Self {
        Self {
            store,
            corpus: Arc::new(corpus),
            site_dir: site_dir.into(),
        }
    }
}

pub fn runtime() -> Result<tokio::runtime::Runtime, Error> {
    tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(Error::Runtime)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_has_timers() {
        let runtime = runtime().unwrap();
        runtime.block_on(async { tokio::time::sleep(core::time::Duration::ZERO).await });
    }

    fn parse(args: &[&str]) -> Result<Config, Error> {
        Config::from_args(args.iter().map(OsString::from))
    }

    #[test]
    fn args() {
        let defaults = parse(&[]).unwrap();
        assert_eq!(defaults.bind, Bind::Local);
        assert_eq!(defaults.data_dir, Path::new("/var/lib/typologym"));
        assert_eq!(
            defaults.database(),
            Path::new("/var/lib/typologym/typologym.db")
        );
        assert_eq!(defaults.bind.addr().to_string(), "127.0.0.1:8976");
        let all = parse(&[
            "--corpus-dir",
            "c",
            "--lan",
            "--data-dir",
            "d",
            "--site-dir",
            "s",
        ])
        .unwrap();
        assert_eq!(
            all,
            Config {
                bind: Bind::Lan,
                data_dir: "d".into(),
                site_dir: "s".into(),
                corpus_dir: "c".into(),
            }
        );
        assert_eq!(all.bind.addr().to_string(), "0.0.0.0:8976");
        assert!(matches!(parse(&["--port"]), Err(Error::UnknownArgument(_))));
        assert!(matches!(
            parse(&["--data-dir"]),
            Err(Error::MissingValue("--data-dir"))
        ));
    }
}
