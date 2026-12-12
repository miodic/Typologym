use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ops::Range;

use serde::{Deserialize, Serialize};

use crate::{Article, Block, Category, HeadingLevel, ParagraphIdx, Span};

const SHORT_FLOOR: usize = 200;
const LONG_TARGET: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Style {
    Text,
    Math,
    Section,
    Subsection,
    Skipped,
    Break,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Token {
    Type { ch: char, style: Style },
    Show { text: String, style: Style },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passage {
    tokens: Vec<Token>,
    paragraph_starts: Vec<usize>,
    first_paragraph: ParagraphIdx,
}

impl Passage {
    #[must_use]
    pub fn tokens(&self) -> &[Token] {
        &self.tokens
    }

    #[must_use]
    pub fn paragraph_starts(&self) -> &[usize] {
        &self.paragraph_starts
    }

    #[must_use]
    pub const fn first_paragraph(&self) -> ParagraphIdx {
        self.first_paragraph
    }

    #[must_use]
    pub fn typable_len(&self) -> usize {
        self.tokens
            .iter()
            .filter(|token| matches!(token, Token::Type { .. }))
            .count()
    }
}

impl Article {
    pub fn categories(&self) -> impl Iterator<Item = Category> {
        Category::ALL
            .into_iter()
            .filter(|&category| self.range(category).is_some())
    }

    #[must_use]
    pub fn passage(&self, category: Category) -> Option<Passage> {
        let range = self.range(category)?;
        let first = paragraphs(self.blocks.get(..range.start)?);
        Some(build(self.blocks.get(range)?, ParagraphIdx::from(first)))
    }

    #[must_use]
    pub fn marathon_from(&self, paragraph: ParagraphIdx) -> Option<Passage> {
        let start = self
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| matches!(block, Block::Paragraph(_)))
            .nth(usize::try_from(paragraph.get()).ok()?)?
            .0;
        Some(build(self.blocks.get(start..)?, paragraph))
    }

    #[must_use]
    pub fn paragraph_count(&self) -> u32 {
        paragraphs(&self.blocks)
    }

    fn range(&self, category: Category) -> Option<Range<usize>> {
        let all = 0..self.blocks.len();
        let intro = 0..self
            .blocks
            .iter()
            .position(|block| matches!(block, Block::Heading { .. }))
            .unwrap_or(self.blocks.len());
        let short = || {
            let first = self
                .blocks
                .get(intro.clone())?
                .iter()
                .position(|block| matches!(block, Block::Paragraph(_)))?;
            let range = first..first + 1;
            (self.measure(range.clone()).typable >= SHORT_FLOOR).then_some(range)
        };
        match category {
            Category::Short => short(),
            Category::Medium => {
                let medium = self.measure(intro.clone());
                let equals_short = short().is_some_and(|short| self.measure(short) == medium);
                (medium.typable > 0 && !equals_short).then_some(intro)
            }
            Category::Long => {
                let medium = self.measure(intro.clone());
                if medium.typable > LONG_TARGET {
                    return None;
                }
                let section_ends = self
                    .blocks
                    .iter()
                    .enumerate()
                    .skip(intro.end + 1)
                    .filter(|(_, block)| {
                        matches!(
                            block,
                            Block::Heading {
                                level: HeadingLevel::Section,
                                ..
                            }
                        )
                    })
                    .map(|(idx, _)| idx)
                    .chain(core::iter::once(all.end));
                let long = section_ends
                    .map(|end| 0..end)
                    .find(|range| self.measure(range.clone()).typable > LONG_TARGET)?;
                let measured = self.measure(long.clone());
                (measured != medium && measured != self.measure(all)).then_some(long)
            }
            Category::Marathon => Some(all),
        }
    }

    fn measure(&self, range: Range<usize>) -> Measure {
        let mut measure = Measure::default();
        if let Some(blocks) = self.blocks.get(range) {
            walk(blocks, |piece| match piece {
                Piece::Type(..) => {
                    measure.tokens += 1;
                    measure.typable += 1;
                }
                Piece::Show(..) => measure.tokens += 1,
                Piece::ParagraphStart => {}
            });
        }
        measure
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Measure {
    tokens: usize,
    typable: usize,
}

enum Piece<'a> {
    Type(char, Style),
    Show(&'a str, Style),
    ParagraphStart,
}

fn paragraphs(blocks: &[Block]) -> u32 {
    let count = blocks
        .iter()
        .filter(|block| matches!(block, Block::Paragraph(_)))
        .count();
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn walk<'a>(blocks: &'a [Block], mut emit: impl FnMut(Piece<'a>)) {
    let last_paragraph = blocks
        .iter()
        .rposition(|block| matches!(block, Block::Paragraph(_)));
    for (idx, block) in blocks.iter().enumerate() {
        match block {
            Block::Heading { level, text } => {
                let style = match level {
                    HeadingLevel::Section => Style::Section,
                    HeadingLevel::Subsection => Style::Subsection,
                };
                emit(Piece::Show(text, style));
            }
            Block::Skip(text) => emit(Piece::Show(text, Style::Skipped)),
            Block::Paragraph(spans) => {
                emit(Piece::ParagraphStart);
                for span in spans {
                    match span {
                        Span::Text(text) => text
                            .chars()
                            .for_each(|ch| emit(Piece::Type(ch, Style::Text))),
                        Span::Math(latex) => latex
                            .chars()
                            .for_each(|ch| emit(Piece::Type(ch, Style::Math))),
                        Span::Shown(text) => emit(Piece::Show(text, Style::Skipped)),
                    }
                }
                if Some(idx) != last_paragraph {
                    emit(Piece::Type('\n', Style::Break));
                }
            }
        }
    }
}

fn build(blocks: &[Block], first_paragraph: ParagraphIdx) -> Passage {
    let mut tokens = Vec::new();
    let mut paragraph_starts = Vec::new();
    walk(blocks, |piece| match piece {
        Piece::Type(ch, style) => tokens.push(Token::Type { ch, style }),
        Piece::Show(text, style) => tokens.push(Token::Show {
            text: text.to_string(),
            style,
        }),
        Piece::ParagraphStart => paragraph_starts.push(tokens.len()),
    });
    Passage {
        tokens,
        paragraph_starts,
        first_paragraph,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Header, Lang, Revision, Topic};
    use alloc::vec;

    fn article(blocks: Vec<Block>) -> Article {
        Article {
            header: Header {
                title: "Test".to_string(),
                qid: "Q1".parse().unwrap(),
                lang: Lang::En,
                topic: Topic::Physics,
                revision: Revision::from(7),
                url: "https://example.org".to_string(),
                license: "CC BY-SA 4.0".to_string(),
            },
            blocks,
        }
    }

    fn para(len: usize) -> Block {
        Block::Paragraph(vec![Span::Text("a".repeat(len))])
    }

    fn section(text: &str) -> Block {
        Block::Heading {
            level: HeadingLevel::Section,
            text: text.to_string(),
        }
    }

    fn subsection(text: &str) -> Block {
        Block::Heading {
            level: HeadingLevel::Subsection,
            text: text.to_string(),
        }
    }

    fn categories(article: &Article) -> Vec<Category> {
        let offered: Vec<_> = article.categories().collect();
        for category in Category::ALL {
            assert_eq!(
                offered.contains(&category),
                article.passage(category).is_some(),
                "{category}"
            );
        }
        offered
    }

    #[test]
    fn short_floor() {
        let below = article(vec![para(199), para(500)]);
        assert_eq!(below.passage(Category::Short), None);
        let math = article(vec![
            Block::Paragraph(vec![
                Span::Text("a".repeat(150)),
                Span::Math("b".repeat(49)),
                Span::Shown("c".repeat(10)),
            ]),
            para(500),
        ]);
        assert_eq!(math.passage(Category::Short), None);
        let at = article(vec![para(200), para(500)]);
        let short = at.passage(Category::Short).unwrap();
        assert_eq!(short.typable_len(), 200);
        assert_eq!(short.first_paragraph(), ParagraphIdx::from(0));
        let after_skip = article(vec![Block::Skip("code".to_string()), para(300)]);
        let short = after_skip.passage(Category::Short).unwrap();
        assert!(matches!(
            short.tokens().first(),
            Some(Token::Type { ch: 'a', .. })
        ));
    }

    #[test]
    fn categories_dedup() {
        use Category::{Long, Marathon, Medium, Short};
        let cases = [
            (article(vec![]), vec![Marathon]),
            (article(vec![para(300)]), vec![Short, Marathon]),
            (article(vec![para(100)]), vec![Medium, Marathon]),
            (
                article(vec![para(300), para(10)]),
                vec![Short, Medium, Marathon],
            ),
            (
                article(vec![para(300), section("A"), para(500)]),
                vec![Short, Marathon],
            ),
            (
                article(vec![para(10_001), section("A"), para(500)]),
                vec![Short, Marathon],
            ),
            (
                article(vec![para(300), para(10_001), section("A"), para(500)]),
                vec![Short, Medium, Marathon],
            ),
            (
                article(vec![
                    para(300),
                    section("A"),
                    para(10_000),
                    section("B"),
                    para(5),
                ]),
                vec![Short, Long, Marathon],
            ),
            (
                article(vec![
                    para(300),
                    para(20),
                    section("A"),
                    para(10_000),
                    section("B"),
                    para(5),
                ]),
                vec![Short, Medium, Long, Marathon],
            ),
            (
                article(vec![
                    para(300),
                    section("A"),
                    para(5),
                    section("B"),
                    para(10_000),
                ]),
                vec![Short, Marathon],
            ),
        ];
        for (article, expected) in cases {
            assert_eq!(categories(&article), expected, "{:?}", article.blocks.len());
        }
    }

    #[test]
    fn long_threshold() {
        let blocks = vec![
            para(1_000),
            section("A"),
            para(4_000),
            subsection("A.1"),
            para(4_998),
            section("B"),
            para(1),
            section("C"),
            para(10),
            section("D"),
            para(10),
        ];
        let article = article(blocks.clone());
        let long = article.passage(Category::Long).unwrap();
        let through_b = build(&blocks[..7], ParagraphIdx::from(0));
        assert_eq!(through_b.typable_len(), 10_002);
        assert_eq!(
            build(&blocks[..5], ParagraphIdx::from(0)).typable_len(),
            10_000
        );
        assert_eq!(long, through_b);
        assert!(matches!(
            long.tokens().last(),
            Some(Token::Type { ch: 'a', .. })
        ));
    }

    #[test]
    fn marathon_from() {
        let article = article(vec![
            para(3),
            section("A"),
            para(2),
            Block::Skip("x".to_string()),
            Block::Paragraph(vec![
                Span::Shown("ω".to_string()),
                Span::Text("bc".to_string()),
            ]),
            subsection("A.1"),
            para(4),
        ]);
        assert_eq!(article.paragraph_count(), 4);
        let full = article.passage(Category::Marathon).unwrap();
        assert_eq!(full.paragraph_starts(), &[0, 5, 9, 14]);
        let from = article.marathon_from(ParagraphIdx::from(2)).unwrap();
        assert_eq!(from.first_paragraph(), ParagraphIdx::from(2));
        assert_eq!(from.tokens(), &full.tokens()[9..]);
        assert_eq!(from.paragraph_starts(), &[0, 5]);
        let last = article.marathon_from(ParagraphIdx::from(3)).unwrap();
        assert_eq!(last.paragraph_starts(), &[0]);
        assert_eq!(last.typable_len(), 4);
        assert_eq!(article.marathon_from(ParagraphIdx::from(4)), None);
    }

    #[test]
    fn breaks_and_headings() {
        let article = article(vec![
            Block::Paragraph(vec![
                Span::Text("ab".to_string()),
                Span::Math("x".to_string()),
            ]),
            section("S"),
            subsection("T"),
            Block::Skip("code".to_string()),
            Block::Paragraph(vec![
                Span::Shown("ω".to_string()),
                Span::Text("c".to_string()),
            ]),
            section("U"),
        ]);
        let passage = article.passage(Category::Marathon).unwrap();
        let typed = |ch, style| Token::Type { ch, style };
        let show = |text: &str, style| Token::Show {
            text: text.to_string(),
            style,
        };
        assert_eq!(
            passage.tokens(),
            &[
                typed('a', Style::Text),
                typed('b', Style::Text),
                typed('x', Style::Math),
                typed('\n', Style::Break),
                show("S", Style::Section),
                show("T", Style::Subsection),
                show("code", Style::Skipped),
                show("ω", Style::Skipped),
                typed('c', Style::Text),
                show("U", Style::Section),
            ]
        );
        assert_eq!(passage.paragraph_starts(), &[0, 7]);
        assert_eq!(passage.typable_len(), 5);
    }
}
