//! The typing view: static runs for every paragraph except the cursor's, and one signal per token for the cursor's paragraph.
//!
//! Keys arrive through one hidden textarea: an `input` event outside a composition and every `compositionend` drain its value, and `keydown` takes Enter, Escape, and Tab.
//! When the cursor leaves a paragraph, that paragraph renders once more as static runs with its error marks, and the next one renders per token.

use alloc::string::String;
use alloc::vec::Vec;

use corpus::{Lang, Passage, Style, Token};
use leptos::either::{Either, EitherOf3};
use leptos::prelude::*;
use leptos::wasm_bindgen::JsCast;
use leptos::{ev, html};
use typing::{Millis, Outcome, Session, Summary};

use crate::figures;
use crate::i18n::{Msg, text};
use crate::layout::{Block, Layout};
use crate::runs::{Tail, paragraph_runs};

/// How a typing session left the view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum End {
    /// The last typable token was typed.
    Completed(Summary),
    Stopped(Summary),
    /// Escape, with no record.
    Left,
}

/// The state of one token of the cursor's paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct TokenState {
    typed: bool,
    current: bool,
    error: bool,
    /// Counts wrong keys on the current token, so two flashes in a row restart the animation.
    flash: u8,
}

impl TokenState {
    const fn class(self, style: Style) -> &'static str {
        let base = match style {
            Style::Math => 0,
            Style::Break => 1,
            Style::Text | Style::Shown | Style::Skipped | Style::Section | Style::Subsection => 2,
        };
        if self.current {
            let odd = self.flash % 2 == 1;
            return match (self.flash, base, odd) {
                (0, 0, _) => "math cur",
                (0, 1, _) => "brk cur",
                (0, _, _) => "cur",
                (_, 0, true) => "math cur flash-a",
                (_, 0, false) => "math cur flash-b",
                (_, 1, true) => "brk cur flash-a",
                (_, 1, false) => "brk cur flash-b",
                (_, _, true) => "cur flash-a",
                (_, _, false) => "cur flash-b",
            };
        }
        const TABLE: [[[&str; 2]; 2]; 3] = [
            [["math", "math err"], ["math done", "math done err"]],
            [["brk", "brk err"], ["brk done", "brk done err"]],
            [["", "err"], ["done", "done err"]],
        ];
        TABLE[base][self.typed as usize][self.error as usize]
    }
}

fn now() -> Millis {
    let ms = window().performance().map_or(0.0, |p| p.now());
    Millis(if ms.is_finite() && ms > 0.0 {
        ms as u64
    } else {
        0
    })
}

/// The live numbers above the passage: `None` before the first key.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Live {
    wpm: f64,
    accuracy_permille: u32,
}

