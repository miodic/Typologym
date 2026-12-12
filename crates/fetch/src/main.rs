use core::error::Error as _;
use core::num::NonZeroU64;
use core::time::Duration;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::UNIX_EPOCH;

use corpus::{Domain, Lang, Qid};
use fetch::{
    Client, Error, IpFamily, Options, Source, geography, parse_domain, parse_sources, run, verify,
    vital,
};

const USAGE: &str = "usage:
  corpus-fetch [--domain-dir DIR] [--sources FILE] [--force] [--persistent] [--skip-done]
               [--spacing SECONDS] [--deadline UNIX_SECONDS] [--ipv4]
  corpus-fetch --verify [--delete] [--domain-dir DIR] [--sources FILE]
  corpus-fetch geography-index [--domain-dir DIR] [--spacing SECONDS] [--ipv4]
  corpus-fetch vital-index [--domain-dir DIR] [--exclude-titles FILE]... [--out FILE] [--spacing SECONDS] [--ipv4]

Reads DIR/domain.toml and the source list, and writes DIR/<lang>/<slug>.txt for each source.
A file whose header names the current revision is skipped.

  --domain-dir DIR      the domain directory, `corpus/wikipedia` by default, `corpus/geography` for geography-index
  --sources FILE        the source list, DIR/sources.txt by default
  --force               fetch and rewrite every file
  --persistent          retry an article that fails for a transient reason, up to 50 attempts
  --skip-done           take an article whose file checks out on disk as done, without looking up its revision
  --spacing SECONDS     the pause between two requests, at least 1, and 1 by default
  --deadline SECONDS    stop before a request that would start after this Unix time
  --ipv4                connect over IPv4 only, for a network where IPv6 is unreachable
  --verify              check every file of the source list against its header and DIR/.manifest, without the network
  --delete              with --verify, delete the corrupt files so the next run fetches them again
  --exclude-titles FILE for vital-index, a further list of `topic: Title` lines to leave out
  --out FILE            for vital-index, DIR/sources-remote.txt by default

Exit status: 0 when every article is done or the files are clean, 1 when an article was given up or a file is missing or corrupt, 2 for a usage or setup error, 3 when the deadline stopped the run.";

enum Command {
    Fetch,
    Verify {
        delete: bool,
    },
    GeographyIndex,
    VitalIndex {
        exclude: Vec<PathBuf>,
        out: Option<PathBuf>,
    },
}

struct Args {
    command: Command,
    domain_dir: Option<PathBuf>,
    sources: Option<PathBuf>,
    spacing: NonZeroU64,
    ip_family: IpFamily,
    options: Options,
}

