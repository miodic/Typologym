use core::fmt::Write as _;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use corpus::{Domain, Qid, TopicId};

use crate::wikidata::{self, with_attempts};
use crate::{Client, Error, Result, parse_sources, slug, store};

#[derive(Debug, Clone, Copy)]
pub struct Part {
    pub page: &'static str,
    pub sections: &'static [&'static str],
    pub include: Option<&'static [&'static str]>,
    pub exclude: &'static [&'static str],
    pub topic: &'static str,
}

const L4_PHYSICAL: &str = "Wikipedia:Vital articles/Level 4/Physical sciences";
const L4_BIOLOGY: &str = "Wikipedia:Vital articles/Level 4/Biology and health sciences";
const L4_MATHEMATICS: &str = "Wikipedia:Vital articles/Level 4/Mathematics";
const L5_MATHEMATICS: &str = "Wikipedia:Vital articles/Level 5/Mathematics";
const L5_COMPUTING: &str =
    "Wikipedia:Vital articles/Level 5/Technology/Computing and communication";

pub const PARTS: [Part; 8] = [
    Part {
        page: L4_PHYSICAL,
        sections: &["Measurement", "Astronomy", "Physics"],
        include: None,
        exclude: &[],
        topic: "physics",
    },
    Part {
        page: L4_PHYSICAL,
        sections: &["Chemistry"],
        include: None,
        exclude: &[],
        topic: "chemistry",
    },
    Part {
        page: L4_PHYSICAL,
        sections: &["Earth science"],
        include: None,
        exclude: &[],
        topic: "earth-science",
    },
    Part {
        page: L4_BIOLOGY,
        sections: &[
            "Biology and health sciences: General",
            "Anatomy and morphology",
            "Biochemistry and molecular biology",
            "Biological processes and physiology",
            "Botany",
            "Cell biology",
            "Ecology",
            "Zoology",
            "Organisms",
        ],
        include: None,
        exclude: &[],
        topic: "biology",
    },
    Part {
        page: L4_MATHEMATICS,
        sections: &[
            "Basics",
            "Geometry",
            "Algebra",
            "Statistics and probability",
            "Discrete mathematics",
            "Calculus and analysis",
            "Other",
        ],
        include: None,
        exclude: &[],
        topic: "mathematics",
    },
    Part {
        page: L5_MATHEMATICS,
        sections: &["Theoretical computer science"],
        include: None,
        exclude: &[],
        topic: "computer-science",
    },
    Part {
        page: L5_COMPUTING,
        sections: &["Computing and information technology"],
        include: Some(&[
            "Basics",
            "Computer science",
            "Computer architecture concepts",
            "Computer hardware",
            "Data storage and memory",
            "Networks",
            "Software development: General",
            "Programming paradigms",
        ]),
        exclude: &["File formats", "User interface"],
        topic: "computer-science",
    },
    Part {
        page: L5_COMPUTING,
        sections: &["Electronics"],
        include: Some(&["Digital logic"]),
        exclude: &[],
        topic: "computer-science",
    },
];

#[must_use]
pub fn titles(wikitext: &str, part: &Part) -> Vec<String> {
    let mut path: Vec<(usize, &str)> = Vec::new();
    let mut found = Vec::new();
    for line in wikitext.lines() {
        let line = line.trim_end();
        if line.starts_with('=') {
            let level = line.bytes().take_while(|&b| b == b'=').count();
            let name = line.trim_matches('=').trim();
            while path.last().is_some_and(|&(last, _)| last >= level) {
                path.pop();
            }
            path.push((level, name));
            continue;
        }
        if !line.starts_with('#') {
            continue;
        }
        let section = path
            .iter()
            .find(|&&(level, _)| level == 2)
            .map(|&(_, name)| name);
        if !section.is_some_and(|section| part.sections.contains(&section)) {
            continue;
        }
        let deeper = || {
            path.iter()
                .filter(|&&(level, _)| level > 2)
                .map(|&(_, name)| name)
        };
        if let Some(include) = part.include
            && !deeper().any(|name| include.contains(&name))
        {
            continue;
        }
        if deeper().any(|name| part.exclude.contains(&name)) {
            continue;
        }
        if let Some(title) = first_article_link(line) {
            found.push(title);
        }
    }
    found
}