pub(crate) fn typing_view(
    passage: Passage,
    marathon: bool,
    lang: Signal<Lang>,
    on_end: Callback<End>,
    footer: impl IntoView + 'static,
) -> (
    impl IntoView,
    impl Fn() -> Option<Summary> + Copy + Send + Sync + 'static,
) {
    let layout = Layout::new(&passage);
    let session = StoredValue::new(Session::new(&passage));
    let first_block = session
        .with_value(Session::cursor)
        .and_then(|token| layout.block_of(token));
    let block_count = layout.blocks().len();
    let redraw: StoredValue<Vec<Trigger>> =
        StoredValue::new((0..block_count).map(|_| Trigger::new()).collect());
    let layout = StoredValue::new(layout);
    let passage = StoredValue::new(passage);
    let cursor_block = RwSignal::new(first_block);
    let active = Selector::new(move || cursor_block.get());
    let token_signals: StoredValue<Vec<RwSignal<TokenState>>> = StoredValue::new(Vec::new());
    let active_start = StoredValue::new(0_usize);
    let live = RwSignal::new(None::<Live>);
    let ended = StoredValue::new(false);
    let sink = NodeRef::<html::Textarea>::new();

    let finish = move |end: End| {
        if !ended.get_value() {
            ended.set_value(true);
            on_end.run(end);
        }
    };

    let stop = move || {
        if !marathon || ended.get_value() {
            return None;
        }
        let summary = session.with_value(|s| s.clone().stop(now()));
        if summary.counts.keystrokes() == 0 {
            return None;
        }
        ended.set_value(true);
        Some(summary)
    };

    let token_signal = move |token: usize| {
        let offset = token.checked_sub(active_start.get_value())?;
        token_signals.with_value(|signals| signals.get(offset).copied())
    };

    let feed = move |ch: char| {
        if ended.get_value() {
            return;
        }
        let at = now();
        let Some((before, outcome, after)) = session.try_update_value(|s| {
            let before = s.cursor();
            let outcome = s.input(ch, at);
            (before, outcome, s.cursor())
        }) else {
            return;
        };
        match outcome {
            Outcome::Correct | Outcome::Completed => {
                if let Some(signal) = before.and_then(token_signal) {
                    signal.update(|t| {
                        t.typed = true;
                        t.current = false;
                        t.flash = 0;
                    });
                }
                let to_block = after.and_then(|to| layout.with_value(|l| l.block_of(to)));
                if to_block == cursor_block.get_untracked() {
                    if let Some(signal) = after.and_then(token_signal) {
                        signal.update(|t| t.current = true);
                    }
                } else {
                    cursor_block.set(to_block);
                }
                request_animation_frame(keep_cursor_in_view);
            }
            Outcome::Wrong => {
                if let Some(signal) = before.and_then(token_signal) {
                    signal.update(|t| {
                        t.error = true;
                        t.flash = t.flash.wrapping_add(1).max(1);
                    });
                }
            }
            Outcome::Ignored => return,
        }
        let counts = session.with_value(|s| s.counts(at));
        live.set(Some(Live {
            wpm: counts.wpm(),
            accuracy_permille: figures::accuracy_permille(counts.typed, counts.errors),
        }));
        if outcome == Outcome::Completed {
            let summary = session.with_value(|s| s.clone().stop(at));
            finish(End::Completed(summary));
        }
    };

    // Takes whatever the field holds, feeds it, and clears it.
    let drain = move || {
        let Some(field) = sink.get_untracked() else {
            return;
        };
        let value = field.value();
        if value.is_empty() {
            return;
        }
        field.set_value("");
        let from = cursor_block.get_untracked();
        for ch in value.chars() {
            feed(if ch == '\r' { '\n' } else { ch });
        }
        // Why: `active` sees only the last block of one drain and misses every paragraph the drain passed through.
        layout.with_value(|l| {
            redraw.with_value(|redraw| {
                for block in l.passed(from, cursor_block.get_untracked()) {
                    if let Some(trigger) = redraw.get(block) {
                        trigger.notify();
                    }
                }
            });
        });
    };

    let on_input = move |ev: ev::Event| {
        let composing = ev
            .dyn_ref::<leptos::web_sys::InputEvent>()
            .is_some_and(leptos::web_sys::InputEvent::is_composing);
        if !composing {
            drain();
        }
    };
    let on_composition_end = move |_: ev::CompositionEvent| drain();
    let on_keydown = move |ev: ev::KeyboardEvent| {
        // Why: keyCode 229 marks a key the IME owns, and Enter then commits the composition.
        if ev.is_composing() || ev.key_code() == 229 {
            return;
        }
        match ev.key().as_str() {
            "Enter" => {
                ev.prevent_default();
                feed('\n');
            }
            "Escape" => {
                ev.prevent_default();
                match stop() {
                    Some(summary) => on_end.run(End::Stopped(summary)),
                    None => finish(End::Left),
                }
            }
            "Tab" => ev.prevent_default(),
            _ => {}
        }
    };
    let refocus = move |_: ev::MouseEvent| {
        if let Some(field) = sink.get_untracked() {
            _ = field.focus();
        }
    };
    Effect::new(move || {
        if let Some(field) = sink.get() {
            _ = field.focus();
        }
    });

    let blocks = (0..block_count)
        .map(|i| {
            let block = layout.with_value(|l| l.blocks().get(i).cloned());
            match block {
                Some(Block::Shown(token)) => {
                    let (style, shown) = passage.with_value(|p| match p.tokens().get(token) {
                        Some(Token::Show { text, style }) => (*style, text.clone()),
                        Some(Token::Type { ch, style }) => (*style, String::from(*ch)),
                        None => (Style::Skipped, String::new()),
                    });
                    EitherOf3::A(match style {
                        Style::Section => Either::Left(view! { <h2>{shown}</h2> }),
                        Style::Subsection => {
                            Either::Right(Either::Left(view! { <h3>{shown}</h3> }))
                        }
                        Style::Text
                        | Style::Math
                        | Style::Shown
                        | Style::Skipped
                        | Style::Break => Either::Right(Either::Right(
                            view! { <pre class="skip-block">{shown}</pre> },
                        )),
                    })
                }
                Some(Block::Paragraph(_)) => {
                    let active = active.clone();
                    let trigger = redraw.with_value(|redraw| redraw.get(i).copied());
                    EitherOf3::B(move || {
                        if let Some(trigger) = trigger {
                            trigger.track();
                        }
                        if active.selected(&Some(i)) {
                            Either::Left(active_paragraph(
                                session,
                                passage,
                                layout,
                                i,
                                token_signals,
                                active_start,
                            ))
                        } else {
                            Either::Right(static_paragraph(
                                session,
                                passage,
                                layout,
                                i,
                                cursor_block.get_untracked(),
                            ))
                        }
                    })
                }
                None => EitherOf3::C(()),
            }
        })
        .collect_view();

    let sink_el = view! {
        <textarea
            class="sink"
            node_ref=sink
            autocomplete="off"
            autocapitalize="off"
            spellcheck="false"
            aria-label="typing input"
            on:input=on_input
            on:compositionend=on_composition_end
            on:keydown=on_keydown
        ></textarea>
    }
    .attr("autocorrect", "off");

    let message = move |msg| text(lang.get(), msg);
    let view = view! {
        <main class="typing" on:click=refocus>
            {sink_el}
            <div class="stats">
                {move || match live.get() {
                    Some(l) => Either::Left(view! {
                        <span class="stat"><b>{figures::wpm(l.wpm)}</b>" "{message(Msg::Wpm)}</span>
                        <span class="stat"><b>{figures::percent(l.accuracy_permille, lang.get())}</b>" "{message(Msg::Accuracy)}</span>
                    }),
                    None => Either::Right(view! { <span class="stat start">{message(Msg::StartHint)}</span> }),
                }}
                <span class="hint">{move || message(if marathon { Msg::EscStops } else { Msg::EscLeaves })}</span>
            </div>
            <article class="passage" id="passage">{blocks}</article>
            <footer class="attribution">{footer}</footer>
        </main>
    };
    (view, stop)
}

