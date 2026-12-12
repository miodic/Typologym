//! The app shell: the screen signal, the player and language state, the header, and the typing screen.

use alloc::string::{String, ToString};

use api::{
    AttemptResult, CodeDomainId, NewAttempt, PassageId, PassageResponse, Player, PlayerId,
    ProblemId,
};
use corpus::{CC_BY_SA_4_0, Category, Lang, ParagraphIdx, Revision};
use leptos::either::{Either, EitherOf3};
use leptos::prelude::*;
use leptos::task::spawn_local;
use typing::Summary;

use crate::client::{self, Failure};
use crate::i18n::{self, Msg, text};
use crate::typing_view::{End, focus_input, typing_view};

/// What the page shows; one signal holds it, and no URL routing exists.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Screen {
    Players,
    Library,
    Typing {
        id: PassageId,
        from: Option<ParagraphIdx>,
    },
    Result(AttemptResult),
    Profile,
    Code,
    CodeProblem {
        domain: CodeDomainId,
        problem: ProblemId,
    },
}

impl Screen {
    /// Whether the screen belongs to the code section.
    const fn is_code(&self) -> bool {
        matches!(self, Self::Code | Self::CodeProblem { .. })
    }

    /// Whether the screen belongs to the typing section.
    const fn is_typing(&self) -> bool {
        matches!(self, Self::Library | Self::Typing { .. } | Self::Result(_))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Exit {
    To(Screen),
    SwitchPlayer,
}

/// The state every screen reads: all signals, so the struct is `Copy`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ctx {
    pub(crate) lang: RwSignal<Lang>,
    pub(crate) player: RwSignal<Option<Player>>,
    pub(crate) screen: RwSignal<Screen>,
    pub(crate) notice: RwSignal<Option<Msg>>,
    pub(crate) exit_guard: StoredValue<Option<Callback<Exit, bool>>>,
}

impl Ctx {
    pub(crate) fn new() -> Self {
        Self {
            lang: RwSignal::new(Lang::De),
            player: RwSignal::new(None),
            screen: RwSignal::new(Screen::Players),
            notice: RwSignal::new(None),
            exit_guard: StoredValue::new(None),
        }
    }

    /// The text of `msg` in the current language, tracked.
    pub(crate) fn text(self, msg: Msg) -> &'static str {
        text(self.lang.get(), msg)
    }

    pub(crate) fn go(self, screen: Screen) {
        self.notice.set(None);
        self.screen.set(screen);
        window().scroll_to_with_x_and_y(0.0, 0.0);
    }

    pub(crate) fn exit(self, exit: Exit) {
        let guard = self.exit_guard.get_value();
        if guard.and_then(|guard| guard.try_run(exit.clone())) == Some(true) {
            return;
        }
        self.take(exit);
    }

    pub(crate) fn take(self, exit: Exit) {
        match exit {
            Exit::To(screen) => self.go(screen),
            Exit::SwitchPlayer => self.switch_player(),
        }
    }

    pub(crate) fn pick(self, player: Player) {
        remember(Some(player.name.as_str()));
        self.lang.set(player.lang);
        self.player.set(Some(player));
        self.go(Screen::Library);
    }

    fn switch_player(self) {
        remember(None);
        self.player.set(None);
        self.lang.set(Lang::De);
        self.go(Screen::Players);
    }

    /// Switches the interface and the passages to `lang`, and stores it for the player.
    pub(crate) fn set_lang(self, lang: Lang) {
        let previous = self.lang.get_untracked();
        if previous == lang {
            return;
        }
        self.notice.set(None);
        self.show_lang(lang);
        let Some(id) = self.player_id() else {
            return;
        };
        spawn_local(async move {
            let Err(failure) = client::set_lang(id, lang).await else {
                return;
            };
            leptos::logging::warn!("set_lang failed player={id} lang={lang} failure={failure:?}");
            if self.player_id() == Some(id) && self.lang.get_untracked() == lang {
                self.show_lang(previous);
                self.notice.set(Some(Msg::LangNotSaved));
            }
        });
    }

    fn show_lang(self, lang: Lang) {
        self.lang.set(lang);
        self.player.update(|p| {
            if let Some(p) = p {
                p.lang = lang;
            }
        });
    }

    fn player_id(self) -> Option<PlayerId> {
        self.player.with_untracked(|p| p.as_ref().map(|p| p.id))
    }

