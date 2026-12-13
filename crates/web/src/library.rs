//! The library of one text domain: a domain switcher, the domain's topics with "tried / total", and the articles of one topic as rows of chips.
//!
//! A chip shows the player's best and their challenge's best on that passage; a marathon chip shows neither.
//! A search over the titles reaches every topic of the domain, and the domain, the topic, and the sort order persist per browser.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::Reverse;

use api::{
    ArticleRow, CategoryMark, DomainId, DomainLibrary, PassageId, Resume, TopicId, TopicInfo,
    TopicProgress,
};
use corpus::{Category, Lang, Qid};
use leptos::either::{Either, EitherOf5};
use leptos::prelude::*;

use crate::app::{Ctx, Screen, category_name};
use crate::client;
use crate::figures::{self, DEFAULT_WPM};
use crate::i18n::{self, Msg};
use crate::players::muted;
use crate::prefs;

/// The WPM a time estimate assumes: the best of `wpms`, or `DEFAULT_WPM`.
pub(crate) fn estimate_wpm(wpms: impl IntoIterator<Item = f64>) -> f64 {
    wpms.into_iter()
        .filter(|wpm| wpm.is_finite() && *wpm >= 1.0)
        .fold(None, |best: Option<f64>, wpm| {
            Some(best.map_or(wpm, |b| b.max(wpm)))
        })
        .unwrap_or(DEFAULT_WPM)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sort {
    Alphabetical,
    /// The most recently played first, then the untried ones alphabetically.
    Recent,
    /// The untried ones first, each group alphabetically.
    Untried,
}

impl Sort {
    const ALL: [Self; 3] = [Self::Alphabetical, Self::Recent, Self::Untried];

    const fn key(self) -> &'static str {
        match self {
            Self::Alphabetical => "alpha",
            Self::Recent => "recent",
            Self::Untried => "untried",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|sort| sort.key() == key)
    }

    const fn label(self) -> Msg {
        match self {
            Self::Alphabetical => Msg::SortAlpha,
            Self::Recent => Msg::SortRecent,
            Self::Untried => Msg::SortUntried,
        }
    }
}

/// `s` in lowercase with the accents of Latin letters removed, so `Über` and `uber` compare equal and sort beside `U`.
pub(crate) fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars().flat_map(char::to_lowercase) {
        match base(ch) {
            Some(base) => out.push_str(base),
            None if ('\u{300}'..='\u{36f}').contains(&ch) => {}
            None => out.push(ch),
        }
    }
    out
}

const fn base(ch: char) -> Option<&'static str> {
    Some(match ch {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'ǎ' | 'ǟ' | 'ǡ' | 'ǻ' | 'ȁ' | 'ȃ'
        | 'ȧ' => "a",
        'ƀ' => "b",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' | 'ƈ' | 'ȼ' => "c",
        'ð' | 'ď' | 'đ' | 'ƌ' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' | 'ȅ' | 'ȇ' | 'ȩ' | 'ɇ' => {
            "e"
        }
        'ƒ' => "f",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' | 'ǥ' | 'ǧ' | 'ǵ' => "g",
        'ĥ' | 'ħ' | 'ȟ' => "h",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' | 'ǐ' | 'ȉ' | 'ȋ' => "i",
        'ĵ' | 'ǰ' | 'ȷ' | 'ɉ' => "j",
        'ķ' | 'ĸ' | 'ƙ' | 'ǩ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' | 'ƚ' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' | 'ŉ' | 'ŋ' | 'ǹ' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ơ' | 'ǒ' | 'ǫ' | 'ǭ' | 'ǿ' | 'ȍ'
        | 'ȏ' | 'ȫ' | 'ȭ' | 'ȯ' | 'ȱ' => "o",
        'ƥ' => "p",
        'ŕ' | 'ŗ' | 'ř' | 'ȑ' | 'ȓ' | 'ɍ' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ſ' | 'ș' => "s",
        'ţ' | 'ť' | 'ŧ' | 'ƫ' | 'ƭ' | 'ț' => "t",
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ư' | 'ǔ' | 'ǖ' | 'ǘ' | 'ǚ'
        | 'ǜ' | 'ȕ' | 'ȗ' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' | 'ƴ' | 'ȳ' | 'ɏ' => "y",
        'ź' | 'ż' | 'ž' | 'ƶ' => "z",
        'ß' => "ss",
        'æ' | 'ǣ' | 'ǽ' => "ae",
        'œ' => "oe",
        'ĳ' => "ij",
        'ǆ' | 'ǳ' => "dz",
        'ǉ' => "lj",
        'ǌ' => "nj",
        'þ' => "th",
        _ => return None,
    })
}

