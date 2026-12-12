use alloc::collections::BTreeMap;
use core::fmt::Write as _;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use corpus::Qid;

use crate::wikidata::{self, Row, entity};
use crate::{Client, Error, Result, parse_domain, parse_sources, slug, store};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Continent {
    Europe,
    Asia,
    Africa,
    NorthAmerica,
    SouthAmerica,
    Oceania,
}

impl Continent {
    pub const ALL: [Self; 6] = [
        Self::Europe,
        Self::Asia,
        Self::Africa,
        Self::NorthAmerica,
        Self::SouthAmerica,
        Self::Oceania,
    ];

    pub const PRIORITY: [Self; 6] = [
        Self::Europe,
        Self::Africa,
        Self::Asia,
        Self::NorthAmerica,
        Self::SouthAmerica,
        Self::Oceania,
    ];

    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Europe => "europe",
            Self::Asia => "asia",
            Self::Africa => "africa",
            Self::NorthAmerica => "north-america",
            Self::SouthAmerica => "south-america",
            Self::Oceania => "oceania",
        }
    }

    const fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Europe => ("Europa", "Europe"),
            Self::Asia => ("Asien", "Asia"),
            Self::Africa => ("Afrika", "Africa"),
            Self::NorthAmerica => ("Nordamerika", "North America"),
            Self::SouthAmerica => ("Südamerika", "South America"),
            Self::Oceania => ("Ozeanien", "Oceania"),
        }
    }

    fn from_item(qid: Qid) -> Option<Self> {
        Some(match qid.get().get() {
            46 => Self::Europe,
            48 => Self::Asia,
            15 => Self::Africa,
            49 | 27611 | 664_609 => Self::NorthAmerica,
            18 => Self::SouthAmerica,
            55643 | 538 | 3960 => Self::Oceania,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Country,
    Capital,
    Region,
}

impl Kind {
    pub const ALL: [Self; 3] = [Self::Country, Self::Capital, Self::Region];

    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Country => "countries",
            Self::Capital => "capitals",
            Self::Region => "regions",
        }
    }

    const fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Country => ("Länder", "countries"),
            Self::Capital => ("Hauptstädte", "capitals"),
            Self::Region => ("Regionen", "regions"),
        }
    }
}

fn topics() -> impl Iterator<Item = (Continent, Kind)> {
    Continent::ALL
        .into_iter()
        .flat_map(|continent| Kind::ALL.map(|kind| (continent, kind)))
}

fn topic_id(continent: Continent, kind: Kind) -> String {
    format!("{}-{}", continent.slug(), kind.slug())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub continent: Continent,
    pub kind: Kind,
    pub title: String,
    pub qid: Qid,
    pub file: Option<String>,
}

#[derive(Debug, Default)]
pub struct Dropped {
    pub no_continent: Vec<String>,
    pub no_continent_members: Vec<String>,
    pub duplicate: usize,
    pub same_file: Vec<String>,
}

const COUNTRY: &str = "
  ?country p:P31 ?inst .
  ?inst ps:P31 wd:Q3624078 ; wikibase:rank ?instRank .
  FILTER(?instRank != wikibase:DeprecatedRank)
  FILTER NOT EXISTS { ?inst pq:P582 ?instEnd }
  FILTER NOT EXISTS { ?country wdt:P576 ?dissolved }";

fn sitelinks(var: &str) -> String {
    format!(
        "
  ?enSite schema:about ?{var} ; schema:isPartOf <https://en.wikipedia.org/> ; schema:name ?en .
  ?deSite schema:about ?{var} ; schema:isPartOf <https://de.wikipedia.org/> ; schema:name ?de ."
    )
}

fn countries_query() -> String {
    format!(
        "SELECT ?country ?en ?continent WHERE {{{COUNTRY}{}
  OPTIONAL {{ ?country wdt:P30 ?continent }}
}}",
        sitelinks("country")
    )
}

