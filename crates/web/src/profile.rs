//! The profile: the WPM chart over the history, the bests per length and per passage, the topic collection, and the language choice.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;

use api::{Attempt, Domain, Stats, TopicInfo};
use corpus::{Category, Lang};
use leptos::either::{Either, EitherOf3};
use leptos::prelude::*;

use crate::app::{Ctx, Screen, category_name};
use crate::client;
use crate::figures::{self, Frame};
use crate::i18n::{self, Msg};
use crate::players::muted;

const FRAME: Frame = Frame {
    width: 640.0,
    height: 200.0,
    pad: 12.0,
    left: 40.0,
};

/// How many runs the recent list shows.
const RECENT: usize = 8;

pub(crate) fn screen(ctx: Ctx) -> impl IntoView {
    let player = Memo::new(move |_| ctx.player.with(|p| p.as_ref().map(|p| p.id)));
    let stats = LocalResource::new(move || {
        let id = player.get();
        ctx.lang.track();
        async move {
            match id {
                Some(id) => {
                    let stats = client::stats(id).await?;
                    let domains = client::domains().await?;
                    Ok(Some((stats, domains)))
                }
                None => Ok(None),
            }
        }
    });
    let name = move || {
        ctx.player
            .with(|p| p.as_ref().map(|p| String::from(p.name.as_str())))
            .unwrap_or_default()
    };
    let content = move || match stats.get() {
        None | Some(Ok(None)) => EitherOf3::A(muted(ctx, Msg::Loading)),
        Some(Err(f)) => EitherOf3::B(view! { <p class="error">{move || ctx.failure_text(f)}</p> }),
        Some(Ok(Some((profile, domains)))) => {
            let stats = profile.domains.into_iter().find(|stats| {
                domains
                    .first()
                    .is_some_and(|domain| domain.id == stats.domain)
            });
            match stats {
                Some(stats) => EitherOf3::C(Either::Left(sections(ctx, stats, &domains))),
                None => EitherOf3::C(Either::Right(muted(ctx, Msg::NoHistory))),
            }
        }
    };
    let lang_choice = move |lang: Lang, label: &'static str| {
        view! {
            <button
                class="lang-option"
                aria-pressed=move || (ctx.lang.get() == lang).to_string()
                on:click=move |_| ctx.set_lang(lang)
            >
                {label}
            </button>
        }
    };
    view! {
        <main class="page profile">
            <h1>{name}</h1>
            {content}
            {crate::code::profile_section(ctx)}
            <section class="card">
                <h2>{move || ctx.text(Msg::Language)}</h2>
                <div class="lang large" role="group">
                    {lang_choice(Lang::De, "Deutsch")}
                    {lang_choice(Lang::En, "English")}
                </div>
            </section>
        </main>
    }
}

