//! The land, as seen by subsystems that only need to ask how high it is.

/// Height of the sea, in metres. Land below it is under water.
pub const SEA_LEVEL: f32 = 0.0;

/// Plan coordinates are metres: `x` east, `z` south. Heights are metres above the sea.
pub trait Ground {
    fn height(&self, x: f64, z: f64) -> f32;

    fn is_water(&self, x: f64, z: f64) -> bool {
        self.height(x, z) < SEA_LEVEL
    }

    /// Rise over run of the steepest direction at a point, measured over `span` metres.
    fn slope(&self, x: f64, z: f64, span: f64) -> f32 {
        let dx = self.height(x + span, z) - self.height(x - span, z);
        let dz = self.height(x, z + span) - self.height(x, z - span);
        (dx * dx + dz * dz).sqrt() / (2.0 * span as f32)
    }
}

impl<F: Fn(f64, f64) -> f32> Ground for F {
    fn height(&self, x: f64, z: f64) -> f32 {
        self(x, z)
    }
}
