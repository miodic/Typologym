//! "Who's typing?": the players of this installation, and a field to add one.

use alloc::string::String;

use leptos::either::EitherOf3;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::app::Ctx;
use crate::client::{self, Failure};
use crate::i18n::Msg;

pub(crate) fn screen(ctx: Ctx, auto_pick: StoredValue<Option<String>>) -> impl IntoView {
    let list = LocalResource::new(client::players);
    let name = RwSignal::new(String::new());
    let failure = RwSignal::new(None::<Failure>);
    let busy = RwSignal::new(false);

    // The browser's last player enters directly, once per page load.
    Effect::new(move || {
        let Some(Ok(players)) = list.get() else {
            return;
        };
        let Some(wanted) = auto_pick.get_value() else {
            return;
        };
        auto_pick.set_value(None);
        let wanted = wanted.to_lowercase();
        if let Some(player) = players
            .into_iter()
            .find(|p| p.name.as_str().to_lowercase() == wanted)
        {
            ctx.pick(player);
        }
    });

    let add = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        if busy.get_untracked() {
            return;
        }
        let wanted = name.get_untracked();
        busy.set(true);
        spawn_local(async move {
            match client::create_player(wanted).await {
                Ok(player) => ctx.pick(player),
                Err(f) => {
                    failure.set(Some(f));
                    busy.set(false);
                }
            }
        });
    };

    let buttons = move || match list.get() {
        None => EitherOf3::A(muted(ctx, Msg::Loading)),
        Some(Err(f)) => EitherOf3::B(view! { <p class="error">{move || ctx.failure_text(f)}</p> }),
        Some(Ok(players)) if players.is_empty() => EitherOf3::A(muted(ctx, Msg::NobodyYet)),
        Some(Ok(players)) => EitherOf3::C(view! {
            <ul class="player-list">
                {players
                    .into_iter()
                    .map(|player| {
                        let label = String::from(player.name.as_str());
                        let initial = label.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default();
                        view! {
                            <li>
                                <button class="player-button" on:click=move |_| ctx.pick(player.clone())>
                                    <span class="initial" aria-hidden="true">{initial}</span>
                                    <span class="player-label">{label}</span>
                                </button>
                            </li>
                        }
                    })
                    .collect_view()}
            </ul>
        }),
    };

    view! {
        <main class="page players">
            <h1 class="wordmark">"Typologym"</h1>
            <h2 class="who-title">{move || ctx.text(Msg::WhoIsTyping)}</h2>
            {buttons}
            <form class="add-player" on:submit=add>
                <input
                    class="field"
                    type="text"
                    maxlength="64"
                    autocomplete="off"
                    placeholder=move || ctx.text(Msg::NewName)
                    aria-label=move || ctx.text(Msg::NewName)
                    prop:value=move || name.get()
                    on:input=move |ev| {
                        name.set(event_target_value(&ev));
                        failure.set(None);
                    }
                />
                <button class="button primary" type="submit" disabled=move || busy.get() || name.with(|n| n.trim().is_empty())>
                    {move || ctx.text(Msg::Add)}
                </button>
            </form>
            {move || failure.get().map(|f| view! { <p class="error">{move || ctx.failure_text(f)}</p> })}
        </main>
    }
}

/// One line of quiet text in the current language.
pub(crate) fn muted(ctx: Ctx, msg: Msg) -> impl IntoView {
    view! { <p class="muted">{move || ctx.text(msg)}</p> }
}
