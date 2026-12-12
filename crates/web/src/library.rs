//! The library: the articles of the player's language grouped by topic, with their length categories and the player's bests.

use alloc::string::String;
use alloc::vec::Vec;

use api::{ArticleSummary, Domain, DomainId, PassageId, Profile, Resume, Stats};
use corpus::Category;
use leptos::either::EitherOf3;
use leptos::prelude::*;

use crate::app::{Ctx, Screen, category_name};
use crate::client;
use crate::figures::{self, DEFAULT_WPM};
use crate::i18n::{self, Msg};
use crate::players::muted;

/// The WPM a time estimate assumes: the player's best in any category, or `DEFAULT_WPM`.
pub(crate) fn estimate_wpm(category_bests: &[(Category, f64)]) -> f64 {
    category_bests
        .iter()
        .map(|&(_, wpm)| wpm)
        .filter(|wpm| wpm.is_finite() && *wpm >= 1.0)
        .fold(None, |best: Option<f64>, wpm| {
            Some(best.map_or(wpm, |b| b.max(wpm)))
        })
        .unwrap_or(DEFAULT_WPM)
}

/// One offered passage of an article as the library shows it.
#[derive(Debug, Clone, PartialEq)]
struct Offer {
    id: PassageId,
    chars: u32,
    best: Option<f64>,
}

pub(crate) fn screen(ctx: Ctx) -> impl IntoView {
    let articles = LocalResource::new(move || {
        let lang = ctx.lang.get();
        async move {
            let domains = client::domains().await?;
            let articles = client::articles(lang).await?;
            Ok((domains, articles))
        }
    });
    let player = Memo::new(move |_| ctx.player.with(|p| p.as_ref().map(|p| p.id)));
    let stats = LocalResource::new(move || {
        let id = player.get();
        async move {
            match id {
                Some(id) => client::stats(id).await.map(Some),
                None => Ok(None),
            }
        }
    });

    let resume = LocalResource::new(move || {
        let id = player.get();
        let lang = ctx.lang.get();
        async move {
            match id {
                Some(id) => client::resume(id, lang).await,
                None => Ok(Vec::new()),
            }
        }
    });

    let content = move || {
        let stats = stats.get();
        let resume = resume.get();
        let failed = matches!(stats, Some(Err(_))) || matches!(resume, Some(Err(_)));
        let profile: Option<Profile> = stats.and_then(Result::ok).flatten();
        let resume = resume.and_then(Result::ok).unwrap_or_default();
        let notice = failed.then(|| view! { <p class="notice" role="status">{move || ctx.text(Msg::StatsUnavailable)}</p> });
        let list = match articles.get() {
            None => EitherOf3::A(muted(ctx, Msg::Loading)),
            Some(Err(f)) => {
                EitherOf3::B(view! { <p class="error">{move || ctx.failure_text(f)}</p> })
            }
            Some(Ok((domains, list))) => {
                let domain = domains.first();
                let stats = profile.as_ref().and_then(|profile| {
                    profile
                        .domains
                        .iter()
                        .find(|stats| domain.is_some_and(|d| d.id == stats.domain))
                });
                EitherOf3::C(topics(ctx, domain, &list, stats, &resume))
            }
        };
        (notice, list)
    };

    view! {
        <main class="page library">
            <h1>{move || ctx.text(Msg::Library)}</h1>
            {content}
        </main>
    }
}

fn topics(
    ctx: Ctx,
    domain: Option<&Domain>,
    list: &[ArticleSummary],
    stats: Option<&Stats>,
    resume: &[Resume],
) -> impl IntoView + use<> {
    let wpm = estimate_wpm(stats.map_or(&[], |s| s.category_bests.as_slice()));
    let best_of =
        |id: PassageId| stats.and_then(|s| s.bests.iter().find(|b| b.passage == id).map(|b| b.wpm));
    let topics = domain.map_or(&[][..], |domain| domain.topics.as_slice());
    topics
        .iter()
        .filter_map(|topic| {
            let rows: Vec<_> = list
                .iter()
                .filter(|a| domain.is_some_and(|d| d.id == a.domain) && a.topic == topic.id)
                .map(|a| {
                    let offers: Vec<Offer> = a
                        .categories
                        .iter()
                        .map(|&(category, chars)| {
                            let id = PassageId {
                                domain: a.domain,
                                qid: a.qid,
                                lang: a.lang,
                                category,
                            };
                            Offer {
                                id,
                                chars,
                                best: best_of(id),
                            }
                        })
                        .collect();
                    let resume = resume
                        .iter()
                        .find(|r| r.domain == a.domain && r.qid == a.qid && r.lang == a.lang)
                        .map(|&r| (a.domain, r));
                    article_row(ctx, a.title.clone(), offers, resume, wpm)
                })
                .collect();
            let name = topic.name.clone();
            (!rows.is_empty()).then(|| {
                view! {
                    <section class="topic">
                        <h2>{move || String::from(i18n::localized(ctx.lang.get(), &name))}</h2>
                        <ul class="articles">{rows}</ul>
                    </section>
                }
            })
        })
        .collect_view()
}

fn article_row(
    ctx: Ctx,
    title: String,
    offers: Vec<Offer>,
    resume: Option<(DomainId, Resume)>,
    wpm: f64,
) -> impl IntoView {
    let buttons = offers
        .into_iter()
        .map(|offer| {
            let restart = resume.is_some() && offer.id.category == Category::Marathon;
            let Offer { id, chars, best } = offer;
            let minutes = figures::minutes_estimate(chars, wpm);
            view! {
                <button class="offer" on:click=move |_| ctx.go(Screen::Typing { id, from: None })>
                    <span class="offer-name">{move || category_name(ctx, id.category)}</span>
                    <span class="offer-meta">
                        {move || {
                            let lang = ctx.lang.get();
                            alloc::format!(
                                "{}\u{a0}{} · {}",
                                figures::thousands(chars, lang),
                                i18n::text(lang, Msg::Characters),
                                figures::duration_estimate(minutes, lang),
                            )
                        }}
                    </span>
                    {restart.then(|| view! { <span class="offer-note">{move || ctx.text(Msg::FromStart)}</span> })}
                    {best.map(|wpm| view! {
                        <span class="offer-best">{move || alloc::format!("{} {}", ctx.text(Msg::Best), figures::wpm(wpm))}" "{move || ctx.text(Msg::Wpm)}</span>
                    })}
                </button>
            }
        })
        .collect_view();
    let resume_button = resume.map(|(domain, resume)| {
        let id = PassageId {
            domain,
            qid: resume.qid,
            lang: resume.lang,
            category: Category::Marathon,
        };
        let from = resume.from;
        let shown = from.get().saturating_add(1);
        let total = resume.total;
        view! {
            <button class="offer resume" on:click=move |_| ctx.go(Screen::Typing { id, from: Some(from) })>
                <span class="offer-name">{move || alloc::format!("{} {shown}", ctx.text(Msg::ContinueFrom))}</span>
                <span class="offer-meta">{move || alloc::format!("{} {total}", ctx.text(Msg::ParagraphOf))}</span>
            </button>
        }
    });
    view! {
        <li class="article">
            <h3 class="article-title">{title}</h3>
            <div class="offers">{buttons}{resume_button}</div>
        </li>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_uses_the_best_or_forty() {
        assert_eq!(estimate_wpm(&[]), DEFAULT_WPM);
        assert_eq!(
            estimate_wpm(&[(Category::Short, 52.5), (Category::Long, 61.0)]),
            61.0
        );
        assert_eq!(estimate_wpm(&[(Category::Short, 0.0)]), DEFAULT_WPM);
    }
}