/// The rows the library shows, as indices into `rows`, in `sort` order.
///
/// An empty `query` shows the rows of `topic`.
/// Any other query shows every row whose folded title contains each of its words, whatever its topic.
pub(crate) fn arrange(
    rows: &[ArticleRow],
    topic: Option<TopicId>,
    query: &str,
    sort: Sort,
) -> Vec<usize> {
    let words: Vec<String> = fold(query).split_whitespace().map(String::from).collect();
    let mut shown: Vec<(usize, String)> = rows
        .iter()
        .enumerate()
        .filter_map(|(idx, row)| {
            let title = fold(&row.title);
            let keep = if words.is_empty() {
                topic == Some(row.topic)
            } else {
                words.iter().all(|word| title.contains(word.as_str()))
            };
            keep.then_some((idx, title))
        })
        .collect();
    let row = |idx: usize| rows.get(idx);
    let played = |idx: usize| row(idx).and_then(|row| row.last_played_ms);
    let qid = |idx: usize| row(idx).map(|row| row.qid);
    match sort {
        Sort::Alphabetical => shown.sort_by(|(a, ta), (b, tb)| (ta, qid(*a)).cmp(&(tb, qid(*b)))),
        Sort::Recent => shown.sort_by(|(a, ta), (b, tb)| {
            (Reverse(played(*a)), ta, qid(*a)).cmp(&(Reverse(played(*b)), tb, qid(*b)))
        }),
        Sort::Untried => shown.sort_by(|(a, ta), (b, tb)| {
            (played(*a).is_some(), ta, qid(*a)).cmp(&(played(*b).is_some(), tb, qid(*b)))
        }),
    }
    shown.into_iter().map(|(idx, _)| idx).collect()
}

/// The progress of a topic: `3 / 12`.
pub(crate) fn progress(topic: &TopicProgress, lang: Lang) -> String {
    alloc::format!(
        "{}\u{a0}/ {}",
        figures::thousands(u64::from(topic.tried), lang),
        figures::thousands(u64::from(topic.total), lang)
    )
}

/// The topic the library shows: `wanted` when the domain offers it in this language, else the first topic that has articles.
fn current_topic(library: &DomainLibrary, wanted: Option<(DomainId, TopicId)>) -> Option<TopicId> {
    let offered = |topic: TopicId| {
        library
            .topics
            .iter()
            .any(|p| p.topic == topic && p.total > 0)
    };
    wanted
        .filter(|&(domain, topic)| domain == library.domain && offered(topic))
        .map(|(_, topic)| topic)
        .or_else(|| library.topics.iter().find(|p| p.total > 0).map(|p| p.topic))
}

fn stored_topic() -> Option<(DomainId, TopicId)> {
    let stored = prefs::load(prefs::TOPIC)?;
    let (domain, topic) = stored.split_once('/')?;
    Some((domain.parse().ok()?, topic.parse().ok()?))
}

type Loaded = Option<Result<Option<DomainLibrary>, client::Failure>>;

const ROW_CAP: usize = 200;

