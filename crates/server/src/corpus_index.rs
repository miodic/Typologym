use alloc::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use api::{ArticleSummary, Category, Lang, Qid};
use corpus::{Article, Header};

use crate::Error;

#[derive(Debug)]
pub struct CorpusIndex {
    articles: BTreeMap<(Qid, Lang), Entry>,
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
        fs::metadata(dir).map_err(|source| read(dir, source))?;
        let mut articles = BTreeMap::new();
        for lang in Lang::ALL {
            let lang_dir = dir.join(lang.as_str());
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
                let key = (article.header.qid, lang);
                if articles.contains_key(&key) {
                    return Err(Error::DuplicateArticle {
                        path,
                        qid: key.0,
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
            }
        }
        Ok(Self { articles })
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.articles.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.articles.is_empty()
    }

    pub(crate) fn get(&self, qid: Qid, lang: Lang) -> Option<&Entry> {
        self.articles.get(&(qid, lang))
    }

    pub(crate) fn title(&self, qid: Qid, lang: Lang) -> Option<&str> {
        self.get(qid, lang).map(|entry| entry.header.title.as_str())
    }

    pub(crate) fn summaries(&self, lang: Option<Lang>) -> Vec<ArticleSummary> {
        let mut summaries: Vec<ArticleSummary> = self
            .articles
            .values()
            .filter(|entry| lang.is_none_or(|lang| entry.header.lang == lang))
            .map(|entry| ArticleSummary {
                qid: entry.header.qid,
                lang: entry.header.lang,
                topic: entry.header.topic,
                title: entry.header.title.clone(),
                categories: entry.categories.to_vec(),
            })
            .collect();
        summaries.sort_by(|a, b| (a.topic, a.lang, &a.title).cmp(&(b.topic, b.lang, &b.title)));
        summaries
    }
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
