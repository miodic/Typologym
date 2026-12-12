use corpus::{Article, CC_BY_SA_4_0, Header, Lang, Qid, Revision};
use serde::Deserialize;

use crate::{Client, Error, Result, Source, extract};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub lang: Lang,
    pub title: String,
    pub revision: Revision,
}

// Why: the Action API takes at most 50 titles per request from a client without the bot right.
pub const BATCH: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub qid: Qid,
    de: Remote,
    en: Remote,
}

impl Found {
    #[must_use]
    pub const fn remote(&self, lang: Lang) -> &Remote {
        match lang {
            Lang::De => &self.de,
            Lang::En => &self.en,
        }
    }
}

pub fn lookup(client: &mut Client, sources: &[&Source]) -> Result<Vec<Result<Found>>> {
    let en_api = api_url(Lang::En);
    let titles = join_titles(sources.iter().map(|source| source.title.as_str()));
    let body = client.get(
        &en_api,
        &query(&[
            ("prop", "revisions|pageprops|langlinks"),
            ("ppprop", "wikibase_item"),
            ("lllang", "de"),
            ("lllimit", "max"),
            ("titles", &titles),
        ]),
    )?;
    let en_batch = parse_query(&en_api, &body)?;
    let english: Vec<Result<(Qid, String, Remote)>> = sources
        .iter()
        .map(|source| english(&en_api, &en_batch, source))
        .collect();

    let de_api = api_url(Lang::De);
    let de_titles = join_titles(
        english
            .iter()
            .filter_map(|found| found.as_ref().ok())
            .map(|(_, de_title, _)| de_title.as_str()),
    );
    let de_batch = if de_titles.is_empty() {
        Query::default()
    } else {
        let body = client.get(
            &de_api,
            &query(&[("prop", "revisions"), ("titles", &de_titles)]),
        )?;
        parse_query(&de_api, &body)?
    };
    Ok(english
        .into_iter()
        .map(|found| {
            let (qid, de_title, en) = found?;
            let de = de_batch
                .page(&de_title)
                .ok_or_else(|| Error::MissingArticle {
                    lang: Lang::De,
                    title: de_title.clone(),
                })?
                .remote(Lang::De, &de_title)?;
            Ok(Found { qid, de, en })
        })
        .collect())
}

fn english(url: &str, batch: &Query, source: &Source) -> Result<(Qid, String, Remote)> {
    let title = source.title.as_str();
    let page = batch.page(title).ok_or_else(|| Error::MissingArticle {
        lang: Lang::En,
        title: title.to_string(),
    })?;
    let en = page.remote(Lang::En, title)?;
    let qid = page
        .pageprops
        .as_ref()
        .and_then(|props| props.wikibase_item.parse::<Qid>().ok())
        .ok_or_else(|| Error::Response {
            url: url.to_string(),
            problem: format!("no Wikidata id for `{title}`"),
        })?;
    if let Some(expected) = source.qid
        && expected != qid
    {
        return Err(Error::WrongItem {
            title: title.to_string(),
            expected,
            found: qid,
        });
    }
    let de_title = page
        .langlinks
        .iter()
        .find(|link| link.lang == "de")
        .map(|link| link.title.clone())
        .ok_or_else(|| Error::MissingArticle {
            lang: Lang::De,
            title: title.to_string(),
        })?;
    Ok((qid, de_title, en))
}

fn join_titles<'a>(titles: impl IntoIterator<Item = &'a str>) -> String {
    let mut joined = String::new();
    for title in titles {
        if !joined.is_empty() {
            joined.push('|');
        }
        joined.push_str(title);
    }
    joined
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
        license: CC_BY_SA_4_0.to_string(),
    }
}

pub fn fetch_html(client: &mut Client, remote: &Remote) -> Result<String> {
    let url = format!(
        "https://{}.wikipedia.org/w/rest.php/v1/revision/{}/html",
        remote.lang, remote.revision
    );
    let html = client.get(&url, &[])?;
    check_html(&html, remote.lang, remote.revision)
        .map_err(|problem| Error::Response { url, problem })?;
    Ok(html)
}