fn capitals_query() -> String {
    format!(
        "SELECT ?country ?capital ?en WHERE {{{COUNTRY}
  ?country p:P36 ?capStatement .
  ?capStatement ps:P36 ?capital ; wikibase:rank ?capRank .
  FILTER(?capRank != wikibase:DeprecatedRank)
  FILTER NOT EXISTS {{ ?capStatement pq:P582 ?capEnd }}
  FILTER NOT EXISTS {{ ?capital wdt:P576 ?capDissolved }}{}
}}",
        sitelinks("capital")
    )
}

const CLASSES_QUERY: &str = "SELECT DISTINCT ?class WHERE {
  { ?class wdt:P279 wd:Q10864048 } UNION { ?class wdt:P279/wdt:P279 wd:Q10864048 }
}";

// Why: a property path inside this query exceeds the 60 s limit of the query service.
fn regions_query(classes: &[Qid]) -> String {
    let mut values = String::new();
    for class in classes {
        write!(values, " wd:{class}").expect("writing to a String cannot fail");
    }
    format!(
        "SELECT ?country ?sub ?en WHERE {{
  hint:Query hint:optimizer \"None\" .
  VALUES ?class {{{values} }}
  ?sub wdt:P31 ?class .
  FILTER NOT EXISTS {{ ?sub wdt:P576 ?subDissolved }}
  ?sub wdt:P17 ?country .{}
}}",
        sitelinks("sub")
    )
}

#[derive(Debug, Default)]
pub struct Rows {
    countries: Vec<Row>,
    capitals: Vec<Row>,
    regions: Vec<Row>,
}

pub fn query(client: &mut Client) -> Result<Rows> {
    let countries = wikidata::sparql(client, "countries", &countries_query())?;
    let capitals = wikidata::sparql(client, "capitals", &capitals_query())?;
    let classes: Vec<Qid> = wikidata::sparql(client, "region-classes", CLASSES_QUERY)?
        .iter()
        .filter_map(|row| row.get("class").and_then(|uri| entity(uri)))
        .collect();
    if classes.is_empty() {
        return Err(Error::Index {
            problem: "Wikidata returned no class of first-level subdivisions".to_string(),
        });
    }
    let regions = wikidata::sparql(client, "regions", &regions_query(&classes))?;
    Ok(Rows {
        countries,
        capitals,
        regions,
    })
}

