use core::num::NonZeroU32;
use std::collections::HashMap;

use corpus::{Domain, Qid, TopicId};

use crate::{Error, SourceProblem};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub topic: TopicId,
    pub title: String,
    pub qid: Option<Qid>,
    slug: String,
}

impl Source {
    #[cfg(test)]
    pub(crate) fn new(topic: TopicId, title: &str, qid: Option<Qid>) -> Self {
        Self {
            topic,
            title: title.to_string(),
            qid,
            slug: slug(title),
        }
    }

    #[must_use]
    pub fn slug(&self) -> &str {
        &self.slug
    }
}

pub fn parse_sources(src: &str, domain: &Domain) -> Result<Vec<Source>, Error> {
    let mut sources = Vec::new();
    let mut slugs: HashMap<String, NonZeroU32> = HashMap::new();
    for (line, number) in src.lines().zip(NonZeroU32::MIN..) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let error = |problem| Error::Source {
            line: number,
            problem,
        };
        let Some((topic, title)) = line.split_once(':') else {
            return Err(error(SourceProblem::Shape));
        };
        let mut fields = title.split('|').map(str::trim);
        let title = fields.next().unwrap_or_default();
        let qid = fields
            .next()
            .map(|qid| {
                qid.parse::<Qid>()
                    .map_err(|invalid| error(SourceProblem::Qid(invalid)))
            })
            .transpose()?;
        let file = fields.next();
        if title.is_empty() || fields.next().is_some() {
            return Err(error(SourceProblem::Shape));
        }
        let topic = topic
            .trim()
            .parse::<TopicId>()
            .map_err(|invalid| error(SourceProblem::Topic(invalid)))?;
        if domain.topic(topic).is_none() {
            return Err(error(SourceProblem::UnknownTopic(topic)));
        }
        let slug = match file {
            Some(file) if file.is_empty() || slug(file) != file => {
                return Err(error(SourceProblem::FileName(file.to_string())));
            }
            Some(file) => file.to_string(),
            None => slug(title),
        };
        if slug.is_empty() {
            return Err(error(SourceProblem::NoFileName));
        }
        if let Some(&first) = slugs.get(&slug) {
            return Err(error(SourceProblem::SameFile { first, slug }));
        }
        slugs.insert(slug.clone(), number);
        sources.push(Source {
            topic,
            title: title.to_string(),
            qid,
            slug,
        });
    }
    Ok(sources)
}

