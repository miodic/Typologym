use core::time::Duration;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::SystemTime;

use corpus::Lang;

use crate::queue::{Moved, Next};
use crate::store::{self, Expect, FileState, Manifest};
use crate::{
    BATCH, Client, Error, Found, Queue, Result, Source, fetch_html, header, lookup, render,
};

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    pub force: bool,
    pub persistent: bool,
    pub skip_done: bool,
    pub deadline: Option<SystemTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Job {
    source: usize,
    lang: Lang,
}

#[derive(Debug, Default)]
pub struct Summary {
    pub total: usize,
    pub done: usize,
    pub written: usize,
    pub unchanged: usize,
    pub given_up: Vec<(String, String)>,
    pub left: usize,
    pub deadline_reached: bool,
}

enum Synced {
    Written,
    Unchanged,
}

pub fn run(
    client: &mut Client,
    domain_dir: &Path,
    sources: &[Source],
    options: Options,
) -> Result<Summary> {
    let removed = store::clean_temp(domain_dir)?;
    let mut manifest = Manifest::load(domain_dir)?;
    let mut summary = Summary {
        total: sources.len() * Lang::ALL.len(),
        ..Summary::default()
    };
    let mut jobs = Vec::with_capacity(summary.total);
    for (idx, source) in sources.iter().enumerate() {
        for lang in Lang::ALL {
            let job = Job { source: idx, lang };
            if options.skip_done
                && !options.force
                && is_done(domain_dir, source, lang, &mut manifest)?
            {
                summary.done += 1;
            } else {
                jobs.push(job);
            }
        }
    }
    eprintln!(
        "run start domain_dir={} sources={} total={} done={} pending={} temp_removed={removed} spacing_s={} persistent={} skip_done={}",
        domain_dir.display(),
        sources.len(),
        summary.total,
        summary.done,
        jobs.len(),
        client.spacing().as_secs(),
        options.persistent,
        options.skip_done
    );

    client.set_deadline(options.deadline);
    let mut queue = Queue::new(jobs, options.persistent);
    let mut found: HashMap<usize, Result<Found>> = HashMap::new();
    let mut last_error: HashMap<Job, String> = HashMap::new();
    while let Some(next) = queue.take() {
        let job = next.job;
        let source = &sources[job.source];
        let result = match found.remove(&job.source) {
            Some(entry) => Ok(entry),
            None => lookup_batch(client, sources, job.source, &queue, &mut found),
        }
        .and_then(|entry| {
            let entry = entry?;
            let synced = sync(
                client,
                domain_dir,
                source,
                job.lang,
                &entry,
                &mut manifest,
                options.force,
            );
            // Why: a failed job drops its lookup so its retry sees the current revision.
            if synced.is_ok() {
                found.insert(job.source, Ok(entry));
            }
            synced
        });
        match result {
            Err(Error::Deadline) => {
                summary.deadline_reached = true;
                summary.left = queue.remaining() + 1;
                eprintln!("run stop reason=deadline left={}", summary.left);
                break;
            }
            Ok(synced) => {
                summary.done += 1;
                match synced {
                    Synced::Written => summary.written += 1,
                    Synced::Unchanged => summary.unchanged += 1,
                }
                last_error.remove(&job);
            }
            Err(err) => {
                let name = job_name(source, job.lang);
                let message = chain(&err);
                last_error.insert(job, message.clone());
                fail(&mut queue, next, &err, &name, &message);
            }
        }
        progress(&summary, &queue, client);
    }
    summary.given_up = queue
        .given_up()
        .iter()
        .map(|failed| {
            let source = &sources[failed.job.source];
            (
                job_name(source, failed.job.lang),
                last_error.remove(&failed.job).unwrap_or_default(),
            )
        })
        .collect();
    Ok(summary)
}

