//! The Typologym web UI: a Leptos client-side app, built to WASM by trunk and served by the server as static files.
//!
//! One `Screen` signal selects what the page shows, and no router exists.
//! Every interface string comes from `i18n`, in German until a player is picked and in the player's language after.
//! The typing view renders only the cursor's paragraph per token, so the DOM of a passage stays small at any length.

#![no_std]

extern crate alloc;

mod app;
mod client;
mod code;
mod figures;
mod i18n;
mod layout;
mod library;
mod players;
mod prefs;
mod profile;
mod result;
mod runs;
mod typing_view;

use leptos::either::EitherOf7;
use leptos::prelude::*;

use crate::app::{Ctx, Screen};

#[component]
pub fn App() -> impl IntoView {
    let ctx = Ctx::new();
    let auto_pick = StoredValue::new(app::remembered());
    Effect::new(move || {
        let lang = ctx.lang.get();
        if let Some(root) = document().document_element() {
            _ = root.set_attribute("lang", lang.as_str());
        }
    });
    let show_header = Memo::new(move |_| ctx.screen.with(|s| *s != Screen::Players));
    view! {
        {move || show_header.get().then(|| untrack(move || app::header(ctx)))}
        {move || {
            let screen = ctx.screen.get();
            // Why: building a screen must not subscribe the screen switch to the signals it reads.
            untrack(move || match screen {
                Screen::Players => EitherOf7::A(players::screen(ctx, auto_pick)),
                Screen::Library => EitherOf7::B(library::screen(ctx)),
                Screen::Typing { id, from } => EitherOf7::C(app::typing_screen(ctx, id, from)),
                Screen::Result(result) => EitherOf7::D(result::screen(ctx, result)),
                Screen::Profile => EitherOf7::E(profile::screen(ctx)),
                Screen::Code => EitherOf7::F(code::home_page(ctx)),
                Screen::CodeProblem { domain, problem } => EitherOf7::G(code::problem_page(ctx, domain, problem)),
            })
        }}
    }
}