fn sections(ctx: Ctx, stats: Stats, domains: &[Domain]) -> impl IntoView + use<> {
    let Stats {
        domain: _,
        history,
        bests,
        category_bests,
        collection,
    } = stats;
    if history.is_empty() {
        return Either::Left(muted(ctx, Msg::NoHistory));
    }
    let wpms: Vec<f64> = history.iter().rev().map(|a| a.wpm).collect();
    let recent: Vec<Attempt> = history.into_iter().take(RECENT).collect();

    let category_rows = Category::ALL
        .into_iter()
        .filter_map(|category| {
            let wpm = category_bests
                .iter()
                .find(|(c, _)| *c == category)
                .map(|&(_, wpm)| wpm)?;
            Some(view! {
                <li class="stat-tile">
                    <span class="tile-label">{move || category_name(ctx, category)}</span>
                    <b>{figures::wpm(wpm)}</b>
                    <span class="tile-unit">{move || ctx.text(Msg::Wpm)}</span>
                </li>
            })
        })
        .collect_view();

    let passage_rows = bests
        .into_iter()
        .map(|best| {
            let permille = figures::ratio_permille(best.accuracy);
            let category = best.passage.category;
            view! {
                <tr>
                    <td>{best.title}</td>
                    <td class="muted">{move || category_name(ctx, category)}</td>
                    <td class="num">{figures::wpm(best.wpm)}" "{move || ctx.text(Msg::Wpm)}</td>
                    <td class="num muted">{move || figures::percent(permille, ctx.lang.get())}</td>
                </tr>
            }
        })
        .collect_view();

    let recent_rows = recent
        .into_iter()
        .map(|attempt| {
            let permille = figures::accuracy_permille(attempt.counts.typed, attempt.counts.errors);
            let category = attempt.passage.category;
            let completed = attempt.completed;
            view! {
                <tr>
                    <td>{attempt.title}</td>
                    <td class="muted">
                        {move || category_name(ctx, category)}
                        {move || (!completed).then(|| alloc::format!(" · {}", ctx.text(Msg::Stopped)))}
                    </td>
                    <td class="num">{figures::wpm(attempt.wpm)}" "{move || ctx.text(Msg::Wpm)}</td>
                    <td class="num muted">{move || figures::percent(permille, ctx.lang.get())}</td>
                </tr>
            }
        })
        .collect_view();

    let mut topics: Vec<&TopicInfo> = Vec::new();
    for topic in domains.iter().flat_map(|domain| &domain.topics) {
        if topics.iter().all(|seen| seen.id != topic.id) {
            topics.push(topic);
        }
    }
    let collected = topics
        .into_iter()
        .filter_map(|topic| {
            let items: Vec<_> = collection
                .iter()
                .filter(|c| c.topic == topic.id)
                .map(|c| {
                    let longest = c.longest;
                    view! {
                        <li class="collected">
                            <span>{c.title.clone()}</span>
                            <span class="badge">{move || category_name(ctx, longest)}</span>
                        </li>
                    }
                })
                .collect();
            let name = topic.name.clone();
            (!items.is_empty()).then(|| {
                view! {
                    <div class="collection-topic">
                        <h3>{move || String::from(i18n::localized(ctx.lang.get(), &name))}</h3>
                        <ul>{items}</ul>
                    </div>
                }
            })
        })
        .collect_view();
    let collection_empty = collection.is_empty();

    Either::Right(view! {
        <section class="card">
            <h2>{move || ctx.text(Msg::WpmOverTime)}</h2>
            {chart(&wpms)}
        </section>
        <section class="card">
            <h2>{move || ctx.text(Msg::BestsByLength)}</h2>
            <ul class="tiles">{category_rows}</ul>
        </section>
        <section class="card">
            <h2>{move || ctx.text(Msg::BestsByPassage)}</h2>
            <table class="table">{passage_rows}</table>
        </section>
        <section class="card">
            <h2>{move || ctx.text(Msg::Collection)}</h2>
            {collection_empty.then(|| muted(ctx, Msg::CollectionEmpty))}
            <div class="collection">{collected}</div>
        </section>
        <section class="card">
            <h2>{move || ctx.text(Msg::Recent)}</h2>
            <table class="table">{recent_rows}</table>
            <button class="button" on:click=move |_| ctx.go(Screen::Library)>{move || ctx.text(Msg::Library)}</button>
        </section>
    })
}

/// The WPM history, oldest first, as one inline SVG line with its axis marks.
fn chart(wpms: &[f64]) -> impl IntoView + use<> {
    let points = figures::chart_points(wpms, FRAME);
    let top = figures::axis_top(wpms);
    let mut path = String::new();
    for (i, (x, y)) in points.iter().enumerate() {
        _ = write!(path, "{}{x:.1},{y:.1}", if i == 0 { "M" } else { " L" });
    }
    let inner_h = FRAME.height - 2.0 * FRAME.pad;
    let grid = [0.0, 0.5, 1.0]
        .into_iter()
        .map(|f| {
            let y = FRAME.pad + inner_h * (1.0 - f);
            let label = figures::wpm(top * f);
            view! {
                <line class="grid" x1=FRAME.left x2=FRAME.width - FRAME.pad y1=y y2=y />
                <text class="axis" x=FRAME.left - 8.0 y=y + 4.0 text-anchor="end">{label}</text>
            }
        })
        .collect_view();
    let last = points.last().copied();
    let viewbox = alloc::format!("0 0 {} {}", FRAME.width, FRAME.height);
    view! {
        <svg class="chart" viewBox=viewbox role="img">
            {grid}
            <path class="line" d=path />
            {last.map(|(x, y)| view! { <circle class="dot" cx=x cy=y r="4" /> })}
        </svg>
    }
}
