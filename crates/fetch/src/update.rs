use std::fs;
use std::path::{Path, PathBuf};

use corpus::{Article, Header, Lang, Qid, Revision};
use serde::Deserialize;

use crate::{Client, Error, Result, Source, extract};

pub const LICENSE: &str = "CC BY-SA 4.0";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub lang: Lang,
    pub title: String,
    pub revision: Revision,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    Unchanged,
    Written,
}

pub fn update(
    client: &mut Client,
    corpus_dir: &Path,
    source: &Source,
    force: bool,
) -> Result<[(Lang, Written); 2]> {
    let en_api = api_url(Lang::En);
    let body = client.get(
        &en_api,
        &query(&[
            ("prop", "revisions|pageprops|langlinks"),
            ("ppprop", "wikibase_item"),
            ("lllang", "de"),
            ("titles", &source.title),
        ]),
    )?;
    let page = first_page(&en_api, &body)?;
    let qid = page
        .pageprops
        .as_ref()
        .and_then(|props| props.wikibase_item.parse::<Qid>().ok())
        .ok_or_else(|| Error::Response {
            url: en_api.clone(),
            problem: format!("no Wikidata id for `{}`", source.title),
        })?;
    let de_title = page
        .langlinks
        .iter()
        .find(|link| link.lang == "de")
        .map(|link| link.title.clone())
        .ok_or_else(|| Error::MissingArticle {
            lang: Lang::De,
            title: source.title.clone(),
        })?;
    let en = page.remote(Lang::En, &source.title)?;

    let de_api = api_url(Lang::De);
    let body = client.get(
        &de_api,
        &query(&[("prop", "revisions"), ("titles", &de_title)]),
    )?;
    let de = first_page(&de_api, &body)?.remote(Lang::De, &de_title)?;

    let mut written = [
        (Lang::De, Written::Unchanged),
        (Lang::En, Written::Unchanged),
    ];
    for (remote, slot) in [de, en].iter().zip(&mut written) {
        *slot = (
            remote.lang,
            sync(client, corpus_dir, source, qid, remote, force)?,
        );
    }
    Ok(written)
}

#[must_use]
pub fn header(source: &Source, qid: Qid, remote: &Remote) -> Header {
    Header {
        title: remote.title.clone(),
        qid,
        lang: remote.lang,
        topic: source.topic,
        revision: remote.revision,
        url: article_url(remote.lang, &remote.title),
        license: LICENSE.to_string(),
    }
}

#[must_use]
pub fn render(header: Header, html: &str) -> String {
    let article = Article {
        blocks: extract(header.lang, html),
        header,
    };
    let mut text = String::with_capacity(html.len() / 4);
    corpus::write(&article, &mut text).expect("writing to a String cannot fail");
    text
}

fn sync(
    client: &mut Client,
    corpus_dir: &Path,
    source: &Source,
    qid: Qid,
    remote: &Remote,
    force: bool,
) -> Result<Written> {
    let dir = corpus_dir.join(remote.lang.as_str());
    let path = dir.join(format!("{}.txt", source.slug()));
    let committed = committed_revision(&path)?;
    if !force && committed == Some(remote.revision) {
        eprintln!(
            "article lang={} path={} revision={} status=unchanged",
            remote.lang,
            path.display(),
            remote.revision
        );
        return Ok(Written::Unchanged);
    }
    let url = format!(
        "https://{}.wikipedia.org/w/rest.php/v1/revision/{}/html",
        remote.lang, remote.revision
    );
    let html = client.get(&url, &[])?;
    let text = render(header(source, qid, remote), &html);
    fs::create_dir_all(&dir).map_err(|source| io_error(&dir, source))?;
    fs::write(&path, &text).map_err(|source| io_error(&path, source))?;
    eprintln!(
        "article lang={} path={} revision={} bytes={} status=written",
        remote.lang,
        path.display(),
        remote.revision,
        text.len()
    );
    Ok(Written::Written)
}

fn committed_revision(path: &Path) -> Result<Option<Revision>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(corpus::parse_header(&text)
            .ok()
            .map(|header| header.revision)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(io_error(path, source)),
    }
}

