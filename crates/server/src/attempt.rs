use core::time::Duration;

use api::{Category, Counts, NewAttempt, ParagraphIdx, PassageId, PlayerId, Revision};
use corpus::Article;
use typing::Score;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ValidAttempt {
    player: PlayerId,
    passage: PassageId,
    revision: Revision,
    typed: u32,
    errors: u32,
    elapsed_ms: i64,
    wpm: f64,
    accuracy: f64,
    completed: bool,
    start_paragraph: ParagraphIdx,
    end_paragraph: ParagraphIdx,
}

impl ValidAttempt {
    pub(crate) fn new(new: &NewAttempt, article: &Article) -> Result<Self, String> {
        let id = new.passage;
        let current = article.header.revision;
        if new.revision != current {
            return Err(format!(
                "revision {} of {id} is not the current revision {current}",
                new.revision
            ));
        }
        let (start, end) = (new.start_paragraph, new.end_paragraph);
        if end < start {
            return Err(format!(
                "end paragraph {end} precedes start paragraph {start}"
            ));
        }
        let passage = match id.category {
            Category::Marathon => article.marathon_from(start).ok_or_else(|| {
                format!(
                    "start paragraph {start} is past the {} paragraphs of {id}",
                    article.paragraph_count()
                )
            })?,
            Category::Short | Category::Medium | Category::Long => {
                if !new.completed {
                    return Err(format!(
                        "only a marathon records a stopped attempt, and {id} is not one"
                    ));
                }
                article
                    .passage(id.category)
                    .ok_or_else(|| format!("the article does not offer {id}"))?
            }
        };
        let first = passage.first_paragraph();
        if start != first {
            return Err(format!(
                "start paragraph {start} is not the first paragraph {first} of {id}"
            ));
        }
        let count = u32::try_from(passage.paragraph_starts().len()).unwrap_or(u32::MAX);
        let Some(last) = count
            .checked_sub(1)
            .and_then(|offset| first.get().checked_add(offset))
            .map(ParagraphIdx::from)
        else {
            return Err(format!("{id} holds no paragraph"));
        };
        if end > last {
            return Err(format!(
                "end paragraph {end} is past the last paragraph {last} of {id}"
            ));
        }
        let counts = new.counts;
        let typable = passage.typable_len();
        let typed = usize::try_from(counts.typed).unwrap_or(usize::MAX);
        if typed > typable {
            return Err(format!(
                "{typed} typed characters exceed the {typable} typable characters of {id}"
            ));
        }
        if new.completed && typed != typable {
            return Err(format!(
                "a completed attempt typed {typed} of the {typable} typable characters of {id}"
            ));
        }
        if new.completed && end != last {
            return Err(format!(
                "a completed attempt ends at paragraph {end} instead of the last paragraph {last} of {id}"
            ));
        }
        let elapsed_ms = i64::try_from(counts.elapsed.as_millis())
            .map_err(|_| format!("elapsed time {:?} is out of range", counts.elapsed))?;
        Ok(Self {
            player: new.player,
            passage: id,
            revision: current,
            typed: counts.typed,
            errors: counts.errors,
            elapsed_ms,
            wpm: counts.wpm(),
            accuracy: counts.accuracy(),
            completed: new.completed,
            start_paragraph: start,
            end_paragraph: end,
        })
    }

    pub(crate) const fn player(&self) -> PlayerId {
        self.player
    }

    pub(crate) const fn passage(&self) -> PassageId {
        self.passage
    }

    pub(crate) const fn revision(&self) -> Revision {
        self.revision
    }

    pub(crate) const fn typed(&self) -> u32 {
        self.typed
    }

    pub(crate) const fn errors(&self) -> u32 {
        self.errors
    }

    pub(crate) const fn elapsed_ms(&self) -> i64 {
        self.elapsed_ms
    }

    pub(crate) const fn wpm(&self) -> f64 {
        self.wpm
    }

    pub(crate) const fn accuracy(&self) -> f64 {
        self.accuracy
    }

    pub(crate) const fn completed(&self) -> bool {
        self.completed
    }

    pub(crate) const fn start_paragraph(&self) -> ParagraphIdx {
        self.start_paragraph
    }

    pub(crate) const fn end_paragraph(&self) -> ParagraphIdx {
        self.end_paragraph
    }

    pub(crate) fn score(&self) -> Score {
        Score::of(&Counts {
            typed: self.typed,
            errors: self.errors,
            elapsed: Duration::from_millis(self.elapsed_ms.unsigned_abs()),
        })
    }

    pub(crate) fn counts_for_best(&self) -> bool {
        self.completed && self.passage.category != Category::Marathon
    }
}
