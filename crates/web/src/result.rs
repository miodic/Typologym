//! The result of one session: its numbers, a calm personal-best mark, the challenge's target, newly earned achievements, the leaderboard of the passage, and the ways on.

use alloc::string::String;
use alloc::vec::Vec;

use api::{Achievement, AttemptResult, Mark, PassageId, PlayerId};
use corpus::Category;
use leptos::either::{Either, EitherOf3};
use leptos::prelude::*;

use crate::app::{Ctx, Screen, category_name};
use crate::client;
use crate::figures;
use crate::i18n::{self, Msg};
use crate::players::muted;

pub(crate) fn screen(ctx: Ctx, result: AttemptResult) -> impl IntoView {
    let AttemptResult {
        attempt,
        personal_best,
        previous_best_wpm,
        earned,
        challenge_met,
    } = result;
    let id = attempt.passage;
    let marathon = id.category == Category::Marathon;
    let board = LocalResource::new(move || async move {
        if marathon {
            Ok(Vec::new())
        } else {
            client::leaderboard(id).await
        }
    });
    let me = ctx
        .player
        .with_untracked(|p| p.as_ref().map(|p| String::from(p.name.as_str())));

    let permille = figures::accuracy_permille(attempt.counts.typed, attempt.counts.errors);
    let elapsed = attempt.counts.elapsed;
    let wpm = attempt.wpm;

    let completed = attempt.completed;
    let (first, last) = (attempt.start_paragraph, attempt.end_paragraph);
    let continue_from = (marathon && !completed).then_some(last);

    let best_line = move || {
        let wpm_unit = ctx.text(Msg::Wpm);
        if marathon {
            let state = ctx.text(if completed {
                Msg::Completed
            } else {
                Msg::Stopped
            });
            let covered = alloc::format!(
                "{} {}–{}",
                ctx.text(Msg::Paragraphs),
                first.get().saturating_add(1),
                last.get().saturating_add(1)
            );
            return Either::Left(view! {
                <p class="marathon-state">{state}</p>
                <p class="muted">{covered}</p>
            });
        }
        Either::Right(match (personal_best, previous_best_wpm) {
            (true, Some(prev)) => EitherOf3::A(view! {
                <p class="pb">{ctx.text(Msg::PersonalBest)}</p>
                <p class="muted">{alloc::format!("{} {} {wpm_unit}", ctx.text(Msg::PreviousBest), figures::wpm(prev))}</p>
            }),
            (true, None) => EitherOf3::B(view! {
                <p class="pb">{ctx.text(Msg::PersonalBest)}</p>
                <p class="muted">{ctx.text(Msg::FirstTry)}</p>
            }),
            (false, prev) => EitherOf3::C(prev.map(|prev| view! {
                <p class="muted">{alloc::format!("{} {} {wpm_unit}", ctx.text(Msg::Best), figures::wpm(prev))}</p>
            })),
        })
    };

    let leaderboard = move || match board.get() {
        None => EitherOf3::A(muted(ctx, Msg::Loading)),
        Some(Ok(entries)) if entries.is_empty() => EitherOf3::A(muted(ctx, Msg::NoEntries)),
        Some(Err(f)) => EitherOf3::B(view! { <p class="error">{move || ctx.failure_text(f)}</p> }),
        Some(Ok(entries)) => EitherOf3::C(view! {
            <ol class="board">
                {entries
                    .into_iter()
                    .enumerate()
                    .map(|(rank, entry)| {
                        let name = String::from(entry.name.as_str());
                        let mine = me.as_deref().is_some_and(|m| m.to_lowercase() == name.to_lowercase());
                        let permille = figures::ratio_permille(entry.accuracy);
                        view! {
                            <li class:mine=mine>
                                <span class="rank">{rank + 1}</span>
                                <span class="board-name">{name}</span>
                                <span class="board-wpm">{figures::wpm(entry.wpm)}" "{move || ctx.text(Msg::Wpm)}</span>
                                <span class="board-acc">{move || figures::percent(permille, ctx.lang.get())}</span>
                            </li>
                        }
                    })
                    .collect_view()}
            </ol>
        }),
    };

    let challenge = ctx
        .player
        .with_untracked(|p| p.as_ref().map(|p| (p.id, p.challenge)));
    let target = LocalResource::new(move || async move {
        let (player, Some(challenge)) = challenge? else {
            return None;
        };
        challenge_met?;
        target_of(player, challenge, id).await
    });
    let challenge_line = move || {
        let met = challenge_met?;
        let (name, mark) = target.get().flatten()?;
        Some(view! {
            <p class="challenge-line">
                {move || {
                    let lang = ctx.lang.get();
                    alloc::format!(
                        "{}: {}, {}",
                        i18n::target_of(lang, &name),
                        figures::mark(mark, lang),
                        ctx.text(if met { Msg::Met } else { Msg::NotYetMet })
                    )
                }}
            </p>
        })
    };

    let title = attempt.title.clone();
    view! {
        <main class="page result">
            <p class="eyebrow">{title}" · "{move || category_name(ctx, id.category)}</p>
            <div class="figures">
                <div class="figure">
                    <b>{figures::wpm(wpm)}</b>
                    <span>{move || ctx.text(Msg::Wpm)}</span>
                </div>
                <div class="figure">
                    <b>{move || figures::percent(permille, ctx.lang.get())}</b>
                    <span>{move || ctx.text(Msg::Accuracy)}</span>
                </div>
                <div class="figure">
                    <b>{figures::clock(elapsed)}</b>
                    <span>{move || ctx.text(Msg::Time)}</span>
                </div>
            </div>
            <div class="best-line">{best_line}{challenge_line}</div>
            {earned_list(ctx, earned)}
            {(!marathon).then(|| view! {
                <section class="board-section">
                    <h2>{move || ctx.text(Msg::Leaderboard)}</h2>
                    {leaderboard}
                </section>
            })}
            <div class="actions">
                <button class="button primary" on:click=move |_| ctx.go(Screen::Typing { id, from: continue_from })>
                    {move || match continue_from {
                        Some(from) => alloc::format!("{} {}", ctx.text(Msg::ContinueFrom), from.get().saturating_add(1)),
                        None => String::from(ctx.text(Msg::Again)),
                    }}
                </button>
                <button class="button" on:click=move |_| ctx.go(Screen::Library)>{move || ctx.text(Msg::Library)}</button>
                <button class="button" on:click=move |_| ctx.go(Screen::Profile)>{move || ctx.text(Msg::Profile)}</button>
            </div>
        </main>
    }
}