fn io_error(path: &Path, source: std::io::Error) -> Error {
    Error::Io {
        path: PathBuf::from(path),
        source,
    }
}

fn api_url(lang: Lang) -> String {
    format!("https://{lang}.wikipedia.org/w/api.php")
}

fn query<'a>(extra: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut pairs = vec![
        ("action", "query"),
        ("rvprop", "ids"),
        ("redirects", "1"),
        ("format", "json"),
        ("formatversion", "2"),
    ];
    pairs.extend_from_slice(extra);
    pairs
}

fn article_url(lang: Lang, title: &str) -> String {
    let mut url = format!("https://{lang}.wikipedia.org/wiki/");
    for byte in title.bytes() {
        match byte {
            b' ' => url.push('_'),
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'.'
            | b'_'
            | b'~'
            | b'('
            | b')'
            | b','
            | b':' => url.push(char::from(byte)),
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url
}

#[derive(Deserialize)]
struct Response {
    query: Query,
}

#[derive(Deserialize)]
struct Query {
    pages: Vec<Page>,
}

#[derive(Deserialize)]
struct Page {
    title: String,
    #[serde(default)]
    revisions: Vec<PageRevision>,
    pageprops: Option<PageProps>,
    #[serde(default)]
    langlinks: Vec<LangLink>,
}

#[derive(Deserialize)]
struct PageRevision {
    revid: u64,
}

#[derive(Deserialize)]
struct PageProps {
    wikibase_item: String,
}

#[derive(Deserialize)]
struct LangLink {
    lang: String,
    title: String,
}

impl Page {
    fn remote(&self, lang: Lang, asked: &str) -> Result<Remote> {
        let revision = self
            .revisions
            .first()
            .ok_or_else(|| Error::MissingArticle {
                lang,
                title: asked.to_string(),
            })?;
        Ok(Remote {
            lang,
            title: self.title.clone(),
            revision: Revision::from(revision.revid),
        })
    }
}

fn first_page(url: &str, body: &str) -> Result<Page> {
    let response: Response = serde_json::from_str(body).map_err(|err| Error::Response {
        url: url.to_string(),
        problem: format!("JSON that does not fit a query result ({err})"),
    })?;
    response
        .query
        .pages
        .into_iter()
        .next()
        .ok_or_else(|| Error::Response {
            url: url.to_string(),
            problem: "a query result with no page".to_string(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn article_url() {
        assert_eq!(
            super::article_url(Lang::En, "Black hole"),
            "https://en.wikipedia.org/wiki/Black_hole"
        );
        assert_eq!(
            super::article_url(Lang::De, "Desoxyribonukleinsäure"),
            "https://de.wikipedia.org/wiki/Desoxyribonukleins%C3%A4ure"
        );
        assert_eq!(
            super::article_url(Lang::En, "Evolution (biology)"),
            "https://en.wikipedia.org/wiki/Evolution_(biology)"
        );
    }

    #[test]
    fn page_of_a_query_result() {
        let body = r#"{"batchcomplete":true,"query":{"pages":[{"pageid":7955,"ns":0,"title":"DNA","revisions":[{"revid":1388548052,"parentid":1386029671}],"pageprops":{"wikibase_item":"Q7430"},"langlinks":[{"lang":"de","title":"Desoxyribonukleinsäure"}]}]}}"#;
        let page = first_page("u", body).unwrap();
        assert_eq!(
            page.remote(Lang::En, "DNA").unwrap(),
            Remote {
                lang: Lang::En,
                title: "DNA".to_string(),
                revision: Revision::from(1_388_548_052),
            }
        );
        assert_eq!(page.langlinks[0].title, "Desoxyribonukleinsäure");

        let missing = r#"{"query":{"pages":[{"ns":0,"title":"Nope","missing":true}]}}"#;
        let page = first_page("u", missing).unwrap();
        assert!(matches!(
            page.remote(Lang::De, "Nope"),
            Err(Error::MissingArticle { lang: Lang::De, .. })
        ));
        assert!(matches!(
            first_page("u", "<html>"),
            Err(Error::Response { .. })
        ));
    }
}
