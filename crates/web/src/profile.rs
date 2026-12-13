//! The profile: overall totals, the challenge picker, the language choice, one section per domain with its chart, bests, and collection, and every text achievement.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;

use api::{AchievementState, Domain, Player, PlayerId, Stats, TopicInfo, Totals};
use corpus::{Category, Lang};
use leptos::either::{Either, EitherOf3};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos::wasm_bindgen::JsValue;
use leptos::web_sys::js_sys;

use crate::app::{Ctx, Screen, category_name};
use crate::client::{self, Failure};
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
    let data = LocalResource::new(move || {
        let id = player.get();
        async move {
            match id {
                Some(id) => {
                    let profile = client::stats(id).await?;
                    let domains = client::domains().await?;
                    let achievements = client::achievements(id).await?;
                    Ok(Some((profile, domains, achievements)))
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
    let totals = move || {
        data.with(|loaded| match loaded {
            Some(Ok(Some((profile, _, achievements)))) => {
                let earned = achievements
                    .iter()
                    .filter(|a| a.earned_ms.is_some())
                    .count();
                Some(totals(ctx, profile.total, earned, achievements.len()))
            }
            None | Some(Ok(None) | Err(_)) => None,
        })
    };
    let content = move || match data.get() {
        None | Some(Ok(None)) => EitherOf3::A(muted(ctx, Msg::Loading)),
        Some(Err(f)) => EitherOf3::B(view! { <p class="error">{move || ctx.failure_text(f)}</p> }),
        Some(Ok(Some((profile, domains, achievements)))) => {
            let played: Vec<(Stats, Option<Domain>)> = profile
                .domains
                .into_iter()
                .filter(|stats| !stats.history.is_empty())
                .map(|stats| {
                    let domain = domains.iter().find(|d| d.id == stats.domain).cloned();
                    (stats, domain)
                })
                .collect();
            let blocks = if played.is_empty() {
                Either::Left(muted(ctx, Msg::NoHistory))
            } else {
                Either::Right(
                    played
                        .into_iter()
                        .map(|(stats, domain)| domain_block(ctx, stats, domain.as_ref()))
                        .collect_view(),
                )
            };
            EitherOf3::C(view! {
                {blocks}
                <section class="card">
                    <h2>{move || ctx.text(Msg::Achievements)}</h2>
                    {achievement_grid(ctx.lang.into(), achievements)}
                </section>
            })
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
            <div class="profile-top">
                {totals}
                {challenge_picker(ctx)}
                <section class="card">
                    <h2>{move || ctx.text(Msg::Language)}</h2>
                    <div class="lang large" role="group">
                        {lang_choice(Lang::De, "Deutsch")}
                        {lang_choice(Lang::En, "English")}
                    </div>
                </section>
            </div>
            {content}
            {crate::code::profile_section(ctx)}
        </main>
    }
}

fn totals(ctx: Ctx, total: Totals, earned: usize, all: usize) -> impl IntoView + use<> {
    view! {
        <section class="card">
            <h2>{move || ctx.text(Msg::Overall)}</h2>
            <ul class="tiles">
                <li class="stat-tile">
                    <b>{move || figures::thousands(total.chars_typed, ctx.lang.get())}</b>
                    <span class="tile-unit">{move || ctx.text(Msg::CharsTyped)}</span>
                </li>
                <li class="stat-tile">
                    <b>{figures::time_total(total.time_typed_ms)}</b>
                    <span class="tile-unit">{move || ctx.text(Msg::TimeTyped)}</span>
                </li>
                <li class="stat-tile">
                    <b>{alloc::format!("{earned}\u{a0}/ {all}")}</b>
                    <span class="tile-unit">{move || ctx.text(Msg::Achievements)}</span>
                </li>
            </ul>
        </section>
    }
}

/// The select that names the player whose bests show as targets.
fn challenge_picker(ctx: Ctx) -> impl IntoView {
    let players = LocalResource::new(client::players);
    let failure = RwSignal::new(None::<Failure>);
    let me = move || ctx.player.with(|p| p.as_ref().map(|p| (p.id, p.challenge)));
    let choose = move |ev: leptos::ev::Event| {
        let Some((id, _)) = me() else {
            return;
        };
        let value = event_target_value(&ev);
        let challenge = value.parse::<PlayerId>().ok();
        failure.set(None);
        spawn_local(async move {
            match client::set_challenge(id, challenge).await {
                Ok(Player { challenge, .. }) => ctx.player.update(|p| {
                    if let Some(p) = p.as_mut().filter(|p| p.id == id) {
                        p.challenge = challenge;
                    }
                }),
                Err(f) => {
                    leptos::logging::warn!(
                        "set_challenge failed player={id} challenge={challenge:?} failure={f:?}"
                    );
                    failure.set(Some(f));
                }
            }
        });
    };
    let picker = move || {
        let Some((id, current)) = me() else {
            return EitherOf3::A(());
        };
        match players.get() {
            Some(Ok(players)) => {
                let others: Vec<Player> = players.into_iter().filter(|p| p.id != id).collect();
                if others.is_empty() {
                    return EitherOf3::B(muted(ctx, Msg::NobodyElse));
                }
                let options = others
                    .into_iter()
                    .map(|p| {
                        let selected = current == Some(p.id);
                        view! { <option value=p.id.to_string() selected=selected>{String::from(p.name.as_str())}</option> }
                    })
                    .collect_view();
                EitherOf3::C(view! {
                    <select class="field challenge-select" aria-label=move || ctx.text(Msg::Challenge) on:change=choose>
                        <option value="" selected=current.is_none()>{move || ctx.text(Msg::NoChallenge)}</option>
                        {options}
                    </select>
                })
            }
            None | Some(Err(_)) => EitherOf3::A(()),
        }
    };
    view! {
        <section class="card">
            <h2>{move || ctx.text(Msg::Challenge)}</h2>
            <p class="muted card-hint">{move || ctx.text(Msg::ChallengeHint)}</p>
            {picker}
            {move || failure.get().map(|f| view! { <p class="error">{move || ctx.failure_text(f)}</p> })}
        </section>
    }
}

/// `ms` since the Unix epoch, shifted into the browser's time zone.
fn local_ms(ms: i64) -> i64 {
    let offset = js_sys::Date::new(&JsValue::from_f64(ms as f64)).get_timezone_offset();
    let offset_ms = if offset.is_finite() {
        (offset * 60_000.0) as i64
    } else {
        0
    };
    ms.saturating_sub(offset_ms)
}

/// The achievements as a card grid: the earned ones first with their date, then the open ones with their condition.
pub(crate) fn achievement_grid(
    lang: Signal<Lang>,
    mut all: Vec<AchievementState>,
) -> impl IntoView + use<> {
    all.sort_by_key(|state| state.earned_ms.is_none());
    let items = all
        .into_iter()
        .map(|state| {
            let AchievementState {
                achievement,
                earned_ms,
            } = state;
            let title = achievement.title;
            let condition = achievement.condition;
            let detail = match earned_ms {
                Some(ms) => {
                    let local = local_ms(ms);
                    Either::Left(view! {
                        <span class="ach-date">
                            {move || {
                                let lang = lang.get();
                                alloc::format!("{} {}", i18n::text(lang, Msg::Earned), figures::date(local, lang))
                            }}
                        </span>
                    })
                }
                None => Either::Right(()),
            };
            view! {
                <li class="ach" class:got=earned_ms.is_some()>
                    <span class="ach-title">{move || String::from(i18n::localized(lang.get(), &title))}</span>
                    <span class="ach-condition">{move || String::from(i18n::localized(lang.get(), &condition))}</span>
                    {detail}
                </li>
            }
        })
        .collect_view();
    view! { <ul class="ach-list">{items}</ul> }
}

fn domain_block(ctx: Ctx, stats: Stats, domain: Option<&Domain>) -> impl IntoView + use<> {
    let name = domain.map(|d| d.name.clone());
    let id = stats.domain;
    view! {
        <section class="domain-block">
            <h2 class="domain-title">
                {move || name.as_ref().map_or_else(|| String::from(id.as_str()), |name| String::from(i18n::localized(ctx.lang.get(), name)))}
            </h2>
            <div class="domain-grid">{sections(ctx, stats, domain.map(core::slice::from_ref).unwrap_or_default())}</div>
        </section>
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

    let category_rows = move || {
        let lang = ctx.lang.get();
        let tiles: Vec<_> = Category::ALL
            .into_iter()
            .filter_map(|category| {
                let wpm = category_bests
                    .iter()
                    .find(|&&(l, c, _)| l == lang && c == category)
                    .map(|&(_, _, wpm)| wpm)?;
                Some(view! {
                    <li class="stat-tile">
                        <span class="tile-label">{move || category_name(ctx, category)}</span>
                        <b>{figures::wpm(wpm)}</b>
                        <span class="tile-unit">{move || ctx.text(Msg::Wpm)}</span>
                    </li>
                })
            })
            .collect();
        if tiles.is_empty() {
            Either::Left(muted(ctx, Msg::NoEntries))
        } else {
            Either::Right(view! { <ul class="tiles">{tiles}</ul> })
        }
    };

    let passage_rows = move || {
        let lang = ctx.lang.get();
        let rows: Vec<_> = bests
            .iter()
            .filter(|best| best.passage.lang == lang)
            .map(|best| {
                let permille = figures::ratio_permille(best.accuracy);
                let category = best.passage.category;
                view! {
                    <tr>
                        <td>{best.title.clone()}</td>
                        <td class="muted">{move || category_name(ctx, category)}</td>
                        <td class="num">{figures::wpm(best.wpm)}" "{move || ctx.text(Msg::Wpm)}</td>
                        <td class="num muted">{move || figures::percent(permille, lang)}</td>
                    </tr>
                }
            })
            .collect();
        if rows.is_empty() {
            Either::Left(muted(ctx, Msg::NoEntries))
        } else {
            Either::Right(view! { <table class="table">{rows}</table> })
        }
    };

    let recent_rows = move || {
        let lang = ctx.lang.get();
        let rows: Vec<_> = history
            .iter()
            .filter(|attempt| attempt.passage.lang == lang)
            .take(RECENT)
            .map(|attempt| {
                let permille =
                    figures::accuracy_permille(attempt.counts.typed, attempt.counts.errors);
                let category = attempt.passage.category;
                let completed = attempt.completed;
                view! {
                    <tr>
                        <td>{attempt.title.clone()}</td>
                        <td class="muted">
                            {move || category_name(ctx, category)}
                            {move || (!completed).then(|| alloc::format!(" · {}", ctx.text(Msg::Stopped)))}
                        </td>
                        <td class="num">{figures::wpm(attempt.wpm)}" "{move || ctx.text(Msg::Wpm)}</td>
                        <td class="num muted">{move || figures::percent(permille, lang)}</td>
                    </tr>
                }
            })
            .collect();
        if rows.is_empty() {
            Either::Left(muted(ctx, Msg::NoEntries))
        } else {
            Either::Right(view! { <table class="table">{rows}</table> })
        }
    };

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
            {category_rows}
        </section>
        <section class="card">
            <h2>{move || ctx.text(Msg::BestsByPassage)}</h2>
            {passage_rows}
        </section>
        <section class="card">
            <h2>{move || ctx.text(Msg::Collection)}</h2>
            {collection_empty.then(|| muted(ctx, Msg::CollectionEmpty))}
            <div class="collection">{collected}</div>
        </section>
        <section class="card">
            <h2>{move || ctx.text(Msg::Recent)}</h2>
            {recent_rows}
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
