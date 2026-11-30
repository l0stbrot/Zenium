// Sprache der Oberfläche. Die Module (Glas, Media) haben je ein eigenes Flag, das hier mitgesetzt wird.

use crate::system::Lang;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);
static CHOICE: AtomicU8 = AtomicU8::new(0);

pub fn set(l: Lang) {
    let en = crate::system::is_english(l);
    ENGLISH.store(en, Ordering::Relaxed);
    CHOICE.store(match l { Lang::Auto => 0, Lang::De => 1, Lang::En => 2 }, Ordering::Relaxed);
    zenium_glass::set_english(en);
    zenium_media::set_english(en);
}

pub fn choice() -> Lang {
    match CHOICE.load(Ordering::Relaxed) {
        1 => Lang::De,
        2 => Lang::En,
        _ => Lang::Auto,
    }
}

pub fn en() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Text in der eingestellten Sprache.
pub fn t(de: &'static str, en_: &'static str) -> &'static str {
    if en() { en_ } else { de }
}
