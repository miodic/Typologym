use core::num::NonZeroU32;

use corpus::{Domain, TopicId};

use crate::{Error, SourceProblem};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub topic: TopicId,
    pub title: String,
}

impl Source {
    #[must_use]
    pub fn slug(&self) -> String {
        slug(&self.title)
    }
}

pub fn parse_sources(src: &str, domain: &Domain) -> Result<Vec<Source>, Error> {
    let mut sources = Vec::new();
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
        let title = title.trim();
        if title.is_empty() {
            return Err(error(SourceProblem::Shape));
        }
        let topic = topic
            .trim()
            .parse::<TopicId>()
            .map_err(|invalid| error(SourceProblem::Topic(invalid)))?;
        if domain.topic(topic).is_none() {
            return Err(error(SourceProblem::UnknownTopic(topic)));
        }
        sources.push(Source {
            topic,
            title: title.to_string(),
        });
    }
    Ok(sources)
}

#[must_use]
pub fn slug(title: &str) -> String {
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
                Source {
                    topic: topic("biology"),
                    title: "Photosynthesis".to_string(),
                },
                Source {
                    topic: topic("physics"),
                    title: "Black hole".to_string(),
                },
                Source {
                    topic: topic("computer-science"),
                    title: "Turing machine".to_string(),
                },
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
