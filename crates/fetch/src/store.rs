use alloc::collections::BTreeMap;
use core::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use corpus::{Article, Header, Lang, Qid, TopicId};
use sha2::{Digest, Sha256};

use crate::{Error, Result};

pub(crate) const MANIFEST: &str = ".manifest";

const TEMP_SUFFIX: &str = ".tmp";

#[derive(Debug)]
pub(crate) struct Manifest {
    path: PathBuf,
    entries: BTreeMap<String, String>,
    exists: bool,
}

impl Manifest {
    pub(crate) fn load(domain_dir: &Path) -> Result<Self> {
        let path = domain_dir.join(MANIFEST);
        let (entries, exists) = match fs::read_to_string(&path) {
            Ok(text) => {
                let (entries, bad) = parse_manifest(&text);
                if bad > 0 {
                    eprintln!(
                        "warn manifest path={} unreadable_lines={bad}",
                        path.display()
                    );
                }
                (entries, true)
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => (BTreeMap::new(), false),
            Err(source) => return Err(io_error(&path, source)),
        };
        Ok(Self {
            path,
            entries,
            exists,
        })
    }

    #[must_use]
    pub(crate) const fn exists(&self) -> bool {
        self.exists
    }

    #[must_use]
    pub(crate) fn get(&self, rel: &str) -> Option<&str> {
        self.entries.get(rel).map(String::as_str)
    }

    pub(crate) fn set(&mut self, rel: &str, hash: String) -> Result<()> {
        if self.entries.get(rel) == Some(&hash) {
            return Ok(());
        }
        self.entries.insert(rel.to_string(), hash);
        self.save()
    }

    pub(crate) fn remove(&mut self, rel: &str) -> Result<()> {
        if self.entries.remove(rel).is_some() {
            self.save()?;
        }
        Ok(())
    }

    fn save(&mut self) -> Result<()> {
        write_atomic(&self.path, render_manifest(&self.entries).as_bytes())?;
        self.exists = true;
        Ok(())
    }
}

fn parse_manifest(text: &str) -> (BTreeMap<String, String>, usize) {
    let mut entries = BTreeMap::new();
    let mut bad = 0;
    for line in text.lines().filter(|line| !line.is_empty()) {
        match line.split_once("  ") {
            Some((hash, rel)) if is_sha256_hex(hash) && !rel.is_empty() => {
                entries.insert(rel.to_string(), hash.to_string());
            }
            _ => bad += 1,
        }
    }
    (entries, bad)
}

fn render_manifest(entries: &BTreeMap<String, String>) -> String {
    let mut text = String::with_capacity(entries.len() * 100);
    for (rel, hash) in entries {
        writeln!(text, "{hash}  {rel}").expect("writing to a String cannot fail");
    }
    text
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[must_use]
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(hex, "{byte:02x}").expect("writing to a String cannot fail");
    }
    hex
}

#[must_use]
pub(crate) fn rel_path(lang: Lang, slug: &str) -> String {
    format!("{lang}/{slug}.txt")
}

fn temp_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    path.with_file_name(format!(".{name}{TEMP_SUFFIX}"))
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let temp = temp_path(path);
    write_synced(&temp, bytes)?;
    rename_synced(&temp, path)
}

fn write_synced(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = File::create(path).map_err(|source| io_error(path, source))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|source| io_error(path, source))
}

fn rename_synced(from: &Path, to: &Path) -> Result<()> {
    fs::rename(from, to).map_err(|source| io_error(to, source))?;
    if let Some(dir) = to.parent() {
        // Why: the rename is durable only once the directory entry reaches the disk.
        File::open(dir)
            .and_then(|dir| dir.sync_all())
            .map_err(|source| io_error(dir, source))?;
    }
    Ok(())
}

pub(crate) fn write_article(
    domain_dir: &Path,
    rel: &str,
    text: &str,
    expected: &Header,
    manifest: &mut Manifest,
) -> Result<()> {
    let path = domain_dir.join(rel);
    if let Err(problem) = check_written(text, expected) {
        return Err(Error::Rendered { path, problem });
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|source| io_error(dir, source))?;
    }
    let temp = temp_path(&path);
    write_synced(&temp, text.as_bytes())?;
    let back = fs::read(&temp).map_err(|source| io_error(&temp, source))?;
    if back != text.as_bytes() {
        let _ = fs::remove_file(&temp);
        return Err(Error::Corrupt {
            path,
            problem: format!(
                "read back {} bytes that differ from the {} bytes written",
                back.len(),
                text.len()
            ),
        });
    }
    // Why: the manifest takes the checksum before the rename so a crash between them forces a refetch.
    manifest.set(rel, sha256_hex(&back))?;
    rename_synced(&temp, &path)
}

