//! The length unit shared by text measurement and the display list.
//!
//! A separate module so that `text` (which measures) and `display` (which
//! stores positions) can both use it without importing each other.

use serde::{Deserialize, Serialize};

/// A length on the 1/1000 mm grid. Geometry only, never money.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Length(i32);

impl Length {
    /// Zero.
    pub const ZERO: Self = Self(0);

    /// From whole micrometres.
    pub const fn from_um(micrometres: i32) -> Self {
        Self(micrometres)
    }

    /// Whole micrometres.
    pub const fn um(self) -> i32 {
        self.0
    }

    /// Millimetres, for back ends that need a float.
    pub fn to_mm(self) -> f64 {
        f64::from(self.0) / 1000.0
    }
}
