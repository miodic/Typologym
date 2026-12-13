use alloc::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use api::{ArticleSummary, Category, Domain, DomainId, Lang, Qid};
use corpus::{Article, Header};

use crate::Error;

#[derive(Debug)]
pub struct CorpusIndex {
    domains: Box<[Domain]>,
    articles: BTreeMap<(DomainId, Qid, Lang), Entry>,
    skipped: Box<[PathBuf]>,
    empty: Box<[DomainId]>,
}

#[derive(Debug)]
pub(crate) struct Entry {
    header: Header,
    path: PathBuf,
    categories: Box<[(Category, u32)]>,
    paragraphs: u32,
}

impl Entry {
    pub(crate) const fn header(&self) -> &Header {
        &self.header
    }

    pub(crate) fn offers(&self, category: Category) -> bool {
        self.categories
            .iter()
            .any(|&(offered, _)| offered == category)
    }

    pub(crate) fn categories(&self) -> &[(Category, u32)] {
        &self.categories
    }

    pub(crate) const fn paragraphs(&self) -> u32 {
        self.paragraphs
    }

    pub(crate) fn read(&self) -> Result<Article, Error> {
        parse(&self.path)
    }
}

impl CorpusIndex {
    pub fn load(dir: &Path) -> Result<Self, Error> {
        let read = |path: &Path, source| Error::ReadCorpus {
            path: path.into(),
            source,
        };
        let mut domain_dirs = Vec::new();
        for entry in fs::read_dir(dir).map_err(|source| read(dir, source))? {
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
        let mut empty = Vec::new();
        let mut articles = BTreeMap::new();
        for domain_dir in domain_dirs {
            let Some(domain) = manifest(&domain_dir)? else {
                skipped.push(domain_dir);
                continue;
            };
            if load_domain(&domain_dir, &domain, &mut articles)? == 0 {
                empty.push(domain.id);
                continue;
            }
            domains.push(domain);
        }
        Ok(Self {
            domains: domains.into(),
            articles,
            skipped: skipped.into(),
            empty: empty.into(),
        })
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.articles.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.articles.is_empty()
    }

    #[must_use]
    pub fn domains(&self) -> &[Domain] {
        &self.domains
    }

    #[must_use]
    pub fn articles_of(&self, domain: DomainId) -> usize {
        self.articles
            .keys()
            .filter(|(of, _, _)| *of == domain)
            .count()
    }

    #[must_use]
    pub fn skipped(&self) -> &[PathBuf] {
        &self.skipped
    }

    #[must_use]
    pub fn empty(&self) -> &[DomainId] {
        &self.empty
    }

    pub(crate) fn get(&self, domain: DomainId, qid: Qid, lang: Lang) -> Option<&Entry> {
        self.articles.get(&(domain, qid, lang))
    }

    pub(crate) fn domain(&self, id: DomainId) -> Option<&Domain> {
        self.domains.iter().find(|domain| domain.id == id)
    }

    pub(crate) fn entries_of(&self, domain: DomainId) -> impl Iterator<Item = &Entry> {
        self.articles
            .iter()
            .filter(move |((of, _, _), _)| *of == domain)
            .map(|(_, entry)| entry)
    }

    pub(crate) fn topic_of(&self, domain: DomainId, qid: Qid) -> Option<api::TopicId> {
        Lang::ALL
            .into_iter()
            .find_map(|lang| self.get(domain, qid, lang))
            .map(|entry| entry.header.topic)
    }

    pub(crate) fn title(&self, domain: DomainId, qid: Qid, lang: Lang) -> Option<&str> {
        self.get(domain, qid, lang)
            .map(|entry| entry.header.title.as_str())
    }

    fn topic_rank(&self, domain: DomainId, entry: &Entry) -> usize {
        self.domains
            .iter()
            .find(|of| of.id == domain)
            .and_then(|of| {
                of.topics
                    .iter()
                    .position(|topic| topic.id == entry.header.topic)
            })
            .unwrap_or(usize::MAX)
    }

    pub(crate) fn summaries(&self, lang: Option<Lang>) -> Vec<ArticleSummary> {
        let mut summaries: Vec<(usize, ArticleSummary)> = self
            .articles
            .iter()
            .filter(|(_, entry)| lang.is_none_or(|lang| entry.header.lang == lang))
            .map(|(&(domain, _, _), entry)| {
                let summary = ArticleSummary {
                    domain,
                    qid: entry.header.qid,
                    lang: entry.header.lang,
                    topic: entry.header.topic,
                    title: entry.header.title.clone(),
                    categories: entry.categories.to_vec(),
                };
                (self.topic_rank(domain, entry), summary)
            })
            .collect();
        summaries.sort_by(|(rank_a, a), (rank_b, b)| {
            (a.domain, rank_a, a.lang, &a.title).cmp(&(b.domain, rank_b, b.lang, &b.title))
        });
        summaries.into_iter().map(|(_, summary)| summary).collect()
    }
}

fn manifest(domain_dir: &Path) -> Result<Option<Domain>, Error> {
    let path = domain_dir.join("domain.toml");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(Error::ReadCorpus { path, source }),
    };
    let domain: Domain = toml::from_str(&text).map_err(|source| Error::Manifest {
        path: path.clone(),
        source: Box::new(source),
    })?;
    if domain_dir.file_name().and_then(|name| name.to_str()) != Some(domain.id.as_str()) {
        return Err(Error::DomainMismatch {
            path,
            id: domain.id,
        });
    }
    Ok(Some(domain))
}

fn load_domain(
    domain_dir: &Path,
    domain: &Domain,
    articles: &mut BTreeMap<(DomainId, Qid, Lang), Entry>,
) -> Result<usize, Error> {
    let mut loaded = 0_usize;
    let read = |path: &Path, source| Error::ReadCorpus {
        path: path.into(),
        source,
    };
    for lang in Lang::ALL {
        let lang_dir = domain_dir.join(lang.as_str());
        let entries = match fs::read_dir(&lang_dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(source) => return Err(read(&lang_dir, source)),
        };
        for entry in entries {
            let path = entry.map_err(|source| read(&lang_dir, source))?.path();
            if path.extension().is_none_or(|ext| ext != "txt") {
                continue;
            }
            let article = parse(&path)?;
            if article.header.lang != lang {
                return Err(Error::LangMismatch {
                    path,
                    header: article.header.lang,
                });
            }
            if domain.topic(article.header.topic).is_none() {
                return Err(Error::UnknownTopic {
                    path,
                    topic: article.header.topic,
                    domain: domain.id,
                });
            }
            let key = (domain.id, article.header.qid, lang);
            if articles.contains_key(&key) {
                return Err(Error::DuplicateArticle {
                    path,
                    qid: key.1,
                    lang,
                });
            }
            let categories = article
                .categories()
                .filter_map(|category| {
                    let len = article.passage(category)?.typable_len();
                    Some((category, u32::try_from(len).unwrap_or(u32::MAX)))
                })
                .collect();
            let paragraphs = article.paragraph_count();
            let header = article.header;
            articles.insert(
                key,
                Entry {
                    header,
                    path,
                    categories,
                    paragraphs,
                },
            );
            loaded += 1;
        }
    }
    Ok(loaded)
}

fn parse(path: &Path) -> Result<Article, Error> {
    let text = fs::read_to_string(path).map_err(|source| Error::ReadCorpus {
        path: path.into(),
        source,
    })?;
    corpus::parse(&text).map_err(|source| Error::ParseCorpus {
        path: path.into(),
        source,
    })
}
