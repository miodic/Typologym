use core::error::Error as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use fetch::{BATCH, Client, Error, Written, lookup, parse_domain, parse_sources, update};

const USAGE: &str = "usage: corpus-fetch [--force] [--domain-dir DIR]

Reads DIR/domain.toml and DIR/sources.txt, and writes DIR/<lang>/<slug>.txt for each source.
A file whose header names the current revision is skipped.

  --force           fetch and rewrite every file
  --domain-dir DIR  the domain directory, `corpus/wikipedia` by default";

struct Args {
    domain_dir: PathBuf,
    force: bool,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut parsed = Args {
        domain_dir: PathBuf::from("corpus/wikipedia"),
        force: false,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--force" => parsed.force = true,
            "--domain-dir" => {
                let dir = args
                    .next()
                    .ok_or_else(|| "`--domain-dir` needs a directory".to_string())?;
                parsed.domain_dir = PathBuf::from(dir);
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

fn read(path: &Path) -> Result<(PathBuf, String), Error> {
    match fs::read_to_string(path) {
        Ok(text) => Ok((path.to_path_buf(), text)),
        Err(source) => Err(Error::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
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
    let sources = read(&args.domain_dir.join("domain.toml")).and_then(|(path, text)| {
        let domain = parse_domain(&text).map_err(|source| Error::Manifest {
            path,
            source: Box::new(source),
        })?;
        let (_, text) = read(&args.domain_dir.join("sources.txt"))?;
        parse_sources(&text, &domain)
    });
    let sources = match sources {
        Ok(sources) => sources,
        Err(err) => {
            report(&err);
            return ExitCode::from(2);
        }
    };

    let mut client = Client::new();
    let (mut written, mut unchanged, mut failed) = (0_usize, 0_usize, 0_usize);
    for batch in sources.chunks(BATCH) {
        let found = match lookup(&mut client, batch) {
            Ok(found) => found,
            Err(err) => {
                report(&err);
                failed += batch.len();
                continue;
            }
        };
        for (source, found) in batch.iter().zip(found) {
            let result = found.and_then(|found| {
                update(&mut client, &args.domain_dir, source, &found, args.force)
            });
            match result {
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