fn lookup_batch(
    client: &mut Client,
    sources: &[Source],
    current: usize,
    queue: &Queue<Job>,
    found: &mut HashMap<usize, Result<Found>>,
) -> Result<Result<Found>> {
    let mut batch = vec![current];
    let mut seen: HashSet<usize> = HashSet::from([current]);
    for job in queue.upcoming() {
        if batch.len() == BATCH {
            break;
        }
        if !found.contains_key(&job.source) && seen.insert(job.source) {
            batch.push(job.source);
        }
    }
    let sources_asked: Vec<&Source> = batch.iter().map(|&idx| &sources[idx]).collect();
    let results = lookup(client, &sources_asked)?;
    let (asked, answered) = (batch.len(), results.len());
    eprintln!("lookup sources={asked}");
    let mut current_result = None;
    for (idx, result) in batch.into_iter().zip(results) {
        if idx == current {
            current_result = Some(result);
        } else {
            found.insert(idx, result);
        }
    }
    current_result.ok_or(Error::ShortLookup { asked, answered })
}

fn sync(
    client: &mut Client,
    domain_dir: &Path,
    source: &Source,
    lang: Lang,
    found: &Found,
    manifest: &mut Manifest,
    force: bool,
) -> Result<Synced> {
    let rel = store::rel_path(lang, source.slug());
    let remote = found.remote(lang);
    if !force {
        let expect = Expect {
            lang,
            topic: source.topic,
            qid: Some(found.qid),
        };
        match store::check_file(domain_dir, &rel, expect, manifest)? {
            FileState::Good { header, .. } if header.revision == remote.revision => {
                eprintln!(
                    "article path={rel} revision={} status=unchanged",
                    remote.revision
                );
                return Ok(Synced::Unchanged);
            }
            FileState::Unrecorded { header, hash } if header.revision == remote.revision => {
                manifest.set(&rel, hash)?;
                eprintln!(
                    "article path={rel} revision={} status=recorded",
                    remote.revision
                );
                return Ok(Synced::Unchanged);
            }
            FileState::Corrupt(problem) => {
                eprintln!("warn article path={rel} status=refetch problem=\"{problem}\"");
            }
            FileState::Good { .. } | FileState::Unrecorded { .. } | FileState::Missing => {}
        }
    }
    let html = fetch_html(client, remote)?;
    let expected = header(source, found.qid, remote);
    let text = render(expected.clone(), &html);
    store::write_article(domain_dir, &rel, &text, &expected, manifest)?;
    eprintln!(
        "article path={rel} revision={} bytes={} status=written",
        remote.revision,
        text.len()
    );
    Ok(Synced::Written)
}

fn is_done(
    domain_dir: &Path,
    source: &Source,
    lang: Lang,
    manifest: &mut Manifest,
) -> Result<bool> {
    let rel = store::rel_path(lang, source.slug());
    let expect = Expect {
        lang,
        topic: source.topic,
        qid: source.qid,
    };
    Ok(
        match store::check_file(domain_dir, &rel, expect, manifest)? {
            FileState::Good { .. } => true,
            FileState::Unrecorded { hash, .. } => {
                manifest.set(&rel, hash)?;
                true
            }
            FileState::Missing => false,
            FileState::Corrupt(problem) => {
                eprintln!("warn article path={rel} status=refetch problem=\"{problem}\"");
                false
            }
        },
    )
}

fn fail(queue: &mut Queue<Job>, next: Next<Job>, err: &Error, name: &str, message: &str) {
    let failure = err.failure();
    let failure_name = match failure {
        crate::Failure::Transient => "transient",
        crate::Failure::Permanent => "permanent",
    };
    let moved = queue.fail(next, failure);
    let (to, attempts) = match moved {
        Moved::Requeued { attempts } => ("failure-queue", attempts),
        Moved::GivenUp { attempts } => ("given-up", attempts),
    };
    eprintln!(
        "queue move={to} article={name} attempts={attempts} failure={failure_name} failed_queue={} error=\"{message}\"",
        queue.failed_len()
    );
    if matches!(moved, Moved::GivenUp { .. }) && failure == crate::Failure::Transient {
        eprintln!(
            "warn queue give-up reason=attempt-limit article={name} attempts={attempts} error=\"{message}\""
        );
    }
}