impl Args {
    const fn spacing(&self) -> Duration {
        Duration::from_secs(self.spacing.get())
    }
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut parsed = Args {
        command: Command::Fetch,
        domain_dir: None,
        sources: None,
        spacing: NonZeroU64::MIN,
        ip_family: IpFamily::Any,
        options: Options::default(),
    };
    let mut delete = false;
    let mut exclude = Vec::new();
    let mut out = None;
    let value = |args: &mut dyn Iterator<Item = String>, flag: &str| {
        args.next().ok_or_else(|| format!("`{flag}` needs a value"))
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "geography-index" => parsed.command = Command::GeographyIndex,
            "vital-index" => {
                parsed.command = Command::VitalIndex {
                    exclude: Vec::new(),
                    out: None,
                };
            }
            "--verify" => parsed.command = Command::Verify { delete: false },
            "--delete" => delete = true,
            "--force" => parsed.options.force = true,
            "--persistent" => parsed.options.persistent = true,
            "--skip-done" => parsed.options.skip_done = true,
            "--ipv4" => parsed.ip_family = IpFamily::Ipv4Only,
            "--domain-dir" => parsed.domain_dir = Some(PathBuf::from(value(&mut args, &arg)?)),
            "--sources" => parsed.sources = Some(PathBuf::from(value(&mut args, &arg)?)),
            "--exclude-titles" => exclude.push(PathBuf::from(value(&mut args, &arg)?)),
            "--out" => out = Some(PathBuf::from(value(&mut args, &arg)?)),
            "--spacing" => {
                let text = value(&mut args, &arg)?;
                parsed.spacing = text.parse::<NonZeroU64>().map_err(|_| {
                    format!("`--spacing {text}` is not a whole number of seconds from 1 up")
                })?;
            }
            "--deadline" => {
                let text = value(&mut args, &arg)?;
                let secs = text
                    .parse::<u64>()
                    .map_err(|_| format!("`--deadline {text}` is not a Unix time in seconds"))?;
                parsed.options.deadline = Some(UNIX_EPOCH + Duration::from_secs(secs));
            }
            "-h" | "--help" => return Ok(None),
            other => return Err(format!("`{other}` is not an argument of corpus-fetch")),
        }
    }
    match &mut parsed.command {
        Command::Verify { delete: slot } => *slot = delete,
        Command::VitalIndex {
            exclude: slot,
            out: out_slot,
        } => {
            *slot = exclude;
            *out_slot = out;
        }
        Command::Fetch | Command::GeographyIndex => {
            if delete {
                return Err("`--delete` belongs to `--verify`".to_string());
            }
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

fn read(path: &Path) -> Result<String, Error> {
    fs::read_to_string(path).map_err(|source| Error::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn load_domain(domain_dir: &Path) -> Result<Domain, Error> {
    let path = domain_dir.join("domain.toml");
    let text = read(&path)?;
    parse_domain(&text).map_err(|source| Error::Manifest {
        path,
        source: Box::new(source),
    })
}

fn load_sources(domain_dir: &Path, sources: Option<&Path>) -> Result<Vec<Source>, Error> {
    let domain = load_domain(domain_dir)?;
    let path = sources.map_or_else(|| domain_dir.join("sources.txt"), Path::to_path_buf);
    parse_sources(&read(&path)?, &domain)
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
    let result = match args.command {
        Command::Fetch => fetch(&args),
        Command::Verify { delete } => verify_command(&args, delete),
        Command::GeographyIndex => geography_index(&args),
        Command::VitalIndex {
            ref exclude,
            ref out,
        } => vital_index(&args, exclude, out.as_deref()),
    };
    result.unwrap_or_else(|err| {
        report(&err);
        ExitCode::from(2)
    })
}

fn domain_dir(args: &Args, default: &str) -> PathBuf {
    args.domain_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from(default))
}

fn fetch(args: &Args) -> Result<ExitCode, Error> {
    let dir = domain_dir(args, "corpus/wikipedia");
    let sources = load_sources(&dir, args.sources.as_deref())?;
    let mut client = Client::new(args.spacing(), args.ip_family);
    let summary = run(&mut client, &dir, &sources, args.options)?;
    for (name, error) in &summary.given_up {
        eprintln!("given-up article={name} error=\"{error}\"");
    }
    eprintln!(
        "done sources={} total={} done={} written={} unchanged={} given_up={} left={} deadline_reached={}",
        sources.len(),
        summary.total,
        summary.done,
        summary.written,
        summary.unchanged,
        summary.given_up.len(),
        summary.left,
        summary.deadline_reached
    );
    Ok(if summary.deadline_reached {
        ExitCode::from(3)
    } else if summary.given_up.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn verify_command(args: &Args, delete: bool) -> Result<ExitCode, Error> {
    let dir = domain_dir(args, "corpus/wikipedia");
    let sources = load_sources(&dir, args.sources.as_deref())?;
    let verified = verify(&dir, &sources, delete)?;
    eprintln!(
        "verified files={} good={} missing={} corrupt={} deleted={} unlisted={} manifest={}",
        sources.len() * Lang::ALL.len(),
        verified.good,
        verified.missing.len(),
        verified.corrupt.len(),
        verified.deleted,
        verified.unlisted,
        verified.manifest
    );
    Ok(if verified.is_clean() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn geography_index(args: &Args) -> Result<ExitCode, Error> {
    let dir = domain_dir(args, "corpus/geography");
    let mut client = Client::new(args.spacing(), args.ip_family);
    let (entries, dropped) = geography::index(&mut client, &dir)?;
    for (topic, count) in geography::counts(&entries) {
        println!("topic={topic} count={count}");
    }
    for line in &dropped.no_continent {
        eprintln!("warn dropped reason=no-continent item=\"{line}\"");
    }
    for line in &dropped.no_continent_members {
        eprintln!("warn dropped reason=country-without-continent item=\"{line}\"");
    }
    for line in &dropped.same_file {
        eprintln!("warn dropped reason=same-file item=\"{line}\"");
    }
    let mut renamed = 0;
    for entry in &entries {
        if let Some(file) = &entry.file {
            eprintln!(
                "warn renamed reason=same-file item=\"{} | {}\" file={file}",
                entry.title, entry.qid
            );
            renamed += 1;
        }
    }
    println!(
        "total={} renamed={renamed} dropped_no_continent={} dropped_no_continent_members={} dropped_duplicate={} dropped_same_file={} dir={}",
        entries.len(),
        dropped.no_continent.len(),
        dropped.no_continent_members.len(),
        dropped.duplicate,
        dropped.same_file.len(),
        dir.display()
    );
    Ok(ExitCode::SUCCESS)
}

fn vital_index(args: &Args, exclude: &[PathBuf], out: Option<&Path>) -> Result<ExitCode, Error> {
    let dir = domain_dir(args, "corpus/wikipedia");
    let domain = load_domain(&dir)?;
    let mut known: Vec<String> = load_sources(&dir, None)?
        .into_iter()
        .map(|source| source.title)
        .collect();
    for path in exclude {
        known.extend(vital::loose_titles(&read(path)?));
    }
    known.sort();
    known.dedup();
    let items = header_items(&dir)?;
    let out = out.map_or_else(|| dir.join("sources-remote.txt"), Path::to_path_buf);
    let mut client = Client::new(args.spacing(), args.ip_family);
    let (entries, dropped) = vital::index(&mut client, &domain, &known, &items, &out)?;
    for topic in &domain.topics {
        let count = entries
            .iter()
            .filter(|entry| entry.topic == topic.id)
            .count();
        println!("topic={} count={count}", topic.id);
    }
    for title in &dropped.unresolved {
        eprintln!("warn dropped reason=no-item title=\"{title}\"");
    }
    for line in &dropped.same_file {
        eprintln!("warn dropped reason=same-file item=\"{line}\"");
    }
    println!(
        "total={} known={} known_items={} dropped_no_item={} dropped_no_german={} dropped_known={} dropped_duplicate={} dropped_same_file={} out={}",
        entries.len(),
        known.len(),
        items.len(),
        dropped.unresolved.len(),
        dropped.no_german,
        dropped.known,
        dropped.duplicate,
        dropped.same_file.len(),
        out.display()
    );
    Ok(ExitCode::SUCCESS)
}

fn header_items(domain_dir: &Path) -> Result<HashSet<Qid>, Error> {
    let mut items = HashSet::new();
    for lang in Lang::ALL {
        let dir = domain_dir.join(lang.as_str());
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(source) => return Err(Error::Io { path: dir, source }),
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "txt")
                && let Ok(header) = corpus::parse_header(&read(&path)?)
            {
                items.insert(header.qid);
            }
        }
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Option<Args>, String> {
        parse_args(args.iter().map(ToString::to_string))
    }

    #[test]
    fn long_run_flags() {
        let args = parse(&[
            "--persistent",
            "--skip-done",
            "--spacing",
            "60",
            "--deadline",
            "1800000000",
            "--domain-dir",
            "corpus/geography",
            "--sources",
            "stage.txt",
        ])
        .unwrap()
        .unwrap();
        assert!(matches!(args.command, Command::Fetch));
        assert!(args.options.persistent && args.options.skip_done && !args.options.force);
        assert_eq!(args.spacing(), Duration::from_secs(60));
        assert_eq!(
            args.options.deadline,
            Some(UNIX_EPOCH + Duration::from_secs(1_800_000_000))
        );
        assert_eq!(args.sources.as_deref(), Some(Path::new("stage.txt")));

        let verify = parse(&["--verify", "--delete"]).unwrap().unwrap();
        assert!(matches!(verify.command, Command::Verify { delete: true }));
        let vital = parse(&[
            "vital-index",
            "--exclude-titles",
            "a.txt",
            "--exclude-titles",
            "b.txt",
        ])
        .unwrap()
        .unwrap();
        assert!(
            matches!(vital.command, Command::VitalIndex { ref exclude, out: None } if exclude.len() == 2)
        );
        for bad in [
            &["--spacing", "1.5"][..],
            &["--spacing", "0"],
            &["--spacing"],
            &["--deadline", "soon"],
            &["--delete"],
            &["--bogus"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        assert!(parse(&["--help"]).unwrap().is_none());
    }

    #[test]
    fn ipv4_restricts_the_ip_family() {
        let any = parse(&["--persistent"]).unwrap().unwrap();
        assert_eq!(any.ip_family, IpFamily::Any);
        for args in [
            &["--ipv4"][..],
            &["geography-index", "--ipv4"],
            &["--verify", "--ipv4"],
        ] {
            let parsed = parse(args).unwrap().unwrap();
            assert_eq!(parsed.ip_family, IpFamily::Ipv4Only, "{args:?}");
        }
    }

    #[test]
    fn usage_names_the_retry_limit_of_a_persistent_run() {
        assert!(USAGE.contains(&format!("up to {} attempts", fetch::PERSISTENT_ATTEMPTS)));
    }
}
