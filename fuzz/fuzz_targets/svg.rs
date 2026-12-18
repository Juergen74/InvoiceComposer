//! SVG bytes → the controlled subset as paths: must return a graphic or an
//! error, never panic, hang or exhaust memory.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = composer_core::theme::VectorGraphic::from_svg(data);
});
