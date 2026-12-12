//! The result of one session: its numbers, a calm personal-best mark, the leaderboard of the passage, and the ways on.

use alloc::string::String;
use alloc::vec::Vec;

use api::AttemptResult;
use corpus::Category;
use leptos::either::{Either, EitherOf3};
use leptos::prelude::*;

use crate::app::{Ctx, Screen, category_name};
use crate::client;
use crate::figures;
use crate::i18n::Msg;
use crate::players::muted;

pub(crate) fn screen(ctx: Ctx, result: AttemptResult) -> impl IntoView {
    let AttemptResult {
        attempt,
        personal_best,
        previous_best_wpm,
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
    let again = NodeRef::<leptos::html::Button>::new();
    Effect::new(move || {
        if let Some(button) = again.get() {
            _ = button.focus();
        }
    });

    let permille = figures::accuracy_permille(attempt.counts.typed, attempt.counts.errors);
    let elapsed = attempt.counts.elapsed;
    let wpm = attempt.wpm;

    let completed = attempt.completed;
    let (first, last) = (attempt.start_paragraph, attempt.end_paragraph);
    let continue_from = (marathon && !completed).then_some(last);

    let best_line = move || {
        let wpm_unit = ctx.t(Msg::Wpm);
        if marathon {
            let state = ctx.t(if completed {
                Msg::Completed
            } else {
                Msg::Stopped
            });
            let covered = alloc::format!(
                "{} {}–{}",
                ctx.t(Msg::Paragraphs),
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
                <p class="pb">{ctx.t(Msg::PersonalBest)}</p>
                <p class="muted">{alloc::format!("{} {} {wpm_unit}", ctx.t(Msg::PreviousBest), figures::wpm(prev))}</p>
            }),
            (true, None) => EitherOf3::B(view! {
                <p class="pb">{ctx.t(Msg::PersonalBest)}</p>
                <p class="muted">{ctx.t(Msg::FirstTry)}</p>
            }),
            (false, prev) => EitherOf3::C(prev.map(|prev| view! {
                <p class="muted">{alloc::format!("{} {} {wpm_unit}", ctx.t(Msg::Best), figures::wpm(prev))}</p>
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
                                <span class="board-wpm">{figures::wpm(entry.wpm)}" "{move || ctx.t(Msg::Wpm)}</span>
                                <span class="board-acc">{move || figures::percent(permille, ctx.lang.get())}</span>
                            </li>
                        }
                    })
                    .collect_view()}
            </ol>
        }),
    };

    let title = attempt.title.clone();
    view! {
        <main class="page result">
            <p class="eyebrow">{title}" · "{move || category_name(ctx, id.category)}</p>
            <div class="figures">
                <div class="figure">
                    <b>{figures::wpm(wpm)}</b>
                    <span>{move || ctx.t(Msg::Wpm)}</span>
                </div>
                <div class="figure">
                    <b>{move || figures::percent(permille, ctx.lang.get())}</b>
                    <span>{move || ctx.t(Msg::Accuracy)}</span>
                </div>
                <div class="figure">
                    <b>{figures::clock(elapsed)}</b>
                    <span>{move || ctx.t(Msg::Time)}</span>
                </div>
            </div>
            <div class="best-line">{best_line}</div>
            {(!marathon).then(|| view! {
                <section class="board-section">
                    <h2>{move || ctx.t(Msg::Leaderboard)}</h2>
                    {leaderboard}
                </section>
            })}
            <div class="actions">
                <button class="button primary" node_ref=again on:click=move |_| ctx.go(Screen::Typing { id, from: continue_from })>
                    {move || match continue_from {
                        Some(from) => alloc::format!("{} {}", ctx.t(Msg::ContinueFrom), from.get().saturating_add(1)),
                        None => String::from(ctx.t(Msg::Again)),
                    }}
                </button>
                <button class="button" on:click=move |_| ctx.go(Screen::Library)>{move || ctx.t(Msg::Library)}</button>
                <button class="button" on:click=move |_| ctx.go(Screen::Profile)>{move || ctx.t(Msg::Profile)}</button>
            </div>
        </main>
    }
}
