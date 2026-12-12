//! The blocks of a passage as the typing view renders them.
//!
//! A `Passage` is one flat token list, so this module cuts it back into headings, skip blocks, and paragraphs.
//! A paragraph runs from its start in `Passage::paragraph_starts` through its break token, and the last paragraph through its last typable token or its last inline shown span, whichever comes later.
//! Every token belongs to exactly one block, and the paragraphs appear in token order.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ops::Range;

use corpus::{Passage, Style, Token};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Block {
    /// One shown token outside every paragraph: a heading or a skip block.
    Shown(usize),
    Paragraph(Range<usize>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Layout {
    blocks: Box<[Block]>,
    /// Per paragraph in token order: its first token and its block index.
    paragraphs: Box<[(usize, usize)]>,
}

impl Layout {
    pub(crate) fn new(passage: &Passage) -> Self {
        let tokens = passage.tokens();
        let starts = passage.paragraph_starts();
        let mut blocks = Vec::new();
        let mut paragraphs = Vec::with_capacity(starts.len());
        let mut pos = 0;
        for (i, &start) in starts.iter().enumerate() {
            blocks.extend((pos..start).map(Block::Shown));
            let end = match starts.get(i + 1) {
                Some(&next) => tokens
                    .get(start..next)
                    .and_then(|para| para.iter().position(is_break))
                    .map_or(next, |at| start + at + 1),
                None => tokens
                    .get(start..)
                    .and_then(|para| para.iter().rposition(is_inline))
                    .map_or(start + 1, |at| start + at + 1)
                    .min(tokens.len()),
            };
            paragraphs.push((start, blocks.len()));
            blocks.push(Block::Paragraph(start..end));
            pos = end;
        }
        blocks.extend((pos..tokens.len()).map(Block::Shown));
        Self {
            blocks: blocks.into(),
            paragraphs: paragraphs.into(),
        }
    }

    pub(crate) fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// The index of the paragraph block that holds `token`, if a paragraph holds it.
    pub(crate) fn block_of(&self, token: usize) -> Option<usize> {
        let at = self
            .paragraphs
            .partition_point(|&(start, _)| start <= token)
            .checked_sub(1)?;
        let &(_, block) = self.paragraphs.get(at)?;
        match self.blocks.get(block)? {
            Block::Paragraph(range) if range.contains(&token) => Some(block),
            Block::Paragraph(_) | Block::Shown(_) => None,
        }
    }

    /// The paragraph blocks after `from` and before `to`, where `to` of `None` means the end of the passage.
    pub(crate) fn passed(
        &self,
        from: Option<usize>,
        to: Option<usize>,
    ) -> impl Iterator<Item = usize> + use<'_> {
        let start = from.map_or(self.blocks.len(), |from| from + 1);
        let end = to.unwrap_or(self.blocks.len()).max(start);
        self.blocks
            .get(start..end)
            .unwrap_or_default()
            .iter()
            .enumerate()
            .filter(|(_, block)| matches!(block, Block::Paragraph(_)))
            .map(move |(offset, _)| start + offset)
    }

    /// The token range of the paragraph block `block`.
    pub(crate) fn range(&self, block: usize) -> Option<Range<usize>> {
        match self.blocks.get(block)? {
            Block::Paragraph(range) => Some(range.clone()),
            Block::Shown(_) => None,
        }
    }
}

fn is_break(token: &Token) -> bool {
    matches!(
        token,
        Token::Type {
            style: Style::Break,
            ..
        }
    )
}

fn is_inline(token: &Token) -> bool {
    matches!(
        token,
        Token::Type { .. }
            | Token::Show {
                style: Style::Shown,
                ..
            }
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use alloc::string::ToString;
    use alloc::vec;
    use corpus::{Article, Block as CBlock, Category, Header, HeadingLevel, Lang, Revision, Span};

    fn is_typable(token: &Token) -> bool {
        matches!(token, Token::Type { .. })
    }

    pub(crate) fn article(blocks: Vec<CBlock>) -> Article {
        Article {
            header: Header {
                title: "Test".to_string(),
                qid: "Q1".parse().unwrap(),
                lang: Lang::En,
                topic: "physics".parse().unwrap(),
                revision: Revision::from(1),
                url: "https://example.org".to_string(),
                license: corpus::CC_BY_SA_4_0.to_string(),
            },
            blocks,
        }
    }

    pub(crate) fn para(spans: &[Span]) -> CBlock {
        CBlock::Paragraph(spans.to_vec())
    }

    pub(crate) fn text(s: &str) -> Span {
        Span::Text(s.to_string())
    }

    pub(crate) fn heading(s: &str) -> CBlock {
        CBlock::Heading {
            level: HeadingLevel::Section,
            text: s.to_string(),
        }
    }

    /// Every token sits in exactly one block, in order, and `block_of` finds the paragraph of each typable token.
    fn check_partition(passage: &Passage) -> Layout {
        let layout = Layout::new(passage);
        let mut next = 0;
        for (idx, block) in layout.blocks().iter().enumerate() {
            match block {
                Block::Shown(t) => {
                    assert_eq!(*t, next);
                    assert!(matches!(passage.tokens()[*t], Token::Show { .. }));
                    next += 1;
                }
                Block::Paragraph(range) => {
                    assert_eq!(range.start, next);
                    assert!(range.end > range.start);
                    for t in range.clone() {
                        assert_eq!(layout.block_of(t), Some(idx));
                    }
                    next = range.end;
                }
            }
        }
        assert_eq!(next, passage.tokens().len());
        for (t, token) in passage.tokens().iter().enumerate() {
            if is_typable(token) {
                assert!(layout.block_of(t).is_some(), "token {t}");
            }
        }
        layout
    }

    #[test]
    fn blocks_partition_the_tokens() {
        let cases = [
            vec![para(&[text("ab")])],
            vec![
                heading("A"),
                para(&[text("ab"), Span::Shown("ω".to_string())]),
                CBlock::Skip("code".to_string()),
                heading("B"),
                para(&[Span::Shown("π".to_string()), Span::Math("x".to_string())]),
                para(&[text("c")]),
                CBlock::Skip("tail".to_string()),
                heading("C"),
            ],
            vec![para(&[text("a")]), para(&[Span::Shown("only".to_string())])],
            vec![heading("only a heading")],
        ];
        for blocks in cases {
            let passage = article(blocks).passage(Category::Marathon).unwrap();
            check_partition(&passage);
        }
    }

    #[test]
    fn passed_lists_the_paragraphs_between() {
        let passage = article(vec![
            para(&[text("a")]),
            heading("H"),
            para(&[text("b")]),
            CBlock::Skip("code".to_string()),
            para(&[text("c")]),
            para(&[text("d")]),
        ])
        .passage(Category::Marathon)
        .unwrap();
        let layout = check_partition(&passage);
        let passed = |from, to| layout.passed(from, to).collect::<Vec<_>>();
        assert_eq!(passed(Some(0), Some(2)), [] as [usize; 0]);
        assert_eq!(passed(Some(0), Some(4)), [2]);
        assert_eq!(passed(Some(0), Some(5)), [2, 4]);
        assert_eq!(passed(Some(2), None), [4, 5]);
        assert_eq!(passed(Some(5), None), [] as [usize; 0]);
        assert_eq!(passed(None, None), [] as [usize; 0]);
        assert_eq!(passed(Some(4), Some(2)), [] as [usize; 0]);
    }

    #[test]
    fn headings_and_skip_blocks_stand_alone() {
        let passage = article(vec![
            heading("A"),
            para(&[text("ab")]),
            CBlock::Skip("code".to_string()),
            para(&[text("c")]),
            heading("Z"),
        ])
        .passage(Category::Marathon)
        .unwrap();
        let layout = check_partition(&passage);
        assert_eq!(
            layout.blocks(),
            &[
                Block::Shown(0),
                Block::Paragraph(1..4),
                Block::Shown(4),
                Block::Paragraph(5..6),
                Block::Shown(6),
            ]
        );
    }

    #[test]
    fn a_trailing_inline_span_stays_in_its_paragraph() {
        let passage = article(vec![
            para(&[text("ab"), Span::Shown("β".to_string())]),
            CBlock::Skip("code".to_string()),
            heading("Z"),
        ])
        .passage(Category::Marathon)
        .unwrap();
        let layout = check_partition(&passage);
        assert_eq!(
            layout.blocks(),
            &[Block::Paragraph(0..3), Block::Shown(3), Block::Shown(4)]
        );
    }
}
