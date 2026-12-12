use core::num::NonZeroU32;

use corpus::Topic;

use crate::{Error, SourceProblem};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub topic: Topic,
    pub title: String,
}

impl Source {
    #[must_use]
    pub fn slug(&self) -> String {
        slug(&self.title)
    }
}

pub fn parse_sources(src: &str) -> Result<Vec<Source>, Error> {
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
            .parse::<Topic>()
            .map_err(|invalid| error(SourceProblem::Topic(invalid)))?;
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

    #[test]
    fn parse() {
        let src = "# The articles.\n\nbiology: Photosynthesis\n  physics:   Black hole  \n\n# end\ncomputer-science: Turing machine\n";
        assert_eq!(
            parse_sources(src).unwrap(),
            vec![
                Source {
                    topic: Topic::Biology,
                    title: "Photosynthesis".to_string(),
                },
                Source {
                    topic: Topic::Physics,
                    title: "Black hole".to_string(),
                },
                Source {
                    topic: Topic::ComputerScience,
                    title: "Turing machine".to_string(),
                },
            ]
        );
        assert_eq!(parse_sources("").unwrap(), vec![]);

        let cases = [
            ("biology: DNA\nastrology: Horoscope\n", 2, "topic"),
            ("Photosynthesis\n", 1, "shape"),
            ("\n\nbiology:   \n", 3, "shape"),
            ("biology: DNA\n:\n", 2, "shape"),
        ];
        for (src, line, kind) in cases {
            match parse_sources(src) {
                Err(Error::Source {
                    line: found,
                    problem,
                }) => {
                    assert_eq!(found.get(), line, "{src:?}");
                    let found_kind = match problem {
                        SourceProblem::Shape => "shape",
                        SourceProblem::Topic(_) => "topic",
                    };
                    assert_eq!(found_kind, kind, "{src:?}");
                }
                other => panic!("{src:?} gave {other:?}"),
            }
        }
        let message = parse_sources("astrology: Horoscope")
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