fn first_article_link(line: &str) -> Option<String> {
    let mut rest = line;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let end = after.find("]]")?;
        let target = after[..end].split('|').next().unwrap_or_default().trim();
        let target = target.split('#').next().unwrap_or_default().trim();
        let is_article = !target.is_empty()
            && !target.starts_with(':')
            && !["Wikipedia:", "File:", "Image:", "Category:", "Template:"]
                .iter()
                .any(|prefix| target.starts_with(prefix));
        if is_article {
            return Some(target.replace('_', " "));
        }
        rest = &after[end + 2..];
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub topic: TopicId,
    pub title: String,
    pub qid: Qid,
}

#[derive(Debug, Default)]
pub struct Dropped {
    pub unresolved: Vec<String>,
    pub no_german: usize,
    pub known: usize,
    pub duplicate: usize,
    pub same_file: Vec<String>,
}

#[must_use]
pub fn loose_titles(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| line.split_once(':'))
        .map(|(_, title)| {
            title
                .rsplit_once('|')
                .map_or(title, |(title, _)| title)
                .trim()
                .to_string()
        })
        .filter(|title| !title.is_empty())
        .collect()
}

fn fetch_page(client: &mut Client, page: &str) -> Result<String> {
    with_attempts(client, "vital-page", |client| {
        let text = client.get(
            "https://en.wikipedia.org/w/index.php",
            &[("title", page), ("action", "raw")],
        )?;
        if text.starts_with("#REDIRECT") || !text.contains("Vital article count") {
            return Err(Error::Response {
                url: page.to_string(),
                problem: "wikitext that is not a list of vital articles".to_string(),
            });
        }
        Ok(text)
    })
}

pub fn build(
    client: &mut Client,
    domain: &Domain,
    known_titles: &[String],
    known_items: &HashSet<Qid>,
) -> Result<(Vec<Entry>, Dropped)> {
    let mut pages: HashMap<&str, String> = HashMap::new();
    let mut candidates: Vec<(TopicId, String)> = Vec::new();
    let mut seen_titles = HashSet::new();
    for part in &PARTS {
        if !pages.contains_key(part.page) {
            let text = fetch_page(client, part.page)?;
            pages.insert(part.page, text);
        }
        let topic: TopicId = part.topic.parse().map_err(|invalid| Error::Index {
            problem: format!("{invalid}"),
        })?;
        if domain.topic(topic).is_none() {
            return Err(Error::Index {
                problem: format!("domain.toml does not declare the topic `{topic}`"),
            });
        }
        let titles = titles(&pages[part.page], part);
        eprintln!(
            "index part page=\"{}\" topic={topic} titles={}",
            part.page,
            titles.len()
        );
        for title in titles {
            if seen_titles.insert(title.clone()) {
                candidates.push((topic, title));
            }
        }
    }

    let mut dropped = Dropped::default();
    let known_refs: Vec<&str> = known_titles.iter().map(String::as_str).collect();
    let known = wikidata::by_en_titles(client, &known_refs)?;
    let mut known_qids: HashSet<Qid> = known.values().map(|item| item.qid).collect();
    known_qids.extend(known_items);
    let mut taken_slugs: HashSet<String> = known_titles.iter().map(|title| slug(title)).collect();
    taken_slugs.extend(known.values().map(|item| slug(&item.en)));

    let asked: Vec<&str> = candidates.iter().map(|(_, title)| title.as_str()).collect();
    let resolved = wikidata::by_en_titles(client, &asked)?;
    let mut taken_qids = HashSet::new();
    let mut entries = Vec::new();
    for (topic, title) in candidates {
        let Some(item) = resolved.get(&title) else {
            dropped.unresolved.push(title);
            continue;
        };
        if item.de.is_none() {
            dropped.no_german += 1;
        } else if known_qids.contains(&item.qid) {
            dropped.known += 1;
        } else if !taken_qids.insert(item.qid) {
            dropped.duplicate += 1;
        } else {
            entries.push(Entry {
                topic,
                title: item.en.clone(),
                qid: item.qid,
            });
        }
    }

    let order: HashMap<TopicId, usize> = domain
        .topics
        .iter()
        .enumerate()
        .map(|(idx, topic)| (topic.id, idx))
        .collect();
    entries.sort_by(|a, b| {
        order[&a.topic]
            .cmp(&order[&b.topic])
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.qid.cmp(&b.qid))
    });
    entries.retain(|entry| {
        let slug = slug(&entry.title);
        let keep = !slug.is_empty() && taken_slugs.insert(slug);
        if !keep {
            dropped
                .same_file
                .push(format!("{} | {}", entry.title, entry.qid));
        }
        keep
    });
    Ok((entries, dropped))
}

