//! Choices this browser remembers across visits, in `localStorage`.

use alloc::string::String;

use leptos::prelude::window;

pub(crate) const DOMAIN: &str = "typologym.domain";
pub(crate) const TOPIC: &str = "typologym.topic";
pub(crate) const SORT: &str = "typologym.sort";

pub(crate) fn load(key: &str) -> Option<String> {
    let storage = window().local_storage().ok()??;
    storage.get_item(key).ok()?
}

pub(crate) fn save(key: &str, value: &str) {
    if let Ok(Some(storage)) = window().local_storage() {
        _ = storage.set_item(key, value);
    }
}