fn check_written(text: &str, expected: &Header) -> core::result::Result<(), String> {
    let article = corpus::parse(text).map_err(|err| format!("does not parse ({err})"))?;
    if article.blocks.is_empty() {
        return Err("has no text".to_string());
    }
    let expected = Article {
        header: expected.clone(),
        blocks: Vec::new(),
    }
    .canonical()
    .header;
    let found = &article.header;
    if found != &expected {
        return Err(format!(
            "has the header qid={} lang={} revision={} title={:?}, not qid={} lang={} revision={} title={:?}",
            found.qid,
            found.lang,
            found.revision,
            found.title,
            expected.qid,
            expected.lang,
            expected.revision,
            expected.title
        ));
    }
    Ok(())
}

pub(crate) fn clean_temp(domain_dir: &Path) -> Result<usize> {
    let mut removed = 0;
    let dirs = core::iter::once(domain_dir.to_path_buf())
        .chain(Lang::ALL.map(|lang| domain_dir.join(lang.as_str())));
    for dir in dirs {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(source) => return Err(io_error(&dir, source)),
        };
        for entry in entries {
            let path = entry.map_err(|source| io_error(&dir, source))?.path();
            let is_temp = path.file_name().is_some_and(|name| {
                let name = name.to_string_lossy();
                name.starts_with('.') && name.ends_with(TEMP_SUFFIX)
            });
            if is_temp {
                fs::remove_file(&path).map_err(|source| io_error(&path, source))?;
                eprintln!("cleanup removed={}", path.display());
                removed += 1;
            }
        }
    }
    Ok(removed)
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Expect {
    pub lang: Lang,
    pub topic: TopicId,
    pub qid: Option<Qid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FileState {
    Good { header: Box<Header>, hash: String },
    Unrecorded { header: Box<Header>, hash: String },
    Missing,
    Corrupt(String),
}

pub(crate) fn check_file(
    domain_dir: &Path,
    rel: &str,
    expect: Expect,
    manifest: &Manifest,
) -> Result<FileState> {
    let path = domain_dir.join(rel);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(FileState::Missing),
        Err(source) => return Err(io_error(&path, source)),
    };
    let hash = sha256_hex(&bytes);
    Ok(match check_text(&bytes, expect) {
        Err(problem) => FileState::Corrupt(problem),
        Ok(header) => match manifest.get(rel) {
            Some(recorded) if recorded != hash => FileState::Corrupt(format!(
                "checksum {hash} differs from the manifest {recorded}"
            )),
            None if manifest.exists() => FileState::Unrecorded {
                header: Box::new(header),
                hash,
            },
            Some(_) | None => FileState::Good {
                header: Box::new(header),
                hash,
            },
        },
    })
}

fn check_text(bytes: &[u8], expect: Expect) -> core::result::Result<Header, String> {
    let text = core::str::from_utf8(bytes).map_err(|err| format!("is not UTF-8 ({err})"))?;
    let article = corpus::parse(text).map_err(|err| format!("does not parse ({err})"))?;
    let header = article.header;
    if article.blocks.is_empty() {
        return Err("has no text".to_string());
    }
    if header.lang != expect.lang {
        return Err(format!("has lang={}, not {}", header.lang, expect.lang));
    }
    if header.topic != expect.topic {
        return Err(format!("has topic={}, not {}", header.topic, expect.topic));
    }
    if let Some(qid) = expect.qid
        && header.qid != qid
    {
        return Err(format!("has qid={}, not {qid}", header.qid));
    }
    Ok(header)
}

