use core::error::Error as _;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use fetch::{Client, Error, Written, parse_sources, update};

const USAGE: &str = "usage: corpus-fetch [--force] [--corpus-dir DIR]

Reads DIR/sources.txt and writes DIR/<lang>/<slug>.txt for each source.
A file whose header names the current revision is skipped.

  --force           fetch and rewrite every file
  --corpus-dir DIR  the corpus directory, `corpus` by default";

struct Args {
    corpus_dir: PathBuf,
    force: bool,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut parsed = Args {
        corpus_dir: PathBuf::from("corpus"),
        force: false,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--force" => parsed.force = true,
            "--corpus-dir" => {
                let dir = args
                    .next()
                    .ok_or_else(|| "`--corpus-dir` needs a directory".to_string())?;
                parsed.corpus_dir = PathBuf::from(dir);
            }
            "-h" | "--help" => return Ok(None),
            other => return Err(format!("`{other}` is not an argument of corpus-fetch")),
        }
    }
    Ok(Some(parsed))
}

fn report(err: &Error) {
    let mut line = err.to_string();
    let mut cause = err.source();
    while let Some(inner) = cause {
        line.push_str(": ");
        line.push_str(&inner.to_string());
        cause = inner.source();
    }
    eprintln!("error: {line}");
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(Some(args)) => args,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let list = args.corpus_dir.join("sources.txt");
    let sources = match fs::read_to_string(&list) {
        Ok(text) => parse_sources(&text),
        Err(source) => Err(Error::Io { path: list, source }),
    };
    let sources = match sources {
        Ok(sources) => sources,
        Err(err) => {
            report(&err);
            return ExitCode::from(2);
        }
    };

    let mut client = Client::new();
    let (mut written, mut unchanged, mut failed) = (0_usize, 0_usize, 0_usize);
    for source in &sources {
        match update(&mut client, &args.corpus_dir, source, args.force) {
            Ok(articles) => {
                for (_, state) in articles {
                    match state {
                        Written::Written => written += 1,
                        Written::Unchanged => unchanged += 1,
                    }
                }
            }
            Err(err) => {
                report(&err);
                failed += 1;
            }
        }
    }
    eprintln!(
        "done sources={} written={written} unchanged={unchanged} failed={failed}",
        sources.len()
    );
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
