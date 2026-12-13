use core::future::poll_fn;
use core::task::Poll;
use std::env;
use std::fs;
use std::process::ExitCode;

use server::{AppState, Config, CorpusIndex, Error, Judge, ProblemSet, Store, USAGE, router};
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let mut report = format!("typologym: {error}");
            let mut source = core::error::Error::source(&error);
            while let Some(cause) = source {
                report.push_str(": ");
                report.push_str(&cause.to_string());
                source = cause.source();
            }
            eprintln!("{report}");
            match error {
                Error::UnknownArgument(_) | Error::MissingValue(_) => {
                    eprintln!("{USAGE}");
                    ExitCode::from(2)
                }
                Error::DataDir { .. }
                | Error::Database { .. }
                | Error::JournalMode { .. }
                | Error::SchemaTooNew { .. }
                | Error::ReadCorpus { .. }
                | Error::ParseCorpus { .. }
                | Error::Manifest { .. }
                | Error::DomainMismatch { .. }
                | Error::UnknownTopic { .. }
                | Error::LangMismatch { .. }
                | Error::DuplicateArticle { .. }
                | Error::ReadProblems { .. }
                | Error::ParseProblem { .. }
                | Error::ProblemMismatch { .. }
                | Error::ProblemWithoutTests { .. }
                | Error::Runtime(_)
                | Error::Signal(_)
                | Error::Bind { .. }
                | Error::Serve(_) => ExitCode::FAILURE,
            }
        }
    }
}

fn run() -> Result<(), Error> {
    let config = Config::from_args(env::args_os().skip(1))?;
    fs::create_dir_all(&config.data_dir).map_err(|source| Error::DataDir {
        path: config.data_dir.clone(),
        source,
    })?;
    let store = Store::open(&config.database())?;
    let corpus = CorpusIndex::load(&config.corpus_dir)?;
    for skipped in corpus.skipped() {
        eprintln!(
            "warn skipped a corpus directory without domain.toml path={}",
            skipped.display()
        );
    }
    for domain in corpus.empty() {
        eprintln!("warn skipped a corpus domain without articles id={domain}");
    }
    for domain in corpus.domains() {
        eprintln!(
            "domain loaded id={} topics={} articles={}",
            domain.id,
            domain.topics.len(),
            corpus.articles_of(domain.id)
        );
    }
    let problems = ProblemSet::load(&config.problems_dir)?;
    for skipped in problems.skipped() {
        eprintln!(
            "warn skipped a problems directory without domain.toml path={}",
            skipped.display()
        );
    }
    for (domain, count) in problems.domains() {
        eprintln!("code domain loaded id={} problems={count}", domain.id);
    }
    let articles = corpus.len();
    let judge = Judge::new(config.judge_socket.clone());
    eprintln!("judge socket path={}", judge.socket().display());
    let state = AppState::new(store, corpus, problems, judge, config.site_dir.clone());
    let runtime = server::runtime()?;
    runtime.block_on(async {
        let mut interrupt = signal(SignalKind::interrupt()).map_err(Error::Signal)?;
        let mut terminate = signal(SignalKind::terminate()).map_err(Error::Signal)?;
        let addr = config.bind.addr();
        let listener = TcpListener::bind(addr)
            .await
            .map_err(|source| Error::Bind { addr, source })?;
        eprintln!(
            "typologym listening addr={addr} articles={articles} data={}",
            config.data_dir.display()
        );
        let shutdown = poll_fn(move |context| {
            if interrupt.poll_recv(context).is_ready() || terminate.poll_recv(context).is_ready() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        });
        axum::serve(listener, router(state))
            .with_graceful_shutdown(shutdown)
            .await
            .map_err(Error::Serve)
    })
}