    pub(crate) fn failure_text(self, failure: Failure) -> &'static str {
        let lang = self.lang.get();
        match failure {
            Failure::Api(code) => i18n::error_text(lang, code),
            Failure::Network => text(lang, Msg::ErrNetwork),
            Failure::Unexpected => text(lang, Msg::ErrUnexpected),
        }
    }
}

const REMEMBERED: &str = "typologym.player";

/// The name of the player this browser picked last.
pub(crate) fn remembered() -> Option<String> {
    let storage = window().local_storage().ok()??;
    storage.get_item(REMEMBERED).ok()?
}

fn remember(name: Option<&str>) {
    let Ok(Some(storage)) = window().local_storage() else {
        return;
    };
    _ = match name {
        Some(name) => storage.set_item(REMEMBERED, name),
        None => storage.remove_item(REMEMBERED),
    };
}

pub(crate) fn header(ctx: Ctx) -> impl IntoView {
    let name = move || {
        ctx.player
            .with(|p| p.as_ref().map(|p| String::from(p.name.as_str())))
            .unwrap_or_default()
    };
    let current = move |s: Screen| ctx.screen.with(|now| *now == s);
    let lang_button = move |lang: Lang, label: &'static str| {
        view! {
            <button
                class="lang-option"
                aria-pressed=move || (ctx.lang.get() == lang).to_string()
                on:click=move |_| {
                    ctx.set_lang(lang);
                    focus_input();
                }
            >
                {label}
            </button>
        }
    };
    view! {
        <header class="top">
            <button class="brand" on:click=move |_| ctx.exit(Exit::To(Screen::Library))>"Typologym"</button>
            <div class="lang mode" role="group">
                <button class="lang-option" aria-pressed=move || ctx.screen.with(Screen::is_typing).to_string() on:click=move |_| ctx.exit(Exit::To(Screen::Library))>
                    {move || ctx.text(Msg::Typing)}
                </button>
                <button class="lang-option" aria-pressed=move || ctx.screen.with(Screen::is_code).to_string() on:click=move |_| ctx.exit(Exit::To(Screen::Code))>
                    {move || ctx.text(Msg::Code)}
                </button>
            </div>
            <nav class="nav">
                <button class="nav-link" aria-current=move || current(Screen::Library).then_some("page") on:click=move |_| ctx.exit(Exit::To(Screen::Library))>
                    {move || ctx.text(Msg::Library)}
                </button>
                <button class="nav-link" aria-current=move || current(Screen::Profile).then_some("page") on:click=move |_| ctx.exit(Exit::To(Screen::Profile))>
                    {move || ctx.text(Msg::Profile)}
                </button>
            </nav>
            <div class="who">
                <button class="player-name" title=move || ctx.text(Msg::SwitchPlayer) on:click=move |_| ctx.exit(Exit::SwitchPlayer)>
                    {name}
                </button>
                <div class="lang" role="group" aria-label=move || ctx.text(Msg::Language)>
                    {lang_button(Lang::De, "DE")}
                    {lang_button(Lang::En, "EN")}
                </div>
            </div>
        </header>
        {move || ctx.notice.get().map(|msg| view! { <p class="notice" role="status">{move || ctx.text(msg)}</p> })}
    }
}

/// The license deed for the corpus license, in the interface language.
pub(crate) fn license_url(license: &str, lang: Lang) -> Option<&'static str> {
    (license == CC_BY_SA_4_0).then_some(match lang {
        Lang::De => "https://creativecommons.org/licenses/by-sa/4.0/deed.de",
        Lang::En => "https://creativecommons.org/licenses/by-sa/4.0/deed.en",
    })
}

/// The link to the exact revision the passage came from, built from the article URL `https://<host>/wiki/<title>`.
pub(crate) fn revision_url(url: &str, revision: Revision) -> String {
    match url.split_once("/wiki/") {
        Some((host, title)) => alloc::format!("{host}/w/index.php?title={title}&oldid={revision}"),
        None => String::from(url),
    }
}

/// The state of a finished session on its way to the server.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Saving {
    Idle,
    Busy,
    Failed(Failure),
}

#[derive(Debug, Clone, PartialEq)]
enum After {
    Result,
    Take(Exit),
}