fn progress(summary: &Summary, queue: &Queue<Job>, client: &Client) {
    let remaining = queue.remaining();
    let requests = remaining + remaining.div_ceil(BATCH);
    let eta = client
        .spacing()
        .saturating_mul(u32::try_from(requests).unwrap_or(u32::MAX));
    eprintln!(
        "progress done={} total={} written={} unchanged={} failed_queue={} given_up={} spacing_s={} eta_s={} eta={}",
        summary.done,
        summary.total,
        summary.written,
        summary.unchanged,
        queue.failed_len(),
        queue.given_up().len(),
        client.spacing().as_secs(),
        eta.as_secs(),
        format_eta(eta)
    );
}

fn format_eta(eta: Duration) -> String {
    let minutes = eta.as_secs().div_ceil(60);
    format!(
        "{}d{:02}h{:02}m",
        minutes / 1440,
        minutes / 60 % 24,
        minutes % 60
    )
}

fn job_name(source: &Source, lang: Lang) -> String {
    store::rel_path(lang, source.slug())
}

#[must_use]
pub(crate) fn chain(err: &(dyn core::error::Error + 'static)) -> String {
    let mut line = err.to_string();
    let mut cause = err.source();
    while let Some(inner) = cause {
        line.push_str(": ");
        line.push_str(&inner.to_string());
        cause = inner.source();
    }
    line
}

#[derive(Debug, Default)]
pub struct Verified {
    pub good: usize,
    pub missing: Vec<String>,
    pub corrupt: Vec<(String, String)>,
    pub deleted: usize,
    pub unlisted: usize,
    pub manifest: bool,
}

impl Verified {
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.missing.is_empty() && self.corrupt.is_empty()
    }
}

pub fn verify(domain_dir: &Path, sources: &[Source], delete: bool) -> Result<Verified> {
    if delete {
        store::clean_temp(domain_dir)?;
    }
    let mut manifest = Manifest::load(domain_dir)?;
    let mut verified = Verified {
        manifest: manifest.exists(),
        ..Verified::default()
    };
    let mut listed = HashSet::new();
    for source in sources {
        for lang in Lang::ALL {
            let rel = store::rel_path(lang, source.slug());
            let expect = Expect {
                lang,
                topic: source.topic,
                qid: source.qid,
            };
            let problem = match store::check_file(domain_dir, &rel, expect, &manifest)? {
                FileState::Good { .. } => {
                    verified.good += 1;
                    None
                }
                FileState::Missing => {
                    eprintln!("verify path={rel} status=missing");
                    verified.missing.push(rel.clone());
                    None
                }
                FileState::Unrecorded { .. } => Some("has no checksum in the manifest".to_string()),
                FileState::Corrupt(problem) => Some(problem),
            };
            if let Some(problem) = problem {
                eprintln!("verify path={rel} status=corrupt problem=\"{problem}\"");
                if delete {
                    let path = domain_dir.join(&rel);
                    fs::remove_file(&path).map_err(|source| Error::Io { path, source })?;
                    manifest.remove(&rel)?;
                    verified.deleted += 1;
                    eprintln!("verify path={rel} status=deleted");
                }
                verified.corrupt.push((rel.clone(), problem));
            }
            listed.insert(rel);
        }
    }
    for lang in Lang::ALL {
        let Ok(entries) = fs::read_dir(domain_dir.join(lang.as_str())) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".txt")
                && !name.starts_with('.')
                && !listed.contains(&format!("{lang}/{name}"))
            {
                verified.unlisted += 1;
            }
        }
    }
    Ok(verified)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eta_reads_as_days_hours_minutes() {
        let cases = [
            (0, "0d00h00m"),
            (59, "0d00h01m"),
            (3600, "0d01h00m"),
            (86_400 + 2 * 3600 + 3 * 60, "1d02h03m"),
            (7140 * 60, "4d23h00m"),
        ];
        for (secs, text) in cases {
            assert_eq!(format_eta(Duration::from_secs(secs)), text, "{secs}");
        }
    }
}
