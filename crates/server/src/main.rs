use core::future::poll_fn;
use core::task::Poll;
use std::env;
use std::fs;
use std::process::ExitCode;

use server::{AppState, Config, CorpusIndex, Error, Store, USAGE, router};
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let mut report = format!("typologym: {err}");
            let mut source = core::error::Error::source(&err);
            while let Some(cause) = source {
                report.push_str(": ");
                report.push_str(&cause.to_string());
                source = cause.source();
            }
            eprintln!("{report}");
            match err {
                Error::UnknownArgument(_) | Error::MissingValue(_) => {
                    eprintln!("{USAGE}");
                    ExitCode::from(2)
                }
                _ => ExitCode::FAILURE,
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
    let articles = corpus.len();
    let state = AppState::new(store, corpus, config.site_dir.clone());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()
        .map_err(Error::Runtime)?;
    runtime.block_on(async {
        let mut interrupt = signal(SignalKind::interrupt()).map_err(Error::Signal)?;
        let mut terminate = signal(SignalKind::terminate()).map_err(Error::Signal)?;
        let addr = config.bind.addr();
        let listener = TcpListener::bind(addr)
            .await
            .map_err(|source| Error::Bind { addr, source })?;
        eprintln!(
            "typologym listening on http://{addr} with {articles} articles, data in {}",
            config.data_dir.display()
        );
        let shutdown = poll_fn(move |cx| {
            if interrupt.poll_recv(cx).is_ready() || terminate.poll_recv(cx).is_ready() {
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
