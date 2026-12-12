//! The editor's own keys as pure edits of the source: Tab, Shift+Tab, and Enter.
//!
//! Positions are byte offsets on a char boundary; `utf16_to_byte` and `byte_to_utf16` convert from and to the textarea's UTF-16 offsets.

use alloc::string::String;
use core::ops::Range;

/// The indentation one Tab inserts and one Shift+Tab removes.
pub(crate) const INDENT: &str = "    ";

/// One replacement of the source, and the selection after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Edit {
    pub(crate) replace: Range<usize>,
    pub(crate) insert: String,
    pub(crate) select: Range<usize>,
}

impl Edit {
    #[cfg(test)]
    fn apply(&self, text: &str) -> String {
        let mut out = String::from(text);
        out.replace_range(self.replace.clone(), &self.insert);
        out
    }
}

fn line_start(text: &str, at: usize) -> usize {
    text.get(..at)
        .and_then(|before| before.rfind('\n'))
        .map_or(0, |nl| nl + 1)
}

fn line_end(text: &str, at: usize) -> usize {
    text.get(at..)
        .and_then(|after| after.find('\n'))
        .map_or(text.len(), |nl| at + nl)
}

/// The lines a selection touches, from the start of its first line to the end of its last; a selection that ends at the start of a line leaves that line out.
fn touched(text: &str, sel: &Range<usize>) -> Range<usize> {
    let last = if sel.end > sel.start && sel.end == line_start(text, sel.end) {
        sel.end - 1
    } else {
        sel.end
    };
    line_start(text, sel.start)..line_end(text, last.max(sel.start))
}

/// Tab: four spaces in place of the selection, or every touched line indented when the selection spans lines.
pub(crate) fn tab(text: &str, sel: Range<usize>) -> Edit {
    let spans_lines = text.get(sel.clone()).is_some_and(|s| s.contains('\n'));
    if !spans_lines {
        let caret = sel.start + INDENT.len();
        return Edit {
            replace: sel,
            insert: String::from(INDENT),
            select: caret..caret,
        };
    }
    let block = touched(text, &sel);
    let body = text.get(block.clone()).unwrap_or_default();
    let mut insert = String::with_capacity(body.len() + INDENT.len() * 8);
    let mut starts = alloc::vec::Vec::new();
    for (idx, line) in body.split('\n').enumerate() {
        if idx > 0 {
            insert.push('\n');
        }
        starts.push(block.start + insert.len() - INDENT.len() * idx);
        insert.push_str(INDENT);
        insert.push_str(line);
    }
    let shift = |pos: usize| pos + INDENT.len() * starts.iter().filter(|&&s| s < pos).count();
    Edit {
        select: shift(sel.start)..shift(sel.end),
        replace: block,
        insert,
    }
}

/// Shift+Tab: up to four leading spaces removed from every touched line, `None` when no line has one.
pub(crate) fn shift_tab(text: &str, sel: Range<usize>) -> Option<Edit> {
    let block = touched(text, &sel);
    let body = text.get(block.clone()).unwrap_or_default();
    let mut insert = String::with_capacity(body.len());
    // Each line's start in the old text and the spaces taken from it.
    let mut removed = alloc::vec::Vec::new();
    let mut at = block.start;
    for (idx, line) in body.split('\n').enumerate() {
        if idx > 0 {
            insert.push('\n');
        }
        let spaces = line
            .bytes()
            .take(INDENT.len())
            .take_while(|&b| b == b' ')
            .count();
        removed.push((at, spaces));
        insert.push_str(line.get(spaces..).unwrap_or_default());
        at += line.len() + 1;
    }
    if removed.iter().all(|&(_, n)| n == 0) {
        return None;
    }
    let map = |pos: usize| {
        let mut out = pos;
        for &(start, n) in &removed {
            if pos >= start {
                out -= n.min(pos - start);
            }
        }
        out
    };
    Some(Edit {
        select: map(sel.start)..map(sel.end),
        replace: block,
        insert,
    })
}

/// Enter: a newline and the current line's indentation up to the caret, in place of the selection.
pub(crate) fn enter(text: &str, sel: Range<usize>) -> Edit {
    let start = line_start(text, sel.start);
    let indent = text.get(start..sel.start).map_or(0, |head| {
        head.bytes()
            .take_while(|&b| b == b' ' || b == b'\t')
            .count()
    });
    let mut insert = String::with_capacity(1 + indent);
    insert.push('\n');
    insert.push_str(text.get(start..start + indent).unwrap_or_default());
    let caret = sel.start + insert.len();
    Edit {
        replace: sel,
        insert,
        select: caret..caret,
    }
}

