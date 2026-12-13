use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use achievements::ProblemRef;
use coding::{Domain, DomainId, LocalizedText, Problem, ProblemId};

use crate::Error;

#[derive(Debug)]
pub struct ProblemSet {
    domains: Box<[CodeDomain]>,
    skipped: Box<[PathBuf]>,
}

#[derive(Debug)]
pub(crate) struct CodeDomain {
    pub(crate) domain: Domain,
    pub(crate) problems: Box<[Problem]>,
}

impl ProblemSet {
    pub fn load(dir: &Path) -> Result<Self, Error> {
        let read = |path: &Path, source| Error::ReadProblems {
            path: path.into(),
            source,
        };
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                eprintln!(
                    "warn no problems directory, so the code section is empty path={}",
                    dir.display()
                );
                return Ok(Self::empty());
            }
            Err(source) => return Err(read(dir, source)),
        };
        let mut domain_dirs = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|source| read(dir, source))?;
            let is_dir = entry
                .file_type()
                .map_err(|source| read(&entry.path(), source))?
                .is_dir();
            if is_dir {
                domain_dirs.push(entry.path());
            }
        }
        domain_dirs.sort();
        let mut domains = Vec::new();
        let mut skipped = Vec::new();
        for domain_dir in domain_dirs {
            match load_domain(&domain_dir)? {
                Some(domain) => domains.push(domain),
                None => skipped.push(domain_dir),
            }
        }
        Ok(Self {
            domains: domains.into(),
            skipped: skipped.into(),
        })
    }

    #[must_use]
    pub fn empty() -> Self {
        Self {
            domains: Box::new([]),
            skipped: Box::new([]),
        }
    }

    pub fn domains(&self) -> impl Iterator<Item = (&Domain, usize)> {
        self.domains
            .iter()
            .map(|code| (&code.domain, code.problems.len()))
    }

    #[must_use]
    pub fn skipped(&self) -> &[PathBuf] {
        &self.skipped
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.domains.iter().map(|code| code.problems.len()).sum()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn code_domains(&self) -> &[CodeDomain] {
        &self.domains
    }

    pub(crate) fn problem(&self, domain: &DomainId, id: &ProblemId) -> Option<&Problem> {
        self.domains
            .iter()
            .find(|code| code.domain.id == *domain)?
            .problems
            .iter()
            .find(|problem| problem.id == *id)
    }

    pub(crate) fn refs(&self) -> Vec<ProblemRef> {
        self.domains
            .iter()
            .flat_map(|code| code.problems.iter().map(ProblemRef::from))
            .collect()
    }

    pub(crate) fn names(&self) -> Vec<(DomainId, LocalizedText)> {
        self.domains
            .iter()
            .map(|code| (code.domain.id.clone(), code.domain.name.clone()))
            .collect()
    }
}

fn load_domain(dir: &Path) -> Result<Option<CodeDomain>, Error> {
    let manifest = dir.join("domain.toml");
    let text = match fs::read_to_string(&manifest) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(Error::ReadProblems {
                path: manifest,
                source,
            });
        }
    };
    let domain: Domain = toml::from_str(&text).map_err(|source| Error::ParseProblem {
        path: manifest.clone(),
        source: Box::new(source),
    })?;
    if dir.file_name().and_then(|name| name.to_str()) != Some(domain.id.as_str()) {
        return Err(Error::ProblemMismatch {
            path: manifest,
            field: "id",
            found: domain.id.to_string(),
            expected: "the name of its directory",
        });
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir).map_err(|source| Error::ReadProblems {
        path: dir.into(),
        source,
    })? {
        let path = entry
            .map_err(|source| Error::ReadProblems {
                path: dir.into(),
                source,
            })?
            .path();
        let is_problem = path.extension().is_some_and(|ext| ext == "toml")
            && path.file_name().is_some_and(|name| name != "domain.toml");
        if is_problem {
            paths.push(path);
        }
    }
    paths.sort();
    let mut problems = Vec::with_capacity(paths.len());
    for path in paths {
        let text = fs::read_to_string(&path).map_err(|source| Error::ReadProblems {
            path: path.clone(),
            source,
        })?;
        let problem: Problem = toml::from_str(&text).map_err(|source| Error::ParseProblem {
            path: path.clone(),
            source: Box::new(source),
        })?;
        if problem.domain != domain.id {
            return Err(Error::ProblemMismatch {
                path,
                field: "domain",
                found: problem.domain.to_string(),
                expected: "the name of its directory",
            });
        }
        if path.file_stem().and_then(|stem| stem.to_str()) != Some(problem.id.as_str()) {
            return Err(Error::ProblemMismatch {
                path,
                field: "id",
                found: problem.id.to_string(),
                expected: "the name of its file without `.toml`",
            });
        }
        if problem.tests.is_empty() {
            return Err(Error::ProblemWithoutTests { path });
        }
        problems.push(problem);
    }
    problems.sort_by(|a, b| (a.difficulty, &a.id).cmp(&(b.difficulty, &b.id)));
    Ok(Some(CodeDomain {
        domain,
        problems: problems.into(),
    }))
}