#[must_use]
pub fn build(rows: &Rows) -> (Vec<Entry>, Dropped) {
    let mut dropped = Dropped::default();
    let mut titles: BTreeMap<Qid, String> = BTreeMap::new();
    let mut continents: BTreeMap<Qid, HashSet<Continent>> = BTreeMap::new();
    for row in &rows.countries {
        let (Some(country), Some(en)) = (
            row.get("country").and_then(|uri| entity(uri)),
            row.get("en"),
        ) else {
            continue;
        };
        titles.insert(country, en.clone());
        let found = continents.entry(country).or_default();
        if let Some(continent) = row
            .get("continent")
            .and_then(|uri| entity(uri))
            .and_then(Continent::from_item)
        {
            found.insert(continent);
        }
    }
    let mut country_continent: HashMap<Qid, Continent> = HashMap::new();
    for (country, found) in &continents {
        match Continent::PRIORITY
            .into_iter()
            .find(|continent| found.contains(continent))
        {
            Some(continent) => {
                country_continent.insert(*country, continent);
            }
            None => dropped
                .no_continent
                .push(format!("{} | {country}", titles[country])),
        }
    }

    let mut taken: HashSet<Qid> = HashSet::new();
    let mut entries = Vec::new();
    for (country, title) in &titles {
        if let Some(&continent) = country_continent.get(country) {
            taken.insert(*country);
            entries.push(Entry {
                continent,
                kind: Kind::Country,
                title: title.clone(),
                qid: *country,
                file: None,
            });
        }
    }
    for (kind, rows, var) in [
        (Kind::Capital, &rows.capitals, "capital"),
        (Kind::Region, &rows.regions, "sub"),
    ] {
        let mut members: Vec<(Qid, Qid, &str)> = rows
            .iter()
            .filter_map(|row| {
                let country = entity(row.get("country")?)?;
                let item = entity(row.get(var)?)?;
                Some((country, item, row.get("en")?.as_str()))
            })
            .collect();
        members.sort_unstable();
        members.dedup();
        for (country, item, title) in members {
            let Some(&continent) = country_continent.get(&country) else {
                dropped
                    .no_continent_members
                    .push(format!("{title} | {item} of {country}"));
                continue;
            };
            if !taken.insert(item) {
                dropped.duplicate += 1;
                continue;
            }
            entries.push(Entry {
                continent,
                kind,
                title: title.to_string(),
                qid: item,
                file: None,
            });
        }
    }

    let order: HashMap<(Continent, Kind), usize> = topics()
        .enumerate()
        .map(|(idx, topic)| (topic, idx))
        .collect();
    entries.sort_by(|a, b| {
        order[&(a.continent, a.kind)]
            .cmp(&order[&(b.continent, b.kind)])
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.qid.cmp(&b.qid))
    });
    let mut slugs = HashSet::new();
    entries.retain_mut(|entry| {
        let plain = slug(&entry.title);
        if !plain.is_empty() && slugs.insert(plain.clone()) {
            return true;
        }
        let qid = entry.qid.to_string().to_ascii_lowercase();
        let file = if plain.is_empty() {
            qid
        } else {
            format!("{plain}-{qid}")
        };
        if slugs.insert(file.clone()) {
            entry.file = Some(file);
            return true;
        }
        dropped
            .same_file
            .push(format!("{} | {}", entry.title, entry.qid));
        false
    });
    (entries, dropped)
}

#[must_use]
pub fn render_sources(entries: &[Entry]) -> String {
    let mut text = String::from(
        "# The articles of the geography domain, one per line: `topic: English Wikipedia title | Wikidata id`.\n\
         # `corpus-fetch geography-index` writes this file from Wikidata, so a change belongs in its queries.\n\
         # The German article comes through the language link of the English one.\n",
    );
    let mut last = None;
    for entry in entries {
        let topic = (entry.continent, entry.kind);
        if last != Some(topic) {
            text.push('\n');
            last = Some(topic);
        }
        write!(
            text,
            "{}: {} | {}",
            topic_id(entry.continent, entry.kind),
            entry.title,
            entry.qid
        )
        .expect("writing to a String cannot fail");
        if let Some(file) = &entry.file {
            write!(text, " | {file}").expect("writing to a String cannot fail");
        }
        text.push('\n');
    }
    text
}

#[must_use]
pub fn render_domain() -> String {
    let mut text = String::from(
        "id = \"geography\"
license = \"CC BY-SA 4.0\"
license_url = \"https://creativecommons.org/licenses/by-sa/4.0/\"

[name]
de = \"Geografie\"
en = \"Geography\"

[description]
de = \"Einleitungen und Abschnitte aus Artikeln der deutschen Wikipedia über die Staaten der Welt, ihre Hauptstädte und ihre Regionen.\"
en = \"Introductions and sections of English Wikipedia articles on the countries of the world, their capitals, and their regions.\"
",
    );
    for (continent, kind) in topics() {
        let (continent_de, continent_en) = continent.names();
        let (kind_de, kind_en) = kind.names();
        write!(
            text,
            "\n[[topics]]\nid = \"{}\"\nname = {{ de = \"{continent_de}: {kind_de}\", en = \"{continent_en}: {kind_en}\" }}\n",
            topic_id(continent, kind)
        )
        .expect("writing to a String cannot fail");
    }
    text
}

#[must_use]
pub fn counts(entries: &[Entry]) -> Vec<(String, usize)> {
    topics()
        .map(|(continent, kind)| {
            let count = entries
                .iter()
                .filter(|entry| entry.continent == continent && entry.kind == kind)
                .count();
            (topic_id(continent, kind), count)
        })
        .collect()
}