fn io_error(path: &Path, source: io::Error) -> Error {
    Error::Io {
        path: path.to_path_buf(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use corpus::{CC_BY_SA_4_0, Revision};

    fn header() -> Header {
        Header {
            title: "Andorra".to_string(),
            qid: "Q228".parse().unwrap(),
            lang: Lang::En,
            topic: "europe-countries".parse().unwrap(),
            revision: Revision::from(1_390_718_261),
            url: "https://en.wikipedia.org/wiki/Andorra".to_string(),
            license: CC_BY_SA_4_0.to_string(),
        }
    }

    fn text(header: &Header) -> String {
        let article = Article {
            header: header.clone(),
            blocks: vec![corpus::Block::Paragraph(vec![corpus::Span::Text(
                "Andorra is a country.".to_string(),
            )])],
        };
        let mut text = String::new();
        corpus::write(&article, &mut text).unwrap();
        text
    }

    fn expect() -> Expect {
        Expect {
            lang: Lang::En,
            topic: "europe-countries".parse().unwrap(),
            qid: Some("Q228".parse().unwrap()),
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fetch-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn manifest_round_trips_and_skips_bad_lines() {
        let a = sha256_hex(b"a");
        let b = sha256_hex(b"b");
        let text = format!("{b}  en/b.txt\nnot a line\n{a}  de/a.txt\n\nXYZ  en/c.txt\n");
        let (entries, bad) = parse_manifest(&text);
        assert_eq!(bad, 2);
        assert_eq!(
            render_manifest(&entries),
            format!("{a}  de/a.txt\n{b}  en/b.txt\n")
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn written_article_is_checked_against_its_header() {
        let header = header();
        assert_eq!(check_written(&text(&header), &header), Ok(()));
        let cases = [
            Header {
                revision: Revision::from(1),
                ..header.clone()
            },
            Header {
                qid: "Q1".parse().unwrap(),
                ..header.clone()
            },
            Header {
                lang: Lang::De,
                ..header.clone()
            },
            Header {
                title: "Andorra la Vella".to_string(),
                ..header.clone()
            },
        ];
        for other in cases {
            let problem = check_written(&text(&other), &header).unwrap_err();
            assert!(problem.starts_with("has the header"), "{problem}");
        }
        let full = text(&header);
        let header_only = &full[..full.find("\n\n").unwrap() + 1];
        assert_eq!(
            check_written(header_only, &header),
            Err("has no text".to_string())
        );
        assert!(
            check_written("garbage", &header)
                .unwrap_err()
                .starts_with("does not parse")
        );
    }

    #[test]
    fn write_article_renames_only_a_checked_file_and_records_it() {
        let dir = scratch("write");
        let mut manifest = Manifest::load(&dir).unwrap();
        assert!(!manifest.exists());
        let header = header();
        let rel = rel_path(Lang::En, "andorra");
        write_article(&dir, &rel, &text(&header), &header, &mut manifest).unwrap();
        let written = fs::read(dir.join(&rel)).unwrap();
        assert_eq!(manifest.get(&rel), Some(sha256_hex(&written).as_str()));
        assert!(!dir.join("en/.andorra.txt.tmp").exists());

        let reloaded = Manifest::load(&dir).unwrap();
        assert!(reloaded.exists());
        assert_eq!(reloaded.get(&rel), manifest.get(&rel));
        assert!(matches!(
            check_file(&dir, &rel, expect(), &reloaded).unwrap(),
            FileState::Good { .. }
        ));

        let wrong = Header {
            revision: Revision::from(7),
            ..header.clone()
        };
        for unusable in [text(&wrong), "garbage".to_string()] {
            let result = write_article(&dir, &rel, &unusable, &header, &mut manifest);
            assert!(matches!(result, Err(Error::Rendered { .. })), "{result:?}");
            assert_eq!(
                result.unwrap_err().failure(),
                crate::Failure::Permanent,
                "a rendering that fails its check fails again on a retry"
            );
        }
        assert_eq!(fs::read(dir.join(&rel)).unwrap(), written);
        assert_eq!(Manifest::load(&dir).unwrap().get(&rel), reloaded.get(&rel));
        assert!(!dir.join("en/.andorra.txt.tmp").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn check_file_finds_missing_corrupt_and_unrecorded_files() {
        let dir = scratch("check");
        let header = header();
        let rel = rel_path(Lang::En, "andorra");
        let mut manifest = Manifest::load(&dir).unwrap();
        assert_eq!(
            check_file(&dir, &rel, expect(), &manifest).unwrap(),
            FileState::Missing
        );
        write_article(&dir, &rel, &text(&header), &header, &mut manifest).unwrap();

        let path = dir.join(&rel);
        let good = fs::read_to_string(&path).unwrap();
        fs::write(&path, good.replace("country", "kountry")).unwrap();
        let state = check_file(&dir, &rel, expect(), &manifest).unwrap();
        assert!(
            matches!(&state, FileState::Corrupt(problem) if problem.contains("manifest")),
            "{state:?}"
        );
        fs::write(&path, &good[..20]).unwrap();
        assert!(matches!(
            check_file(&dir, &rel, expect(), &manifest).unwrap(),
            FileState::Corrupt(_)
        ));
        let other = Expect {
            qid: Some("Q1".parse().unwrap()),
            ..expect()
        };
        fs::write(&path, &good).unwrap();
        assert!(matches!(
            check_file(&dir, &rel, other, &manifest).unwrap(),
            FileState::Corrupt(problem) if problem.contains("qid")
        ));
        manifest.remove(&rel).unwrap();
        manifest.set("en/other.txt", sha256_hex(b"x")).unwrap();
        assert!(matches!(
            check_file(&dir, &rel, expect(), &manifest).unwrap(),
            FileState::Unrecorded { .. }
        ));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn clean_temp_removes_only_temporary_files() {
        let dir = scratch("clean");
        fs::create_dir_all(dir.join("de")).unwrap();
        for name in [
            ".manifest.tmp",
            "de/.berlin.txt.tmp",
            "de/berlin.txt",
            ".manifest",
            "de/notes.tmp",
        ] {
            fs::write(dir.join(name), "x").unwrap();
        }
        assert_eq!(clean_temp(&dir).unwrap(), 2);
        for (name, exists) in [
            (".manifest.tmp", false),
            ("de/.berlin.txt.tmp", false),
            ("de/berlin.txt", true),
            (".manifest", true),
            ("de/notes.tmp", true),
        ] {
            assert_eq!(dir.join(name).exists(), exists, "{name}");
        }
        assert_eq!(clean_temp(&dir.join("absent")).unwrap(), 0);
        fs::remove_dir_all(&dir).unwrap();
    }
}
