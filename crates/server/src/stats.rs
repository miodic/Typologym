use alloc::collections::{BTreeMap, BTreeSet};

use api::{
    Attempt, Best, Category, Collected, DomainId, Lang, PassageId, Player, Qid, Resume, Stats,
};

use typing::Score;

use crate::CorpusIndex;
use crate::store::StoredAttempt;

pub(crate) fn build(player: &Player, attempts: &[StoredAttempt], corpus: &CorpusIndex) -> Stats {
    let title = |id: PassageId| {
        corpus
            .title(id.domain, id.qid, id.lang)
            .map_or_else(|| id.qid.to_string(), str::to_string)
    };
    let mut bests: BTreeMap<PassageId, (Score, f64, f64)> = BTreeMap::new();
    let mut longest: BTreeMap<(DomainId, Qid), Category> = BTreeMap::new();
    for attempt in attempts.iter().filter(|attempt| attempt.completed) {
        let id = attempt.passage;
        let current = corpus
            .get(id.domain, id.qid, id.lang)
            .is_some_and(|entry| entry.header().revision == attempt.revision);
        if current && id.category != Category::Marathon {
            let score = Score::of(&attempt.counts);
            let best = bests
                .entry(id)
                .or_insert((score, attempt.wpm, attempt.accuracy));
            if score > best.0 {
                *best = (score, attempt.wpm, attempt.accuracy);
            }
        }
        longest
            .entry((id.domain, id.qid))
            .and_modify(|category| *category = (*category).max(id.category))
            .or_insert(id.category);
    }
    let mut category_bests: BTreeMap<Category, f64> = BTreeMap::new();
    for (id, &(_, wpm, _)) in &bests {
        let best = category_bests.entry(id.category).or_insert(wpm);
        *best = best.max(wpm);
    }
    let collection = longest
        .into_iter()
        .filter_map(|((domain, qid), longest)| {
            let entry = corpus.get(domain, qid, player.lang).or_else(|| {
                Lang::ALL
                    .into_iter()
                    .find_map(|lang| corpus.get(domain, qid, lang))
            })?;
            let header = entry.header();
            Some(Collected {
                qid,
                topic: header.topic,
                title: header.title.clone(),
                longest,
            })
        })
        .collect();
    Stats {
        history: attempts
            .iter()
            .map(|attempt| Attempt {
                passage: attempt.passage,
                title: title(attempt.passage),
                counts: attempt.counts,
                wpm: attempt.wpm,
                accuracy: attempt.accuracy,
                completed: attempt.completed,
                start_paragraph: attempt.start_paragraph,
                end_paragraph: attempt.end_paragraph,
                ended_ms: attempt.ended_ms,
            })
            .collect(),
        bests: bests
            .into_iter()
            .map(|(passage, (_, wpm, accuracy))| Best {
                passage,
                title: title(passage),
                wpm,
                accuracy,
            })
            .collect(),
        category_bests: category_bests.into_iter().collect(),
        collection,
    }
}

pub(crate) fn resume(attempts: &[StoredAttempt], lang: Lang, corpus: &CorpusIndex) -> Vec<Resume> {
    let mut seen = BTreeSet::new();
    attempts
        .iter()
        .filter(|attempt| {
            attempt.passage.category == Category::Marathon && attempt.passage.lang == lang
        })
        .filter_map(|attempt| {
            let qid = attempt.passage.qid;
            let entry = corpus.get(attempt.passage.domain, qid, lang)?;
            if entry.header().revision != attempt.revision || !seen.insert(qid) {
                return None;
            }
            (!attempt.completed).then_some(Resume {
                qid,
                lang,
                from: attempt.end_paragraph,
                total: entry.paragraphs(),
            })
        })
        .collect()
}