pub(crate) fn focus_input() {
    let field = document()
        .query_selector("textarea.sink")
        .ok()
        .flatten()
        .and_then(|el| el.dyn_into::<leptos::web_sys::HtmlElement>().ok());
    if let Some(field) = field {
        _ = field.focus();
    }
}

fn static_paragraph(
    session: StoredValue<Session>,
    passage: StoredValue<Passage>,
    layout: StoredValue<Layout>,
    i: usize,
    cursor: Option<usize>,
) -> impl IntoView {
    let range = layout.with_value(|l| l.range(i)).unwrap_or_default();
    let (runs, tail) = session.with_value(|s| {
        passage.with_value(|p| {
            let tokens = p.tokens().get(range.clone()).unwrap_or_default();
            paragraph_runs(tokens, |t| s.had_error(range.start + t))
        })
    });
    let typed = cursor.is_none_or(|c| i < c);
    let mut class = String::from(if typed { "para done" } else { "para" });
    class.push_str(match tail {
        Tail::None => "",
        Tail::Break => " brk-tail",
        Tail::BreakError => " brk-tail brk-err",
    });
    let spans = runs.iter().filter(|r| !r.is_plain()).count();
    let children = runs
        .into_iter()
        .map(|r| {
            if r.is_plain() {
                Either::Left(r.text)
            } else {
                let class = r.class();
                Either::Right(view! { <span class=class>{r.text}</span> })
            }
        })
        .collect_view();
    view! { <p class=class data-spans=spans>{children}</p> }
}

fn active_paragraph(
    session: StoredValue<Session>,
    passage: StoredValue<Passage>,
    layout: StoredValue<Layout>,
    i: usize,
    token_signals: StoredValue<Vec<RwSignal<TokenState>>>,
    active_start: StoredValue<usize>,
) -> impl IntoView {
    let range = layout.with_value(|l| l.range(i)).unwrap_or_default();
    let tokens: Vec<Token> =
        passage.with_value(|p| p.tokens().get(range.clone()).unwrap_or_default().to_vec());
    let signals: Vec<RwSignal<TokenState>> = session.with_value(|s| {
        let cursor = s.cursor();
        range
            .clone()
            .map(|t| {
                RwSignal::new(TokenState {
                    typed: cursor.is_none_or(|c| t < c),
                    current: cursor == Some(t),
                    error: s.had_error(t),
                    flash: 0,
                })
            })
            .collect()
    });
    active_start.set_value(range.start);
    token_signals.set_value(signals.clone());
    let spans = tokens.len();
    let children = tokens
        .into_iter()
        .zip(signals)
        .map(|(token, signal)| match token {
            Token::Type { ch, style } => {
                let shown = if style == Style::Break { '↵' } else { ch };
                Either::Left(view! { <span class=move || signal.get().class(style)>{shown}</span> })
            }
            Token::Show { text, .. } => Either::Right(view! { <span class="skip">{text}</span> }),
        })
        .collect_view();
    view! { <p class="para active" data-spans=spans>{children}</p> }
}

/// Scrolls the window so the cursor stays near 40 % of the viewport height.
fn keep_cursor_in_view() {
    let Ok(Some(cur)) = document().query_selector("#passage .cur") else {
        return;
    };
    let top = cur.get_bounding_client_rect().top();
    let height = window()
        .inner_height()
        .ok()
        .and_then(|h| h.as_f64())
        .unwrap_or(800.0);
    if top > height * 0.5 || top < 0.0 {
        window().scroll_by_with_x_and_y(0.0, top - height * 0.4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flash_alternates_so_the_animation_restarts() {
        let mut t = TokenState {
            current: true,
            ..TokenState::default()
        };
        for style in [Style::Text, Style::Math, Style::Break] {
            t.flash = 1;
            let a = t.class(style);
            t.flash = 2;
            assert_ne!(a, t.class(style));
            assert!(a.contains("cur") && t.class(style).contains("cur"));
        }
    }
}
