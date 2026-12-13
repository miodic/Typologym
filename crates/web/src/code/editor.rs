//! The code editor: a transparent textarea over a highlighted `<pre>` in the same font, size, and padding, scrolled together.
//!
//! The `<pre>` holds one `<span>` per source line; an edit re-renders only the lines between the unchanged head and tail.
//! The textarea owns the text, the caret, and the undo stack; Tab, Shift+Tab, and Enter go through `edit`, and nothing completes or closes brackets.

use alloc::string::String;
use alloc::vec::Vec;

use leptos::prelude::*;
use leptos::wasm_bindgen::{JsCast, JsValue};
use leptos::web_sys::js_sys::{Function, Reflect};
use leptos::web_sys::{Element, HtmlTextAreaElement};
use leptos::{ev, html};

use super::edit::{self, Edit, byte_to_utf16, utf16_to_byte};
use super::highlight::{self, Line};

/// The editor's view and a handle on its current source.
pub(crate) fn editor(
    starter: &str,
    label: Signal<&'static str>,
    on_edit: Callback<()>,
    on_submit: Callback<()>,
) -> (impl IntoView + use<>, StoredValue<String>) {
    let field = NodeRef::<html::Textarea>::new();
    let pre = NodeRef::<html::Pre>::new();
    let code = NodeRef::<html::Code>::new();
    let source = StoredValue::new(String::from(starter));
    let shown_lines = StoredValue::new(Vec::<Line>::new());
    let line_elements = StoredValue::new_local(Vec::<Element>::new());

    let sync_scroll = move || {
        if let (Some(field), Some(pre)) = (field.get_untracked(), pre.get_untracked()) {
            pre.set_scroll_top(field.scroll_top());
            pre.set_scroll_left(field.scroll_left());
        }
    };

    let render = move || {
        let Some(code) = code.get_untracked() else {
            return;
        };
        if shown_lines.with_value(Vec::is_empty) {
            // Why: a rebuilt view reuses the `<code>` element of the editor it replaces.
            code.set_text_content(None);
        }
        let lines = source.with_value(|s| highlight::lines(s));
        let splice = shown_lines.with_value(|old| highlight::splice(old, &lines));
        let mut spans = Vec::new();
        let mut html = String::new();
        line_elements.update_value(|elements| {
            let end = (splice.at + splice.remove).min(elements.len());
            for gone in elements.drain(splice.at.min(end)..end) {
                gone.remove();
            }
            let before: Option<leptos::web_sys::Node> =
                elements.get(splice.at).map(|e| e.clone().into());
            let fresh: Vec<Element> = lines
                .get(splice.insert.clone())
                .unwrap_or_default()
                .iter()
                .filter_map(|line| {
                    let element = document().create_element("span").ok()?;
                    spans.clear();
                    html.clear();
                    highlight::tokenize(&line.text, line.state, &mut spans);
                    highlight::push_html(&line.text, &spans, &mut html);
                    // Why: the newline in every line span keeps an empty last line as tall as the textarea's.
                    html.push('\n');
                    element.set_inner_html(&html);
                    code.insert_before(&element, before.as_ref()).ok()?;
                    Some(element)
                })
                .collect();
            let at = splice.at.min(elements.len());
            elements.splice(at..at, fresh);
        });
        shown_lines.set_value(lines);
        sync_scroll();
    };

    Effect::new(move || {
        if code.get().is_some() {
            render();
        }
    });

    let after_input = move || {
        let Some(field) = field.get_untracked() else {
            return;
        };
        source.set_value(field.value());
        render();
        on_edit.run(());
    };

    let on_keydown = move |ev: ev::KeyboardEvent| {
        // Why: keyCode 229 marks a key the IME owns.
        if ev.is_composing() || ev.key_code() == 229 {
            return;
        }
        let Some(field) = field.get_untracked() else {
            return;
        };
        let key = ev.key();
        if key == "Enter" && (ev.ctrl_key() || ev.meta_key()) {
            ev.prevent_default();
            on_submit.run(());
            return;
        }
        let text = field.value();
        let selection = selection(&field, &text);
        let change = match key.as_str() {
            "Tab" if ev.shift_key() => edit::shift_tab(&text, selection),
            "Tab" => Some(edit::tab(&text, selection)),
            "Enter" => Some(edit::enter(&text, selection)),
            _ => return,
        };
        ev.prevent_default();
        if let Some(change) = change
            && !apply(&field, &text, &change)
        {
            after_input();
        }
    };

    let input = view! {
            <textarea
                class="editor-input"
                node_ref=field
                prop:value=String::from(starter)
                wrap="off"
                spellcheck="false"
                autocomplete="off"
                autocapitalize="off"
                aria-label=move || label.get()
                on:input=move |_| after_input()
                on:keydown=on_keydown
                on:scroll=move |_| sync_scroll()
            ></textarea>
    }
    .attr("autocorrect", "off");
    let view = view! {
        <div class="editor">
            <pre class="editor-hl" aria-hidden="true" node_ref=pre><code node_ref=code></code></pre>
            {input}
        </div>
    };
    (view, source)
}

/// The textarea's selection as byte offsets into `text`.
fn selection(field: &HtmlTextAreaElement, text: &str) -> core::ops::Range<usize> {
    let start = field.selection_start().ok().flatten().unwrap_or(0);
    let end = field.selection_end().ok().flatten().unwrap_or(start);
    utf16_to_byte(text, start)..utf16_to_byte(text, end)
}

/// Applies `change` to the field, and returns whether the field fired its own `input` event.
fn apply(field: &HtmlTextAreaElement, text: &str, change: &Edit) -> bool {
    let start = byte_to_utf16(text, change.replace.start);
    let end = byte_to_utf16(text, change.replace.end);
    _ = field.set_selection_range(start, end);
    let fired = insert_text(&change.insert);
    if !fired {
        _ = field.set_range_text_with_start_and_end(&change.insert, start, end);
    }
    let text = field.value();
    _ = field.set_selection_range(
        byte_to_utf16(&text, change.select.start),
        byte_to_utf16(&text, change.select.end),
    );
    fired
}

/// Replaces the selection of the focused field with `text` through `document.execCommand`, and returns whether the command ran.
fn insert_text(text: &str) -> bool {
    let document = document();
    // Why: `execCommand` is the only edit that keeps the browser's undo stack and `web-sys` binds it only behind a feature this crate lacks.
    let Ok(command) = Reflect::get(&document, &JsValue::from_str("execCommand")) else {
        return false;
    };
    let Ok(command) = command.dyn_into::<Function>() else {
        return false;
    };
    command
        .call3(
            &document,
            &JsValue::from_str("insertText"),
            &JsValue::FALSE,
            &JsValue::from_str(text),
        )
        .ok()
        .and_then(|done| done.as_bool())
        .unwrap_or(false)
}