#[must_use]
pub(crate) fn slug(title: &str) -> String {
    title
        .chars()
        .filter_map(|ch| match ch.to_ascii_lowercase() {
            ' ' => Some('-'),
            ch @ ('a'..='z' | '0'..='9' | '-') => Some(ch),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"
id = "wikipedia"
license = "CC BY-SA 4.0"
license_url = "https://creativecommons.org/licenses/by-sa/4.0/"
name = { de = "Wikipedia", en = "Wikipedia" }
description = { de = "Artikel", en = "Articles" }

[[topics]]
id = "biology"
name = { de = "Biologie", en = "Biology" }

[[topics]]
id = "physics"
name = { de = "Physik", en = "Physics" }

[[topics]]
id = "computer-science"
name = { de = "Informatik", en = "Computer science" }
"#;

    fn domain() -> Domain {
        crate::parse_domain(MANIFEST).unwrap()
    }

    fn topic(id: &str) -> TopicId {
        id.parse().unwrap()
    }

    #[test]
    fn manifest() {
        let domain = domain();
        assert_eq!(domain.id.as_str(), "wikipedia");
        assert_eq!(domain.name.en, "Wikipedia");
        assert_eq!(
            domain.license_url,
            "https://creativecommons.org/licenses/by-sa/4.0/"
        );
        let topics: Vec<&str> = domain.topics.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(topics, ["biology", "physics", "computer-science"]);
        assert_eq!(domain.topic(topic("physics")).unwrap().name.de, "Physik");
        for bad in [
            MANIFEST.replace("id = \"biology\"", "id = \"Biology\""),
            MANIFEST.replace("license_url", "licence_url"),
            MANIFEST.replace("id = \"wikipedia\"", ""),
        ] {
            assert!(crate::parse_domain(&bad).is_err(), "{bad}");
        }
        let error = crate::parse_domain(&MANIFEST.replace("id = \"biology\"", "id = \"Biology\""))
            .unwrap_err()
            .to_string();
        assert!(error.contains("`Biology`"), "{error}");
    }

    #[test]
    fn parse() {
        let src = "# The articles.\n\nbiology: Photosynthesis\n  physics:   Black hole  \n\n# end\ncomputer-science: Turing machine\n";
        assert_eq!(
            parse_sources(src, &domain()).unwrap(),
            vec![
                Source::new(topic("biology"), "Photosynthesis", None),
                Source::new(topic("physics"), "Black hole", None),
                Source::new(topic("computer-science"), "Turing machine", None),
            ]
        );
        assert_eq!(parse_sources("", &domain()).unwrap(), vec![]);

        let cases = [
            ("biology: DNA\nastrology: Horoscope\n", 2, "unknown topic"),
            ("biology: DNA\nAstrology: Horoscope\n", 2, "topic"),
            ("chemistry: Water\n", 1, "unknown topic"),
            ("Photosynthesis\n", 1, "shape"),
            ("\n\nbiology:   \n", 3, "shape"),
            ("biology: DNA\n:\n", 2, "shape"),
            ("biology: DNA | Q\n", 1, "qid"),
            ("biology: DNA | 7430\n", 1, "qid"),
            ("biology: DNA | Q7430 | Q1\n", 1, "file name"),
            ("biology: DNA | Q7430 | dna 2\n", 1, "file name"),
            ("biology: DNA | Q7430 |  \n", 1, "file name"),
            ("biology: DNA | Q7430 | dna-2 | x\n", 1, "shape"),
            ("biology: DNA | Q1 | gene\nbiology: Gene\n", 2, "same file"),
            ("biology: | Q7430\n", 1, "shape"),
            ("biology: DNA\nphysics: Dna\n", 2, "same file"),
            ("biology: DNA\nbiology: DNA | Q7430\n", 2, "same file"),
            ("biology: \u{3b1}\u{3b2}\n", 1, "no file name"),
        ];
        for (src, line, kind) in cases {
            match parse_sources(src, &domain()) {
                Err(Error::Source {
                    line: found,
                    problem,
                }) => {
                    assert_eq!(found.get(), line, "{src:?}");
                    let found_kind = match problem {
                        SourceProblem::Shape => "shape",
                        SourceProblem::Topic(_) => "topic",
                        SourceProblem::UnknownTopic(_) => "unknown topic",
                        SourceProblem::Qid(_) => "qid",
                        SourceProblem::SameFile { .. } => "same file",
                        SourceProblem::NoFileName => "no file name",
                        SourceProblem::FileName(_) => "file name",
                    };
                    assert_eq!(found_kind, kind, "{src:?}");
                }
                other => panic!("{src:?} gave {other:?}"),
            }
        }
        let message = parse_sources("astrology: Horoscope", &domain())
            .unwrap_err()
            .to_string();
        assert!(message.contains("line 1"), "{message}");
        assert!(message.contains("astrology"), "{message}");
    }

    #[test]
    fn a_line_can_name_its_wikidata_item() {
        let src = "biology: DNA | Q7430\nphysics:Black hole|Q589\nbiology: Gene\n";
        let sources = parse_sources(src, &domain()).unwrap();
        let found: Vec<(&str, Option<String>)> = sources
            .iter()
            .map(|source| (source.title.as_str(), source.qid.map(|qid| qid.to_string())))
            .collect();
        assert_eq!(
            found,
            [
                ("DNA", Some("Q7430".to_string())),
                ("Black hole", Some("Q589".to_string())),
                ("Gene", None),
            ]
        );
        let message = parse_sources("biology: DNA\nbiology: dna | Q1\n", &domain())
            .unwrap_err()
            .to_string();
        assert!(message.contains("line 2"), "{message}");
        assert!(message.contains("line 1"), "{message}");
        assert!(message.contains("dna"), "{message}");
    }

    #[test]
    fn a_line_can_name_its_file() {
        let src = "biology: Georgia | Q1428 | georgia-q1428\nphysics: Georgia | Q230\nbiology: \u{3b1} | Q7 | q7\n";
        let sources = parse_sources(src, &domain()).unwrap();
        let files: Vec<&str> = sources.iter().map(Source::slug).collect();
        assert_eq!(files, ["georgia-q1428", "georgia", "q7"]);
        assert_eq!(sources[0].title, "Georgia");
        assert_eq!(sources[0].qid, Some("Q1428".parse().unwrap()));
        let message = parse_sources("biology: DNA | Q7430 | DNA\n", &domain())
            .unwrap_err()
            .to_string();
        assert!(message.contains("`DNA`"), "{message}");
    }

    #[test]
    fn slug() {
        let cases = [
            ("Photosynthesis", "photosynthesis"),
            ("DNA", "dna"),
            ("Black hole", "black-hole"),
            ("Pythagorean theorem", "pythagorean-theorem"),
            ("Evolution (biology)", "evolution-biology"),
            ("Gödel's theorem", "gdels-theorem"),
            ("A-B c2", "a-b-c2"),
        ];
        for (title, expected) in cases {
            assert_eq!(super::slug(title), expected, "{title}");
        }
    }
}