#[must_use]
pub fn render(entries: &[Entry]) -> String {
    let mut text = String::from(
        "# Candidates for the wikipedia domain from the lists of vital articles, one per line: `topic: English Wikipedia title | Wikidata id`.\n\
         # `corpus-fetch vital-index` writes this file, and leaves out every article of sources.txt.\n\
         # The German article comes through the language link of the English one.\n",
    );
    let mut last = None;
    for entry in entries {
        if last != Some(entry.topic) {
            text.push('\n');
            last = Some(entry.topic);
        }
        writeln!(text, "{}: {} | {}", entry.topic, entry.title, entry.qid)
            .expect("writing to a String cannot fail");
    }
    text
}

pub fn index(
    client: &mut Client,
    domain: &Domain,
    known_titles: &[String],
    known_items: &HashSet<Qid>,
    out: &Path,
) -> Result<(Vec<Entry>, Dropped)> {
    let (entries, dropped) = build(client, domain, known_titles, known_items)?;
    let text = render(&entries);
    let parsed = parse_sources(&text, domain)?;
    if parsed.len() != entries.len() {
        return Err(Error::Index {
            problem: format!("{} entries became {} sources", entries.len(), parsed.len()),
        });
    }
    if let Some(dir) = out.parent() {
        fs::create_dir_all(dir).map_err(|source| Error::Io {
            path: dir.to_path_buf(),
            source,
        })?;
    }
    store::write_atomic(out, text.as_bytes())?;
    Ok((entries, dropped))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "\
{{Vital article count|9}}
=Computing=
==Electronics ==
===Components ===
# {{Icon|C}} [[Resistor]]
===Digital logic ===
# {{Icon|C}} [[Logic gate]]
==Computing and information technology ==
===Basics ===
# {{Icon|B}} '''[[Computing]]''' ([[Wikipedia:Vital articles/Level 4|Level 4]])
## {{Icon|C}} [[Information_retrieval|retrieval]]
===Data storage and memory ===
# {{Icon|C}} [[Computer data storage#Primary|storage]]
==== File formats ====
# {{Icon|C}} [[PDF]]
==== Volatile memory ====
# {{Icon|C}} [[Random-access memory]]
===Computer software ===
# {{Icon|C}} [[Software]]
# {{Icon|C}} [[:Category:Software]]
==Media ==
# {{Icon|C}} [[Printing]]
";

    #[test]
    fn titles_follow_sections_include_and_exclude() {
        let computing = PARTS[6];
        assert_eq!(
            titles(PAGE, &computing),
            [
                "Computing",
                "Information retrieval",
                "Computer data storage",
                "Random-access memory"
            ]
        );
        assert_eq!(titles(PAGE, &PARTS[7]), ["Logic gate"]);
        let everything = Part {
            page: "",
            sections: &["Electronics", "Computing and information technology"],
            include: None,
            exclude: &[],
            topic: "computer-science",
        };
        assert_eq!(titles(PAGE, &everything).len(), 8);
    }

    #[test]
    fn first_link_skips_namespaces() {
        let cases = [
            ("# [[Wikipedia:X|Y]] [[Atom]]", Some("Atom")),
            ("# {{Icon|B}} '''''[[Science]]'''''", Some("Science")),
            ("# [[File:A.svg]] [[:Category:B]]", None),
            ("# [[Unclosed", None),
        ];
        for (line, title) in cases {
            assert_eq!(first_article_link(line).as_deref(), title, "{line}");
        }
    }

    #[test]
    fn loose_titles_read_batch_files_and_source_lists() {
        let text = "# Batch 1\nbiology: Archaea\n\nphysics: Black hole | Q589\nnot a line\n";
        assert_eq!(loose_titles(text), ["Archaea", "Black hole"]);
    }

    #[test]
    fn rendered_list_parses_against_the_wikipedia_domain() {
        let domain =
            crate::parse_domain(include_str!("../../../corpus/wikipedia/domain.toml")).unwrap();
        let entries = vec![
            Entry {
                topic: "physics".parse().unwrap(),
                title: "Atom".to_string(),
                qid: "Q9121".parse().unwrap(),
            },
            Entry {
                topic: "computer-science".parse().unwrap(),
                title: "Logic gate".to_string(),
                qid: "Q170451".parse().unwrap(),
            },
        ];
        let sources = parse_sources(&render(&entries), &domain).unwrap();
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[1].qid, Some("Q170451".parse().unwrap()));
    }
}
