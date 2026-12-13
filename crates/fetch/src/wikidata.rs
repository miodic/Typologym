use std::collections::HashMap;

use corpus::Qid;
use serde::Deserialize;

use crate::{Client, Error, Failure, Result, run::chain};

const SPARQL: &str = "https://query.wikidata.org/sparql";
const API: &str = "https://www.wikidata.org/w/api.php";
const ENTITY_PREFIX: &str = "http://www.wikidata.org/entity/";

const INDEX_ATTEMPTS: u32 = 5;

pub(crate) type Row = HashMap<String, String>;

pub(crate) fn with_attempts<T>(
    client: &mut Client,
    what: &str,
    mut request: impl FnMut(&mut Client) -> Result<T>,
) -> Result<T> {
    let mut attempt = 1;
    loop {
        match request(client) {
            Ok(value) => return Ok(value),
            Err(err) if attempt < INDEX_ATTEMPTS && err.failure() == Failure::Transient => {
                eprintln!(
                    "warn index request={what} attempt={attempt} error=\"{}\"",
                    chain(&err)
                );
                attempt += 1;
            }
            Err(err) => return Err(err),
        }
    }
}

pub(crate) fn sparql(client: &mut Client, what: &str, query: &str) -> Result<Vec<Row>> {
    with_attempts(client, what, |client| {
        let body = client.post_form(SPARQL, &[("query", query), ("format", "json")])?;
        parse_sparql(&body)
    })
    .inspect(|rows| eprintln!("index request={what} rows={}", rows.len()))
}

#[derive(Deserialize)]
struct SparqlResponse {
    results: SparqlResults,
}

#[derive(Deserialize)]
struct SparqlResults {
    bindings: Vec<HashMap<String, Binding>>,
}

#[derive(Deserialize)]
struct Binding {
    value: String,
}

fn parse_sparql(body: &str) -> Result<Vec<Row>> {
    let response: SparqlResponse = serde_json::from_str(body).map_err(|err| Error::Response {
        url: SPARQL.to_string(),
        problem: format!("JSON that does not fit a SPARQL result ({err})"),
    })?;
    Ok(response
        .results
        .bindings
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|(name, binding)| (name, binding.value))
                .collect()
        })
        .collect())
}

pub(crate) fn entity(uri: &str) -> Option<Qid> {
    uri.strip_prefix(ENTITY_PREFIX)?.parse().ok()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sitelinks {
    pub qid: Qid,
    pub en: String,
    pub de: Option<String>,
}

pub(crate) fn by_en_titles(
    client: &mut Client,
    titles: &[&str],
) -> Result<HashMap<String, Sitelinks>> {
    let mut resolved = HashMap::with_capacity(titles.len());
    for (idx, chunk) in titles.chunks(50).enumerate() {
        let joined = chunk.join("|");
        let items = with_attempts(client, "wbgetentities", |client| {
            let body = client.get(
                API,
                &[
                    ("action", "wbgetentities"),
                    ("sites", "enwiki"),
                    ("titles", &joined),
                    ("props", "sitelinks"),
                    ("sitefilter", "enwiki|dewiki"),
                    ("format", "json"),
                ],
            )?;
            parse_entities(&body)
        })?;
        eprintln!(
            "index request=wbgetentities batch={} titles={} items={}",
            idx + 1,
            chunk.len(),
            items.len()
        );
        for item in items {
            resolved.insert(item.en.clone(), item);
        }
    }
    Ok(resolved)
}

#[derive(Deserialize)]
struct EntitiesResponse {
    entities: HashMap<String, Entity>,
}

#[derive(Deserialize)]
struct Entity {
    id: Option<String>,
    #[serde(default)]
    sitelinks: HashMap<String, Sitelink>,
}

#[derive(Deserialize)]
struct Sitelink {
    title: String,
}

fn parse_entities(body: &str) -> Result<Vec<Sitelinks>> {
    let response: EntitiesResponse = serde_json::from_str(body).map_err(|err| Error::Response {
        url: API.to_string(),
        problem: format!("JSON that does not fit a wbgetentities result ({err})"),
    })?;
    let mut items: Vec<Sitelinks> = response
        .entities
        .into_values()
        .filter_map(|entity| {
            let qid = entity.id?.parse().ok()?;
            let en = entity.sitelinks.get("enwiki")?.title.clone();
            let de = entity
                .sitelinks
                .get("dewiki")
                .map(|link| link.title.clone());
            Some(Sitelinks { qid, en, de })
        })
        .collect();
    items.sort_by_key(|item| item.qid);
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn qid(s: &str) -> Qid {
        s.parse().unwrap()
    }

    #[test]
    fn sparql_rows_keep_each_bound_variable() {
        let body = r#"{"head":{"vars":["country","en","continent"]},"results":{"bindings":[
            {"country":{"type":"uri","value":"http://www.wikidata.org/entity/Q228"},"en":{"xml:lang":"en","type":"literal","value":"Andorra"},"continent":{"type":"uri","value":"http://www.wikidata.org/entity/Q46"}},
            {"country":{"type":"uri","value":"http://www.wikidata.org/entity/Q1"},"en":{"type":"literal","value":"X"}}
        ]}}"#;
        let rows = parse_sparql(body).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["en"], "Andorra");
        assert_eq!(entity(&rows[0]["continent"]), Some(qid("Q46")));
        assert!(!rows[1].contains_key("continent"));
        assert!(matches!(
            parse_sparql("<html>"),
            Err(Error::Response { .. })
        ));
        assert_eq!(entity("http://www.wikidata.org/entity/L5"), None);
        assert_eq!(entity("Q5"), None);
    }

    #[test]
    fn entities_keep_items_with_an_english_article() {
        let body = r#"{"entities":{
            "Q11982":{"type":"item","id":"Q11982","sitelinks":{"enwiki":{"site":"enwiki","title":"Photosynthesis","badges":[]},"dewiki":{"site":"dewiki","title":"Fotosynthese","badges":[]}}},
            "Q7430":{"type":"item","id":"Q7430","sitelinks":{"enwiki":{"site":"enwiki","title":"DNA","badges":[]}}},
            "-1":{"site":"enwiki","title":"Nope","missing":""}
        },"success":1}"#;
        let items = parse_entities(body).unwrap();
        assert_eq!(
            items,
            [
                Sitelinks {
                    qid: qid("Q7430"),
                    en: "DNA".to_string(),
                    de: None,
                },
                Sitelinks {
                    qid: qid("Q11982"),
                    en: "Photosynthesis".to_string(),
                    de: Some("Fotosynthese".to_string()),
                },
            ]
        );
    }
}
