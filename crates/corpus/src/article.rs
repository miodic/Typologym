use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use crate::{Lang, Qid, Revision, TopicId};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub title: String,
    pub qid: Qid,
    pub lang: Lang,
    pub topic: TopicId,
    pub revision: Revision,
    pub url: String,
    pub license: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HeadingLevel {
    Section,
    Subsection,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Span {
    Text(String),
    Math(String),
    Shown(String),
}

impl Span {
    fn same_kind(&self, other: &Self) -> bool {
        core::mem::discriminant(self) == core::mem::discriminant(other)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Block {
    Heading { level: HeadingLevel, text: String },
    Paragraph(Vec<Span>),
    Skip(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Article {
    pub header: Header,
    pub blocks: Vec<Block>,
}

pub(crate) const FENCE: &str = "~~~";

impl Article {
    #[must_use]
    pub fn canonical(&self) -> Self {
        let header = Header {
            title: one_line(&self.header.title),
            url: one_line(&self.header.url),
            license: one_line(&self.header.license),
            qid: self.header.qid,
            lang: self.header.lang,
            topic: self.header.topic,
            revision: self.header.revision,
        };
        let blocks = self.blocks.iter().filter_map(canonical_block).collect();
        Self { header, blocks }
    }
}

fn canonical_block(block: &Block) -> Option<Block> {
    match block {
        Block::Heading { level, text } => {
            let text = one_line(text);
            (!text.is_empty()).then_some(Block::Heading {
                level: *level,
                text,
            })
        }
        Block::Paragraph(spans) => {
            let mut out: Vec<Span> = Vec::with_capacity(spans.len());
            for span in spans.iter().filter_map(canonical_span) {
                match (out.last_mut(), span) {
                    (Some(Span::Text(last)), Span::Text(next))
                    | (Some(Span::Shown(last)), Span::Shown(next)) => last.push_str(&next),
                    // Why: a space keeps a command such as `\alpha` from running into the letters that follow it.
                    (Some(Span::Math(last)), Span::Math(next)) => {
                        last.push(' ');
                        last.push_str(&next);
                    }
                    (None | Some(Span::Text(_) | Span::Shown(_) | Span::Math(_)), span) => {
                        out.push(span);
                    }
                }
            }
            debug_assert!(out.windows(2).all(|w| !w[0].same_kind(&w[1])));
            (!out.is_empty()).then_some(Block::Paragraph(out))
        }
        Block::Skip(text) => {
            let mut out = String::with_capacity(text.len());
            for (i, line) in text.split('\n').enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                if line == FENCE {
                    out.push(' ');
                }
                out.push_str(line);
            }
            (!out.is_empty()).then_some(Block::Skip(out))
        }
    }
}

fn canonical_span(span: &Span) -> Option<Span> {
    let span = match span {
        Span::Text(text) => Span::Text(one_line(text)),
        Span::Shown(text) => Span::Shown(one_line(text)),
        Span::Math(latex) => Span::Math(canonical_math(latex)),
    };
    let (Span::Text(inner) | Span::Shown(inner) | Span::Math(inner)) = &span;
    (!inner.is_empty()).then_some(span)
}

fn canonical_math(latex: &str) -> String {
    let mut out = String::with_capacity(latex.len() + 1);
    let mut prev = None;
    for ch in latex.chars() {
        let ch = if ch == '\n' { ' ' } else { ch };
        if ch == '$' && prev != Some('\\') {
            out.push('\\');
        }
        out.push(ch);
        prev = Some(ch);
    }
    if out.ends_with('\\') {
        out.push(' ');
    }
    out
}

fn one_line(text: &str) -> String {
    text.replace('\n', " ")
}