fn check_html(html: &str, lang: Lang, revision: Revision) -> core::result::Result<(), String> {
    if html.trim().is_empty() {
        return Err("an empty body".to_string());
    }
    let root = html
        .find("<html")
        .and_then(|start| html[start..].find('>').map(|end| &html[start..start + end]))
        .ok_or_else(|| "a body without an <html> element".to_string())?;
    let names_revision = root
        .split_once(" about=\"")
        .and_then(|(_, about)| about.split_once('"'))
        .is_some_and(|(about, _)| {
            about.starts_with(&format!("//{lang}.wikipedia.org/wiki/"))
                && about.ends_with(&format!("/revision/{revision}"))
        });
    if !names_revision {
        return Err(format!(
            "HTML whose root does not name revision {revision} of {lang}.wikipedia.org"
        ));
    }
    if !html.contains("parsoid-body") {
        return Err("HTML without the Parsoid body".to_string());
    }
    if !html.trim_end().ends_with("</html>") {
        return Err("HTML that ends before </html>".to_string());
    }
    Ok(())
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

#[derive(Default, Deserialize)]
struct Query {
    #[serde(default)]
    normalized: Vec<Rename>,
    #[serde(default)]
    redirects: Vec<Rename>,
    pages: Vec<Page>,
}

#[derive(Deserialize)]
struct Rename {
    from: String,
    to: String,
}

impl Query {
    fn page(&self, asked: &str) -> Option<&Page> {
        let mut title = asked;
        for _ in 0..3 {
            if let Some(page) = self.pages.iter().find(|page| page.title == title) {
                return Some(page);
            }
            title = &self
                .normalized
                .iter()
                .chain(&self.redirects)
                .find(|rename| rename.from == title)?
                .to;
        }
        None
    }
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

fn parse_query(url: &str, body: &str) -> Result<Query> {
    serde_json::from_str::<Response>(body)
        .map(|response| response.query)
        .map_err(|err| Error::Response {
            url: url.to_string(),
            problem: format!("JSON that does not fit a query result ({err})"),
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
    fn html_is_checked_before_extraction() {
        let revision = Revision::from(1_390_718_261);
        let good = r#"<!DOCTYPE html>
<html prefix="dc: http://purl.org/dc/terms/" about="//en.wikipedia.org/wiki/Special:Redirect/revision/1390718261"><head><title>Andorra</title></head>
<body class="mw-content-ltr mw-parser-output parsoid-body" lang="en"><section data-mw-section-id="0"><p>Andorra.</p></section></body></html>
"#;
        assert_eq!(check_html(good, Lang::En, revision), Ok(()));
        let german = good
            .replace("//en.", "//de.")
            .replace("Special:Redirect", "Spezial:Weiterleitung");
        assert_eq!(check_html(&german, Lang::De, revision), Ok(()));
        let cases = [
            ("", "empty"),
            ("  \n", "empty"),
            ("<p>Rate limited</p>", "<html>"),
            (&good.replace("1390718261", "1390718234"), "revision"),
            (&good.replace("1390718261", "13907182610"), "revision"),
            (&good.replace("//en.", "//de."), "revision"),
            (&good.replace("parsoid-body", "x"), "Parsoid"),
            (&good[..good.len() - 20], "ends"),
        ];
        for (html, problem) in cases {
            let found = check_html(html, Lang::En, revision).unwrap_err();
            assert!(found.contains(problem), "{html:?}: {found}");
        }
        let elsewhere = good
            .replace(
                "about=\"//en.wikipedia.org/wiki/Special:Redirect/revision/1390718261\"",
                "",
            )
            .replace(
                "<p>Andorra.</p>",
                "<p>//en.wikipedia.org/wiki/Special:Redirect/revision/1390718261\"</p>",
            );
        assert!(check_html(&elsewhere, Lang::En, revision).is_err());
    }

    #[test]
    fn lookup_rejects_a_title_of_another_item() {
        let body = r#"{"query":{"pages":[
            {"title":"Georgia","revisions":[{"revid":5}],"pageprops":{"wikibase_item":"Q1428"},"langlinks":[{"lang":"de","title":"Georgia"}]}
        ]}}"#;
        let batch = parse_query("u", body).unwrap();
        let source = |qid: &str| Source {
            topic: "europe-countries".parse().unwrap(),
            title: "Georgia".to_string(),
            qid: Some(qid.parse().unwrap()),
        };
        assert!(english("u", &batch, &source("Q1428")).is_ok());
        assert!(matches!(
            english("u", &batch, &source("Q230")),
            Err(Error::WrongItem { .. })
        ));
    }

    #[test]
    fn revision_batching() {
        let body = r#"{"batchcomplete":true,"query":{
            "normalized":[{"fromencoded":false,"from":"black hole","to":"Black hole"}],
            "redirects":[{"from":"Deoxyribonucleic acid","to":"DNA"}],
            "pages":[
                {"ns":0,"title":"Nope","missing":true},
                {"pageid":4650,"ns":0,"title":"Black hole","revisions":[{"revid":1390000001}],"pageprops":{"wikibase_item":"Q589"},"langlinks":[{"lang":"de","title":"Schwarzes Loch"}]},
                {"pageid":7955,"ns":0,"title":"DNA","revisions":[{"revid":1388548052}],"pageprops":{"wikibase_item":"Q7430"},"langlinks":[{"lang":"de","title":"Desoxyribonukleinsäure"}]},
                {"pageid":24544,"ns":0,"title":"Photosynthesis","revisions":[{"revid":1390736525}],"pageprops":{"wikibase_item":"Q11982"},"langlinks":[{"lang":"de","title":"Fotosynthese"}]}
            ]}}"#;
        let batch = parse_query("u", body).unwrap();
        let revisions: Vec<(String, u64)> =
            ["Photosynthesis", "black hole", "Deoxyribonucleic acid"]
                .into_iter()
                .map(|asked| {
                    let remote = batch.page(asked).unwrap().remote(Lang::En, asked).unwrap();
                    (remote.title, remote.revision.get())
                })
                .collect();
        assert_eq!(
            revisions,
            [
                ("Photosynthesis".to_string(), 1_390_736_525),
                ("Black hole".to_string(), 1_390_000_001),
                ("DNA".to_string(), 1_388_548_052),
            ]
        );
        assert_eq!(
            batch.page("black hole").unwrap().langlinks[0].title,
            "Schwarzes Loch"
        );
        assert!(matches!(
            batch.page("Nope").unwrap().remote(Lang::En, "Nope"),
            Err(Error::MissingArticle { lang: Lang::En, .. })
        ));
        assert!(batch.page("Unasked").is_none());
        assert!(matches!(
            parse_query("u", "<html>"),
            Err(Error::Response { .. })
        ));
    }
}
