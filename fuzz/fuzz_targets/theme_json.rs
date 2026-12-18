//! `theme.json` text → parsing and validation, without files: must return
//! a value or an error, never panic, hang or exhaust memory.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = composer_core::theme::Theme::check_json(text);
    }
});
