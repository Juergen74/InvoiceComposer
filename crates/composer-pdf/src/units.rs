//! The one conversion from display-list geometry to PDF user space
//! (`docs/ARCHITECTURE.md` §6.1): millimetres with the origin top left and y
//! down become points with the origin bottom left and y up.
//!
//! Every number written to the PDF goes through [`quantise`], so the file
//! depends only on integer inputs and correctly rounded IEEE operations
//! (guarantee G1), and no value is ever printed in exponent notation.

use composer_core::display::{Length, Point};

/// Points per micrometre: 72 pt per inch, 25 400 µm per inch.
const PT_PER_UM: f64 = 72.0 / 25_400.0;

/// A page's coordinate system.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PageSpace {
    height: Length,
}

impl PageSpace {
    pub(crate) fn new(height: Length) -> Self {
        Self { height }
    }

    /// A display-list point in PDF user space.
    pub(crate) fn point(self, point: Point) -> (f32, f32) {
        (
            length(point.x),
            quantise(
                f64::from(self.height.um()) - f64::from(point.y.um()),
                PT_PER_UM,
            ),
        )
    }
}

/// A length in points.
pub(crate) fn length(length: Length) -> f32 {
    quantise(f64::from(length.um()), PT_PER_UM)
}

/// `value × factor`, rounded to 1/10 000 and returned as `f32`. Zero is
/// always positive zero.
pub(crate) fn quantise(value: f64, factor: f64) -> f32 {
    let rounded = (value * factor * 10_000.0).round() / 10_000.0;
    if rounded == 0.0 { 0.0 } else { rounded as f32 }
}

/// An 8-bit colour channel as a PDF colour component (0–1).
pub(crate) fn channel(value: u8) -> f32 {
    quantise(f64::from(value), 1.0 / 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a4_is_595_by_842_points() {
        assert_eq!(length(Length::from_um(210_000)), 595.2756);
        assert_eq!(length(Length::from_um(297_000)), 841.8898);
        let space = PageSpace::new(Length::from_um(297_000));
        assert_eq!(
            space.point(Point::new(Length::ZERO, Length::from_um(297_000))),
            (0.0, 0.0)
        );
        assert_eq!(
            space.point(Point::new(Length::from_um(25_400), Length::ZERO)),
            (72.0, 841.8898)
        );
    }

    #[test]
    fn quantised_values_are_never_negative_zero_or_tiny() {
        assert_eq!(quantise(-0.000_01, 1.0).to_bits(), 0.0f32.to_bits());
        assert_eq!(channel(255), 1.0);
        assert_eq!(channel(0), 0.0);
        assert_eq!(channel(128), 0.502);
    }
}