pub(crate) fn typing_screen(ctx: Ctx, id: PassageId, from: Option<ParagraphIdx>) -> impl IntoView {
    let loaded = LocalResource::new(move || client::passage(id, from));
    let saving = RwSignal::new(Saving::Idle);
    let pending = StoredValue::new(None::<(NewAttempt, After)>);

    let send = move || {
        let Some((attempt, after)) = pending.get_value() else {
            return;
        };
        saving.set(Saving::Busy);
        spawn_local(async move {
            let answer = client::record(attempt).await;
            // Why: the player can leave the typing screen while the save runs.
            if saving.is_disposed() {
                return;
            }
            match (answer, after) {
                (Ok(result), After::Result) => ctx.go(Screen::Result(result)),
                (Ok(_), After::Take(exit)) => ctx.take(exit),
                (Err(failure), _) => saving.set(Saving::Failed(failure)),
            }
        });
    };

    let typing = move |response: PassageResponse| {
        let PassageResponse {
            title,
            url,
            revision,
            license,
            passage,
            ..
        } = response;
        let start_paragraph = passage.first_paragraph();
        let player = ctx.player_id();
        let record = move |summary: Summary, after: After| {
            let Some(player) = player else {
                return false;
            };
            pending.set_value(Some((
                NewAttempt {
                    player,
                    passage: id,
                    revision,
                    counts: summary.counts,
                    completed: summary.completed,
                    start_paragraph,
                    end_paragraph: summary.paragraph_reached,
                },
                after,
            )));
            send();
            true
        };
        let on_end = Callback::new(move |end: End| match end {
            End::Completed(summary) | End::Stopped(summary) => {
                if !record(summary, After::Result) {
                    ctx.go(Screen::Players);
                }
            }
            End::Left => ctx.go(Screen::Library),
        });
        let lang = Signal::derive(move || ctx.lang.get());
        let footer = view! {
                {move || ctx.text(Msg::AdaptedFrom)}
                <a href=revision_url(&url, revision) target="_blank" rel="noopener noreferrer">{title}</a>
                ", "
                {
                    let license = license.clone();
                    move || match license_url(&license, ctx.lang.get()) {
                        Some(href) => Either::Left(view! { <a href=href target="_blank" rel="noopener noreferrer">{license.clone()}</a> }),
                        None => Either::Right(license.clone()),
                    }
                }
        };
        let marathon = id.category == Category::Marathon;
        let (view, stop) = typing_view(passage, marathon, lang, on_end, footer);
        ctx.exit_guard
            .set_value(Some(Callback::new(move |exit: Exit| {
                stop().is_some_and(|summary| record(summary, After::Take(exit)))
            })));
        view
    };

    view! {
        {move || match loaded.get() {
            None => EitherOf3::A(view! { <p class="page loading">{text(ctx.lang.get_untracked(), Msg::Loading)}</p> }),
            Some(Ok(response)) => EitherOf3::B(untrack(move || typing(response))),
            Some(Err(failure)) => EitherOf3::C(view! {
                <main class="page">
                    <p class="error">{move || ctx.failure_text(failure)}</p>
                    <button class="button" on:click=move |_| ctx.go(Screen::Library)>{move || ctx.text(Msg::Library)}</button>
                </main>
            }),
        }}
        {move || match saving.get() {
            Saving::Idle => None,
            Saving::Busy => Some(Either::Left(view! { <div class="saving">{move || ctx.text(Msg::Saving)}</div> })),
            Saving::Failed(failure) => Some(Either::Right(view! {
                <div class="saving failed">
                    <p class="error">{move || ctx.failure_text(failure)}</p>
                    <button class="button primary" on:click=move |_| send()>{move || ctx.text(Msg::Retry)}</button>
                    <button class="button" on:click=move |_| ctx.go(Screen::Library)>{move || ctx.text(Msg::Library)}</button>
                </div>
            })),
        }}
    }
}

/// The name of a length category in the current language.
pub(crate) fn category_name(ctx: Ctx, category: Category) -> &'static str {
    ctx.text(i18n::category(category))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revision_url_names_the_revision() {
        assert_eq!(
            revision_url(
                "https://de.wikipedia.org/wiki/Schwarzes_Loch",
                Revision::from(42)
            ),
            "https://de.wikipedia.org/w/index.php?title=Schwarzes_Loch&oldid=42"
        );
        assert_eq!(
            revision_url("https://example.org/x", Revision::from(1)),
            "https://example.org/x"
        );
    }
}
