use alloc::collections::BTreeMap;

use api::{
    ArticleRow, Category, CategoryMark, Domain, DomainLibrary, Lang, Mark, PlayerId, Qid,
    TopicProgress,
};

use crate::CorpusIndex;
use crate::store::{PassageBest, Played};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Marks<'a> {
    pub(crate) mine: &'a [PassageBest],
    pub(crate) challenge: &'a [PassageBest],
    pub(crate) played: &'a [Played],
}

pub(crate) fn build(
    corpus: &CorpusIndex,
    domain: &Domain,
    lang: Option<Lang>,
    challenge: Option<PlayerId>,
    marks: Marks<'_>,
) -> DomainLibrary {
    let current = |best: &&PassageBest| {
        corpus
            .get(domain.id, best.qid, best.lang)
            .is_some_and(|entry| entry.header().revision == best.revision)
    };
    let index = |bests: &[PassageBest]| -> BTreeMap<(Qid, Lang, Category), Mark> {
        bests
            .iter()
            .filter(current)
            .map(|best| ((best.qid, best.lang, best.category), best.mark))
            .collect()
    };
    let mine = index(marks.mine);
    let theirs = index(marks.challenge);
    let played: BTreeMap<(Qid, Lang), i64> = marks
        .played
        .iter()
        .map(|played| ((played.qid, played.lang), played.last_ms))
        .collect();
    let mut articles: Vec<(usize, ArticleRow)> = corpus
        .entries_of(domain.id)
        .filter(|entry| lang.is_none_or(|lang| entry.header().lang == lang))
        .map(|entry| {
            let header = entry.header();
            let (qid, lang) = (header.qid, header.lang);
            let categories = entry
                .categories()
                .iter()
                .map(|&(category, len)| {
                    let key = (qid, lang, category);
                    let mark = CategoryMark {
                        mine: mine.get(&key).copied(),
                        challenge: theirs.get(&key).copied(),
                    };
                    (category, len, mark)
                })
                .collect();
            let rank = domain
                .topics
                .iter()
                .position(|topic| topic.id == header.topic)
                .unwrap_or(usize::MAX);
            let row = ArticleRow {
                qid,
                lang,
                topic: header.topic,
                title: header.title.clone(),
                categories,
                last_played_ms: played.get(&(qid, lang)).copied(),
            };
            (rank, row)
        })
        .collect();
    articles.sort_by(|(rank_a, a), (rank_b, b)| {
        (rank_a, a.lang, &a.title, a.qid).cmp(&(rank_b, b.lang, &b.title, b.qid))
    });
    let topics = domain
        .topics
        .iter()
        .map(|topic| {
            let (mut tried, mut total) = (0, 0);
            for (_, row) in articles.iter().filter(|(_, row)| row.topic == topic.id) {
                total += 1;
                if row.last_played_ms.is_some() {
                    tried += 1;
                }
            }
            TopicProgress {
                topic: topic.id,
                tried,
                total,
            }
        })
        .collect();
    DomainLibrary {
        domain: domain.id,
        challenge,
        topics,
        articles: articles.into_iter().map(|(_, row)| row).collect(),
    }
}