const fn visible(len: usize, expanded: bool) -> usize {
    if expanded || len < ROW_CAP {
        len
    } else {
        ROW_CAP
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shelf {
    Loading,
    Failed(client::Failure),
    NoTexts,
    NoMatches,
    Rows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct RowKey {
    epoch: u64,
    qid: Qid,
    lang: Lang,
    searching: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct ShownRow {
    key: RowKey,
    domain: DomainId,
    row: ArticleRow,
    resume: Option<Resume>,
    topic: Option<TopicInfo>,
    target_name: Option<String>,
    wpm: f64,
}

pub(crate) fn screen(ctx: Ctx) -> impl IntoView {
    let domains = LocalResource::new(client::domains);
    let chosen = RwSignal::new(prefs::load(prefs::DOMAIN).and_then(|s| s.parse::<DomainId>().ok()));
    let domain = Memo::new(move |_| {
        let chosen = chosen.get();
        domains.with(|loaded| match loaded {
            Some(Ok(list)) => list
                .iter()
                .find(|d| Some(d.id) == chosen)
                .or_else(|| list.first())
                .map(|d| d.id),
            None | Some(Err(_)) => None,
        })
    });
    let topic_names = Memo::new(move |_| {
        let id = domain.get();
        domains.with(|loaded| match loaded {
            Some(Ok(list)) => list
                .iter()
                .find(|d| Some(d.id) == id)
                .map(|d| d.topics.clone())
                .unwrap_or_default(),
            None | Some(Err(_)) => Vec::new(),
        })
    });
    let player = Memo::new(move |_| ctx.player.with(|p| p.as_ref().map(|p| p.id)));
    let challenge = Memo::new(move |_| ctx.player.with(|p| p.as_ref().and_then(|p| p.challenge)));
    let library = LocalResource::new(move || {
        let domain = domain.get();
        let player = player.get();
        let lang = ctx.lang.get();
        async move {
            match domain {
                Some(domain) => client::library(domain, player, lang).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let resume = LocalResource::new(move || {
        let domain = domain.get();
        let player = player.get();
        let lang = ctx.lang.get();
        async move {
            match (player, domain) {
                (Some(player), Some(domain)) => client::resume(player, domain, lang).await,
                (None, _) | (_, None) => Ok(Vec::new()),
            }
        }
    });
    let challenger = LocalResource::new(move || {
        let challenge = challenge.get();
        async move {
            let id = challenge?;
            let players = client::players().await.ok()?;
            let player = players.into_iter().find(|p| p.id == id)?;
            Some(String::from(player.name.as_str()))
        }
    });
    let challenger = Memo::new(move |_| challenger.get().flatten());

    let picked = RwSignal::new(stored_topic());
    let topic = Memo::new(move |_| {
        let wanted = picked.get();
        library.with(|loaded: &Loaded| match loaded {
            Some(Ok(Some(library))) => current_topic(library, wanted),
            None | Some(Ok(None) | Err(_)) => None,
        })
    });
    let sort = RwSignal::new(
        prefs::load(prefs::SORT)
            .and_then(|key| Sort::from_key(&key))
            .unwrap_or(Sort::Alphabetical),
    );
    let query = RwSignal::new(String::new());
    let expanded = RwSignal::new(false);

    let pick_domain = move |id: DomainId| {
        prefs::save(prefs::DOMAIN, id.as_str());
        chosen.set(Some(id));
        query.set(String::new());
        expanded.set(false);
    };
    let pick_topic = move |topic: TopicId| {
        if let Some(domain) = domain.get_untracked() {
            prefs::save(prefs::TOPIC, &alloc::format!("{domain}/{topic}"));
            picked.set(Some((domain, topic)));
        }
        query.set(String::new());
        expanded.set(false);
    };
    let pick_sort = move |order: Sort| {
        prefs::save(prefs::SORT, order.key());
        sort.set(order);
    };

    let switcher = move || {
        domains.with(|loaded| match loaded {
            Some(Ok(list)) => {
                let buttons = list
                    .iter()
                    .map(|d| {
                        let id = d.id;
                        let name = d.name.clone();
                        view! {
                            <button
                                class="segment"
                                aria-pressed=move || (domain.get() == Some(id)).to_string()
                                on:click=move |_| pick_domain(id)
                            >
                                {move || String::from(i18n::localized(ctx.lang.get(), &name))}
                            </button>
                        }
                    })
                    .collect_view();
                Either::Left(view! {
                    <div class="segmented domains" role="group" aria-label=move || ctx.text(Msg::Domain)>{buttons}</div>
                })
            }
            None | Some(Err(_)) => Either::Right(()),
        })
    };
    let description = move || {
        let id = domain.get();
        let lang = ctx.lang.get();
        domains.with(|loaded| match loaded {
            Some(Ok(list)) => list
                .iter()
                .find(|d| Some(d.id) == id)
                .map(|d| String::from(i18n::localized(lang, &d.description))),
            None | Some(Err(_)) => None,
        })
    };

    let sort_buttons = Sort::ALL
        .into_iter()
        .map(|order| {
            view! {
                <button
                    class="segment"
                    aria-pressed=move || (sort.get() == order).to_string()
                    on:click=move |_| pick_sort(order)
                >
                    {move || ctx.text(order.label())}
                </button>
            }
        })
        .collect_view();

    let legend = move || {
        challenger.get().map(|name| {
            view! {
                <p class="legend">
                    <span class="legend-item mine">{move || ctx.text(Msg::YourBest)}</span>
                    <span class="legend-item target">{move || i18n::target_of(ctx.lang.get(), &name)}</span>
                </p>
            }
        })
    };

    let topics_pane = move || {
        let lang = ctx.lang.get();
        let current = topic.get();
        let searching = query.with(|q| !q.trim().is_empty());
        let names = topic_names.get();
        library.with(|loaded: &Loaded| {
            let Some(Ok(Some(library))) = loaded else {
                return Vec::new();
            };
            library
                .topics
                .iter()
                .filter(|p| p.total > 0)
                .map(|p| {
                    let id = p.topic;
                    let name = names
                        .iter()
                        .find(|t| t.id == id)
                        .map_or_else(|| String::from(id.as_str()), |t| String::from(i18n::localized(lang, &t.name)));
                    let count = progress(p, lang);
                    let selected = !searching && current == Some(id);
                    view! {
                        <button class="topic-link" aria-current=selected.then_some("true") on:click=move |_| pick_topic(id)>
                            <span class="topic-name">{name}</span>
                            <span class="topic-count">{count}</span>
                        </button>
                    }
                })
                .collect::<Vec<_>>()
        })
    };

    let arranged = Memo::new(move |_| {
        let current = topic.get();
        let order = sort.get();
        query.with(|text| {
            library.with(|loaded: &Loaded| match loaded {
                Some(Ok(Some(library))) => arrange(&library.articles, current, text, order),
                None | Some(Ok(None) | Err(_)) => Vec::new(),
            })
        })
    });
    let status = Memo::new(move |_| {
        library.with(|loaded: &Loaded| match loaded {
            None => Shelf::Loading,
            Some(Err(failure)) => Shelf::Failed(*failure),
            Some(Ok(None)) => Shelf::NoTexts,
            Some(Ok(Some(library))) if library.articles.is_empty() => Shelf::NoTexts,
            Some(Ok(Some(_))) if arranged.with(Vec::is_empty) => Shelf::NoMatches,
            Some(Ok(Some(_))) => Shelf::Rows,
        })
    });
    let searching = Memo::new(move |_| query.with(|q| !q.trim().is_empty()));
    let epoch = Memo::new(move |previous: Option<&u64>| {
        library.with(|_| ());
        resume.with(|_| ());
        challenger.track();
        topic_names.track();
        previous.map_or(0, |epoch| epoch.wrapping_add(1))
    });
    let shown_rows = Memo::new(move |_| {
        let epoch = epoch.get();
        let searching = searching.get();
        let expanded = expanded.get();
        let resume = resume.get().and_then(Result::ok).unwrap_or_default();
        let target_name = challenger.get();
        let names = topic_names.get();
        arranged.with(|shown| {
            library.with(|loaded: &Loaded| {
                let Some(Ok(Some(library))) = loaded else {
                    return Vec::new();
                };
                let wpm = estimate_wpm(library.articles.iter().flat_map(|row| {
                    row.categories
                        .iter()
                        .filter_map(|(_, _, mark)| mark.mine.map(|m| m.wpm))
                }));
                shown
                    .iter()
                    .take(visible(shown.len(), expanded))
                    .filter_map(|&idx| library.articles.get(idx))
                    .map(|row| ShownRow {
                        key: RowKey {
                            epoch,
                            qid: row.qid,
                            lang: row.lang,
                            searching,
                        },
                        domain: library.domain,
                        row: row.clone(),
                        resume: resume
                            .iter()
                            .find(|r| r.qid == row.qid && r.lang == row.lang)
                            .copied(),
                        topic: searching
                            .then(|| names.iter().find(|t| t.id == row.topic).cloned())
                            .flatten(),
                        target_name: target_name.clone(),
                        wpm,
                    })
                    .collect::<Vec<_>>()
            })
        })
    });
    let show_all = move || {
        let total = arranged.with(Vec::len);
        (!expanded.get() && total > ROW_CAP).then(|| {
            view! {
                <button class="button show-all" on:click=move |_| expanded.set(true)>
                    {move || i18n::show_all(ctx.lang.get(), total)}
                </button>
            }
        })
    };

    let shelf = move || match status.get() {
        Shelf::Loading => EitherOf5::A(muted(ctx, Msg::Loading)),
        Shelf::Failed(failure) => {
            EitherOf5::B(view! { <p class="error">{move || ctx.failure_text(failure)}</p> })
        }
        Shelf::NoTexts => EitherOf5::C(muted(ctx, Msg::NoTextsInLang)),
        Shelf::NoMatches => EitherOf5::D(muted(ctx, Msg::NoMatches)),
        Shelf::Rows => EitherOf5::E(view! {
            {move || searching.get().then(|| view! { <h2 class="shelf-title">{move || ctx.text(Msg::AllTopicsMatches)}</h2> })}
            <ul class="rows">
                <For
                    each=move || shown_rows.get()
                    key=|shown: &ShownRow| shown.key
                    children=move |shown: ShownRow| article_row(ctx, shown)
                />
            </ul>
            {show_all}
        }),
    };

    let resume_failed = move || {
        matches!(resume.get(), Some(Err(_)))
            .then(|| view! { <p class="notice" role="status">{move || ctx.text(Msg::StatsUnavailable)}</p> })
    };

    view! {
        <main class="page library">
            <div class="library-head">
                <h1>{move || ctx.text(Msg::Library)}</h1>
                {switcher}
            </div>
            <p class="muted domain-description">{description}</p>
            {resume_failed}
            <div class="library-tools">
                <input
                    class="field search"
                    type="search"
                    autocomplete="off"
                    placeholder=move || ctx.text(Msg::SearchTitles)
                    aria-label=move || ctx.text(Msg::SearchTitles)
                    prop:value=move || query.get()
                    on:input=move |ev| {
                        query.set(event_target_value(&ev));
                        expanded.set(false);
                    }
                />
                <div class="segmented" role="group" aria-label=move || ctx.text(Msg::SortBy)>{sort_buttons}</div>
                {legend}
            </div>
            <div class="library-body">
                <nav class="topics" aria-label=move || ctx.text(Msg::Topics)>{topics_pane}</nav>
                <section class="shelf">{shelf}</section>
            </div>
        </main>
    }
}

fn article_row(ctx: Ctx, shown: ShownRow) -> impl IntoView + use<> {
    let ShownRow {
        domain,
        row,
        resume,
        topic,
        target_name,
        wpm,
        ..
    } = shown;
    let chips = row
        .categories
        .iter()
        .map(|&(category, chars, mark)| {
            let id = PassageId {
                domain,
                qid: row.qid,
                lang: row.lang,
                category,
            };
            let resume = resume.filter(|_| category == Category::Marathon);
            chip(ctx, id, chars, mark, resume, target_name.clone(), wpm)
        })
        .collect_view();
    let title = row.title;
    view! {
        <li class="row">
            <div class="row-title">
                <h3>{title}</h3>
                {topic.map(|topic| view! {
                    <span class="row-topic">{move || String::from(i18n::localized(ctx.lang.get(), &topic.name))}</span>
                })}
            </div>
            <div class="chips">{chips}</div>
        </li>
    }
}

/// The grid column of a category's chip, so the chips of every row line up.
const fn column(category: Category) -> u8 {
    match category {
        Category::Short => 1,
        Category::Medium => 2,
        Category::Long => 3,
        Category::Marathon => 4,
    }
}

fn chip(
    ctx: Ctx,
    id: PassageId,
    chars: u32,
    mark: CategoryMark,
    resume: Option<Resume>,
    target_name: Option<String>,
    wpm: f64,
) -> impl IntoView + use<> {
    let category = id.category;
    let marathon = category == Category::Marathon;
    let minutes = figures::minutes_estimate(chars, wpm);
    let slot = alloc::format!("--slot: {}", column(category));
    let (mine, target) = if marathon {
        (None, None)
    } else {
        (mark.mine, mark.challenge)
    };
    let tooltip = move || {
        let lang = ctx.lang.get();
        alloc::format!(
            "{}\u{a0}{}",
            figures::thousands(u64::from(chars), lang),
            i18n::text(lang, Msg::Characters)
        )
    };
    let main = view! {
        <button class="chip" class:played=mine.is_some() title=tooltip on:click=move |_| ctx.go(Screen::Typing { id, from: None })>
            <span class="chip-head">
                <span class="chip-name">{move || category_name(ctx, category)}</span>
                <span class="chip-meta">
                    {move || match resume {
                        Some(_) => String::from(ctx.text(Msg::FromStart)),
                        None => figures::duration_estimate(minutes, ctx.lang.get()),
                    }}
                </span>
            </span>
            {mine.map(|m| view! { <span class="mark mine">{move || figures::mark(m, ctx.lang.get())}</span> })}
            {target.map(|m| {
                let name = target_name.unwrap_or_default();
                view! {
                    <span class="mark target" title=move || i18n::target_of(ctx.lang.get(), &name)>
                        {move || figures::mark(m, ctx.lang.get())}
                    </span>
                }
            })}
        </button>
    };
    let resume_button = resume.map(|resume| {
        let from = resume.from;
        let shown = from.get().saturating_add(1);
        let total = resume.total;
        view! {
            <button class="chip resume" on:click=move |_| ctx.go(Screen::Typing { id, from: Some(from) })>
                <span class="chip-name">{move || alloc::format!("{} {shown}", ctx.text(Msg::ContinueFrom))}</span>
                <span class="chip-meta">{move || alloc::format!("{} {total}", ctx.text(Msg::ParagraphOf))}</span>
            </button>
        }
    });
    view! { <div class="chip-cell" style=slot>{main}{resume_button}</div> }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use api::Qid;

    #[test]
    fn estimate_uses_the_best_or_forty() {
        assert_eq!(estimate_wpm([]), DEFAULT_WPM);
        assert_eq!(estimate_wpm([52.5, 61.0]), 61.0);
        assert_eq!(estimate_wpm([0.0, f64::NAN]), DEFAULT_WPM);
    }

    fn row(qid: u32, topic: &str, title: &str, last_played_ms: Option<i64>) -> ArticleRow {
        ArticleRow {
            qid: alloc::format!("Q{qid}").parse::<Qid>().unwrap(),
            lang: Lang::De,
            topic: topic.parse().unwrap(),
            title: String::from(title),
            categories: Vec::new(),
            last_played_ms,
        }
    }

    fn shelf() -> Vec<ArticleRow> {
        vec![
            row(1, "physics", "Zeit", Some(10)),
            row(2, "physics", "Äther", None),
            row(3, "physics", "atom", Some(30)),
            row(4, "biology", "Zelle", Some(20)),
            row(5, "physics", "Bahn", None),
            row(6, "biology", "Ökologie", None),
            row(7, "physics", "Bahn", Some(5)),
        ]
    }

    fn titles(rows: &[ArticleRow], shown: &[usize]) -> Vec<(String, u32)> {
        shown
            .iter()
            .map(|&idx| {
                let row = &rows[idx];
                (row.title.clone(), row.qid.get().get())
            })
            .collect()
    }

    #[test]
    fn fold_lowercases_and_drops_accents() {
        assert_eq!(fold("Über Straße"), "uber strasse");
        assert_eq!(fold("ÄÖÜ éçñ Æon"), "aou ecn aeon");
        assert_eq!(fold("x² + π"), "x² + π");
        assert_eq!(fold(""), "");
    }

    #[test]
    fn rows_cap_until_expanded() {
        let rows: [(usize, bool, usize); 6] = [
            (0, false, 0),
            (1, false, 1),
            (ROW_CAP, false, ROW_CAP),
            (ROW_CAP + 1, false, ROW_CAP),
            (1270, false, ROW_CAP),
            (1270, true, 1270),
        ];
        for (len, expanded, want) in rows {
            assert_eq!(visible(len, expanded), want, "{len} {expanded}");
        }
        assert_eq!(i18n::show_all(Lang::De, 1270), "Alle 1.270 anzeigen");
        assert_eq!(i18n::show_all(Lang::En, 1270), "Show all 1,270");
    }

    #[test]
    fn fold_covers_latin_extended() {
        let rows = [
            ("ĀāĂăĄąǍǎǞǟǠǡǺǻȀȁȂȃȦȧ", "aaaaaaaaaaaaaaaaaaaa"),
            ("ƀ", "b"),
            ("ĆćĈĉĊċČčƈȼ", "cccccccccc"),
            ("ĎďĐđƌÐð", "ddddddd"),
            ("ĒēĔĕĖėĘęĚěȄȅȆȇȨȩɇ", "eeeeeeeeeeeeeeeee"),
            ("ƒ", "f"),
            ("ĜĝĞğĠġĢģǤǥǦǧǴǵ", "gggggggggggggg"),
            ("ĤĥĦħȞȟ", "hhhhhh"),
            ("ĨĩĪīĬĭĮįİıǏǐȈȉȊȋ", "iiiiiiiiiiiiiiii"),
            ("ĴĵǰȷɈɉ", "jjjjjj"),
            ("ĶķĸƙǨǩ", "kkkkkk"),
            ("ĹĺĻļĽľĿŀŁłƚ", "lllllllllll"),
            ("ŃńŅņŇňŉŊŋǸǹ", "nnnnnnnnnnn"),
            (
                "ŌōŎŏŐőƠơǑǒǪǫǬǭǾǿȌȍȎȏȪȫȬȭȮȯȰȱ",
                "oooooooooooooooooooooooooooo",
            ),
            ("ƥ", "p"),
            ("ŔŕŖŗŘřȐȑȒȓɌɍ", "rrrrrrrrrrrr"),
            ("ŚśŜŝŞşŠšſȘș", "sssssssssss"),
            ("ŢţŤťŦŧƫƭȚț", "tttttttttt"),
            (
                "ŨũŪūŬŭŮůŰűŲųƯưǓǔǕǖǗǘǙǚǛǜȔȕȖȗ",
                "uuuuuuuuuuuuuuuuuuuuuuuuuuuu",
            ),
            ("Ŵŵ", "ww"),
            ("ŶŷŸƴȲȳɎɏ", "yyyyyyyy"),
            ("ŹźŻżŽžƵƶ", "zzzzzzzz"),
            ("Ĳĳ Ǆǅǆ Ǉǈǉ Ǌǋǌ Ǳǲǳ", "ijij dzdzdz ljljlj njnjnj dzdzdz"),
            ("ǢǣǼǽ Þþ", "aeaeaeae thth"),
            (
                "Ștefan Țara Łódź Ağrı Kőrösi Dvořák Věra Ėlė Ąę",
                "stefan tara lodz agri korosi dvorak vera ele ae",
            ),
            ("a\u{301}e\u{308}", "ae"),
        ];
        for (input, want) in rows {
            assert_eq!(fold(input), want, "{input}");
        }
    }

    #[test]
    fn sort_orders() {
        let rows = shelf();
        let physics = Some("physics".parse().unwrap());
        let alpha = arrange(&rows, physics, "", Sort::Alphabetical);
        assert_eq!(
            titles(&rows, &alpha),
            [
                ("Äther".into(), 2),
                ("atom".into(), 3),
                ("Bahn".into(), 5),
                ("Bahn".into(), 7),
                ("Zeit".into(), 1),
            ],
            "case and umlauts sort with their base letter, and the qid breaks a tie"
        );
        let recent = arrange(&rows, physics, "", Sort::Recent);
        assert_eq!(
            titles(&rows, &recent),
            [
                ("atom".into(), 3),
                ("Zeit".into(), 1),
                ("Bahn".into(), 7),
                ("Äther".into(), 2),
                ("Bahn".into(), 5),
            ]
        );
        let untried = arrange(&rows, physics, "", Sort::Untried);
        assert_eq!(
            titles(&rows, &untried),
            [
                ("Äther".into(), 2),
                ("Bahn".into(), 5),
                ("atom".into(), 3),
                ("Bahn".into(), 7),
                ("Zeit".into(), 1),
            ]
        );
        for sort in Sort::ALL {
            assert_eq!(Sort::from_key(sort.key()), Some(sort));
            let mut sorted = arrange(&rows, physics, "", sort);
            sorted.sort_unstable();
            assert_eq!(
                sorted,
                [0, 1, 2, 4, 6],
                "{sort:?} keeps every row of the topic once"
            );
        }
        assert_eq!(Sort::from_key("nope"), None);
    }

    #[test]
    fn search_filter() {
        let rows = shelf();
        let physics = Some("physics".parse().unwrap());
        let search =
            |query: &str| titles(&rows, &arrange(&rows, physics, query, Sort::Alphabetical));
        assert_eq!(
            search("ze"),
            [("Zeit".into(), 1), ("Zelle".into(), 4)],
            "a query reaches every topic"
        );
        assert_eq!(search("OKO"), [("Ökologie".into(), 6)]);
        assert_eq!(search("  öko  "), [("Ökologie".into(), 6)]);
        assert_eq!(
            search("a  h"),
            [("Äther".into(), 2), ("Bahn".into(), 5), ("Bahn".into(), 7)]
        );
        assert_eq!(search("quark"), []);
        assert_eq!(search("   ").len(), 5, "a blank query shows the topic");
        assert_eq!(
            arrange(&rows, None, "", Sort::Alphabetical),
            [] as [usize; 0]
        );
        assert_eq!(arrange(&[], physics, "a", Sort::Recent), [] as [usize; 0]);
    }

    #[test]
    fn topic_progress_text() {
        let topic = |tried, total| TopicProgress {
            topic: "physics".parse().unwrap(),
            tried,
            total,
        };
        assert_eq!(progress(&topic(0, 12), Lang::De), "0\u{a0}/ 12");
        assert_eq!(progress(&topic(3, 12), Lang::En), "3\u{a0}/ 12");
        assert_eq!(progress(&topic(1200, 2500), Lang::De), "1.200\u{a0}/ 2.500");
        assert_eq!(progress(&topic(1200, 2500), Lang::En), "1,200\u{a0}/ 2,500");
    }

    #[test]
    fn current_topic_falls_back_to_the_first_offered() {
        let progress = |topic: &str, total| TopicProgress {
            topic: topic.parse().unwrap(),
            tried: 0,
            total,
        };
        let wiki: DomainId = "wikipedia".parse().unwrap();
        let library = DomainLibrary {
            domain: wiki,
            challenge: None,
            topics: vec![
                progress("biology", 0),
                progress("physics", 2),
                progress("chemistry", 1),
            ],
            articles: Vec::new(),
        };
        let topic = |s: &str| s.parse::<TopicId>().unwrap();
        assert_eq!(current_topic(&library, None), Some(topic("physics")));
        assert_eq!(
            current_topic(&library, Some((wiki, topic("chemistry")))),
            Some(topic("chemistry"))
        );
        assert_eq!(
            current_topic(&library, Some((wiki, topic("biology")))),
            Some(topic("physics")),
            "a topic without articles in this language falls back"
        );
        let other: DomainId = "geography".parse().unwrap();
        assert_eq!(
            current_topic(&library, Some((other, topic("chemistry")))),
            Some(topic("physics")),
            "a topic of another domain falls back"
        );
    }
}