/// The name of `challenge` and their best on `id`, as the library of `player` shows it.
async fn target_of(player: PlayerId, challenge: PlayerId, id: PassageId) -> Option<(String, Mark)> {
    let players = client::players().await.ok()?;
    let name = players.into_iter().find(|p| p.id == challenge)?.name;
    let library = client::library(id.domain, Some(player), id.lang)
        .await
        .ok()?;
    let row = library
        .articles
        .into_iter()
        .find(|row| row.qid == id.qid && row.lang == id.lang)?;
    let (_, _, mark) = row
        .categories
        .into_iter()
        .find(|&(category, _, _)| category == id.category)?;
    Some((String::from(name.as_str()), mark.challenge?))
}

/// The achievements this session earned, as a quiet list.
fn earned_list(ctx: Ctx, earned: Vec<Achievement>) -> Option<impl IntoView> {
    if earned.is_empty() {
        return None;
    }
    let items = earned
        .into_iter()
        .map(|achievement| {
            let Achievement { title, condition, .. } = achievement;
            view! {
                <li class="ach got">
                    <span class="ach-title">{move || String::from(i18n::localized(ctx.lang.get(), &title))}</span>
                    <span class="ach-condition">{move || String::from(i18n::localized(ctx.lang.get(), &condition))}</span>
                </li>
            }
        })
        .collect_view();
    Some(view! {
        <section class="earned-section">
            <h2>{move || ctx.text(Msg::NewAchievements)}</h2>
            <ul class="ach-list compact">{items}</ul>
        </section>
    })
}