pub fn index(client: &mut Client, domain_dir: &Path) -> Result<(Vec<Entry>, Dropped)> {
    let rows = query(client)?;
    let (entries, dropped) = build(&rows);
    let domain_text = render_domain();
    let sources_text = render_sources(&entries);
    let domain = parse_domain(&domain_text).map_err(|err| Error::Index {
        problem: format!("the generated domain.toml does not parse ({err})"),
    })?;
    let parsed = parse_sources(&sources_text, &domain)?;
    if parsed.len() != entries.len() {
        return Err(Error::Index {
            problem: format!("{} entries became {} sources", entries.len(), parsed.len()),
        });
    }
    std::fs::create_dir_all(domain_dir).map_err(|source| Error::Io {
        path: domain_dir.to_path_buf(),
        source,
    })?;
    store::write_atomic(&domain_dir.join("domain.toml"), domain_text.as_bytes())?;
    store::write_atomic(&domain_dir.join("sources.txt"), sources_text.as_bytes())?;
    Ok((entries, dropped))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(pairs: &[(&str, &str)]) -> Row {
        pairs
            .iter()
            .map(|(name, value)| {
                let value = if value.starts_with('Q') {
                    format!("http://www.wikidata.org/entity/{value}")
                } else {
                    (*value).to_string()
                };
                ((*name).to_string(), value)
            })
            .collect()
    }

    fn country(qid: &str, en: &str, continent: Option<&str>) -> Row {
        let mut pairs = vec![("country", qid), ("en", en)];
        if let Some(continent) = continent {
            pairs.push(("continent", continent));
        }
        row(&pairs)
    }

    fn lines(entries: &[Entry]) -> Vec<String> {
        render_sources(entries)
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn build_assigns_continents_roles_and_order() {
        let rows = Rows {
            countries: vec![
                country("Q159", "Russia", Some("Q48")),
                country("Q159", "Russia", Some("Q46")),
                country("Q79", "Egypt", Some("Q48")),
                country("Q79", "Egypt", Some("Q15")),
                country("Q183", "Germany", Some("Q46")),
                country("Q235", "Monaco", Some("Q46")),
                country("Q252", "Indonesia", Some("Q48")),
                country("Q252", "Indonesia", Some("Q538")),
                country("Q99", "Nowhere", Some("Q51")),
                country("Q98", "Nowhere Else", None),
            ],
            capitals: vec![
                row(&[("country", "Q183"), ("capital", "Q64"), ("en", "Berlin")]),
                row(&[("country", "Q235"), ("capital", "Q235"), ("en", "Monaco")]),
                row(&[("country", "Q79"), ("capital", "Q85"), ("en", "Cairo")]),
                row(&[
                    ("country", "Q85"),
                    ("capital", "Q1"),
                    ("en", "Of a non-state"),
                ]),
                row(&[("country", "Q98"), ("capital", "Q97"), ("en", "Somewhere")]),
            ],
            regions: vec![
                row(&[("country", "Q183"), ("sub", "Q64"), ("en", "Berlin")]),
                row(&[("country", "Q183"), ("sub", "Q980"), ("en", "Bavaria")]),
                row(&[("country", "Q183"), ("sub", "Q980"), ("en", "Bavaria")]),
                row(&[("country", "Q159"), ("sub", "Q5389"), ("en", "Tatarstan")]),
                row(&[("country", "Q159"), ("sub", "Q7"), ("en", "Bavaria!")]),
                row(&[("country", "Q159"), ("sub", "Q8"), ("en", "\u{3b1}")]),
                row(&[("country", "Q99"), ("sub", "Q96"), ("en", "Inland")]),
            ],
        };
        let (entries, dropped) = build(&rows);
        assert_eq!(
            lines(&entries),
            [
                "europe-countries: Germany | Q183",
                "europe-countries: Monaco | Q235",
                "europe-countries: Russia | Q159",
                "europe-capitals: Berlin | Q64",
                "europe-regions: Bavaria | Q980",
                "europe-regions: Bavaria! | Q7 | bavaria-q7",
                "europe-regions: Tatarstan | Q5389",
                "europe-regions: \u{3b1} | Q8 | q8",
                "asia-countries: Indonesia | Q252",
                "africa-countries: Egypt | Q79",
                "africa-capitals: Cairo | Q85",
            ]
        );
        assert_eq!(
            dropped.no_continent,
            ["Nowhere Else | Q98", "Nowhere | Q99"]
        );
        assert_eq!(
            dropped.no_continent_members,
            [
                "Of a non-state | Q1 of Q85",
                "Somewhere | Q97 of Q98",
                "Inland | Q96 of Q99"
            ]
        );
        assert_eq!(dropped.duplicate, 2);
        assert!(dropped.same_file.is_empty());
        let rendered = render_sources(&entries);
        let parsed = parse_sources(&rendered, &parse_domain(&render_domain()).unwrap()).unwrap();
        assert_eq!(parsed.len(), entries.len());
        assert_eq!(parsed[5].slug(), "bavaria-q7");
    }

    #[test]
    fn rendered_files_parse_and_keep_the_order() {
        let entries = vec![
            Entry {
                continent: Continent::Europe,
                kind: Kind::Country,
                title: "Andorra".to_string(),
                qid: "Q228".parse().unwrap(),
                file: None,
            },
            Entry {
                continent: Continent::Oceania,
                kind: Kind::Region,
                title: "Northern Territory".to_string(),
                qid: "Q3235".parse().unwrap(),
                file: None,
            },
        ];
        let domain = parse_domain(&render_domain()).unwrap();
        let ids: Vec<&str> = domain
            .topics
            .iter()
            .map(|topic| topic.id.as_str())
            .collect();
        assert_eq!(ids.len(), 18);
        assert_eq!(
            &ids[..4],
            [
                "europe-countries",
                "europe-capitals",
                "europe-regions",
                "asia-countries"
            ]
        );
        assert_eq!(ids[17], "oceania-regions");
        let europe = domain.topic("europe-regions".parse().unwrap()).unwrap();
        assert_eq!(europe.name.de, "Europa: Regionen");
        assert_eq!(europe.name.en, "Europe: regions");
        let sources = parse_sources(&render_sources(&entries), &domain).unwrap();
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[1].title, "Northern Territory");
        assert_eq!(sources[1].qid, Some("Q3235".parse().unwrap()));
        let counts = counts(&entries);
        assert_eq!(counts[0], ("europe-countries".to_string(), 1));
        assert_eq!(counts[17], ("oceania-regions".to_string(), 1));
    }

    #[test]
    fn the_committed_index_renders_byte_identical() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../corpus/geography/sources.txt"
        );
        let committed = std::fs::read_to_string(path).unwrap();
        let domain = parse_domain(&render_domain()).unwrap();
        let entries: Vec<Entry> = parse_sources(&committed, &domain)
            .unwrap()
            .into_iter()
            .map(|source| {
                let (continent, kind) = topics()
                    .find(|&(continent, kind)| topic_id(continent, kind) == source.topic.as_str())
                    .unwrap();
                let file =
                    (source.slug() != slug(&source.title)).then(|| source.slug().to_string());
                Entry {
                    continent,
                    kind,
                    title: source.title,
                    qid: source.qid.unwrap(),
                    file,
                }
            })
            .collect();
        assert_eq!(render_sources(&entries), committed);
    }

    #[test]
    fn regions_query_inlines_the_classes() {
        let query = regions_query(&["Q1221156".parse().unwrap(), "Q35657".parse().unwrap()]);
        assert!(
            query.contains("VALUES ?class { wd:Q1221156 wd:Q35657 }"),
            "{query}"
        );
    }
}