/// The byte offset of the UTF-16 offset `at`, clamped to the text and rounded down to a char boundary.
pub(crate) fn utf16_to_byte(text: &str, at: u32) -> usize {
    let mut units = 0_u32;
    for (byte, ch) in text.char_indices() {
        let next = units + ch.len_utf16() as u32;
        if next > at {
            return byte;
        }
        units = next;
    }
    text.len()
}

/// The UTF-16 offset of the byte offset `at`.
pub(crate) fn byte_to_utf16(text: &str, at: usize) -> u32 {
    text.get(..at)
        .map_or(0, |head| head.chars().map(|c| c.len_utf16() as u32).sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` with `|` marking the caret, or `[` and `]` marking a selection, split into the plain text and the selection.
    fn parse(marked: &str) -> (String, Range<usize>) {
        let mut text = String::new();
        let (mut caret, mut open, mut close) = (None, None, None);
        for c in marked.chars() {
            match c {
                '|' => caret = Some(text.len()),
                '[' => open = Some(text.len()),
                ']' => close = Some(text.len()),
                _ => text.push(c),
            }
        }
        let sel = caret.map_or_else(|| open.unwrap()..close.unwrap(), |c| c..c);
        (text, sel)
    }

    fn show(text: &str, sel: &Range<usize>) -> String {
        let mut out = String::from(text);
        if sel.is_empty() {
            out.insert(sel.start, '|');
        } else {
            out.insert(sel.end, ']');
            out.insert(sel.start, '[');
        }
        out
    }

    fn run(f: impl Fn(&str, Range<usize>) -> Option<Edit>, before: &str) -> Option<String> {
        let (text, sel) = parse(before);
        f(&text, sel).map(|edit| show(&edit.apply(&text), &edit.select))
    }

    #[test]
    fn tab() {
        let rows = [
            ("|x", "    |x"),
            ("def f():\n|", "def f():\n    |"),
            ("a[bc]d", "a    |d"),
            ("[a\nb]", "[    a\n    b]"),
            ("x\n[a\nb\n]c", "x\n[    a\n    b\n]c"),
            ("  a[b\nc]d", "      a[b\n    c]d"),
            ("ä|ö", "ä    |ö"),
        ];
        for (before, after) in rows {
            assert_eq!(
                run(|t, s| Some(super::tab(t, s)), before).as_deref(),
                Some(after),
                "{before:?}"
            );
        }
    }

    #[test]
    fn shift_tab() {
        let rows = [
            ("    |x", Some("|x")),
            ("      x|", Some("  x|")),
            ("  |  x", Some("|x")),
            ("x|", None),
            ("\tx|", None),
            ("    [a\n  b\nc]", Some("[a\nb\nc]")),
            ("    a[a\n        b]", Some("a[a\n    b]")),
            ("x\n[    a\n]    b", Some("x\n[a\n]    b")),
            ("    ä|", Some("ä|")),
        ];
        for (before, after) in rows {
            assert_eq!(
                run(super::shift_tab, before).as_deref(),
                after,
                "{before:?}"
            );
        }
    }

    #[test]
    fn enter_keeps_indentation() {
        let rows = [
            ("x|", "x\n|"),
            ("    return x|", "    return x\n    |"),
            ("def f():|", "def f():\n|"),
            ("    if a:\n        b|", "    if a:\n        b\n        |"),
            ("  |  x", "  \n  |  x"),
            ("\tx|", "\tx\n\t|"),
            ("    a[bc]d", "    a\n    |d"),
        ];
        for (before, after) in rows {
            assert_eq!(
                run(|t, s| Some(super::enter(t, s)), before).as_deref(),
                Some(after),
                "{before:?}"
            );
        }
    }

    #[test]
    fn utf16_offsets_round_trip() {
        let text = "aä😀b";
        let pairs = [(0, 0), (1, 1), (3, 2), (7, 4), (8, 5)];
        for (byte, unit) in pairs {
            assert_eq!(byte_to_utf16(text, byte), unit);
            assert_eq!(utf16_to_byte(text, unit), byte);
        }
        assert_eq!(
            utf16_to_byte(text, 3),
            3,
            "inside a surrogate pair rounds down"
        );
        assert_eq!(utf16_to_byte(text, 99), text.len());
    }
}
