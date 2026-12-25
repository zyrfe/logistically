//! A square grid of values laid over the whole map, coarse enough to hold all of it.
use glam::DVec2;

/// One value for each square cell of the map, which runs from `-half` to `half` metres on
/// both axes (`x` east, `z` south, as everywhere). Cell `(0, 0)` is the north-west corner.
#[derive(Clone, PartialEq, Debug)]
pub struct Field<T> {
    half: f64,
    cell: f64,
    side: usize,
    data: Vec<T>,
}

impl<T: Clone> Field<T> {
    /// A field over a map of this half-width with cells about `cell` metres across, every
    /// cell holding `fill`. The cell size is adjusted so that a whole number fits.
    pub fn new(half: f64, cell: f64, fill: T) -> Field<T> {
        let side = ((2.0 * half / cell).round() as usize).max(1);
        Field { half, cell: 2.0 * half / side as f64, side, data: vec![fill; side * side] }
    }

    /// The same shape as another field, every cell worked out from its centre.
    pub fn from_fn(half: f64, cell: f64, mut value: impl FnMut(DVec2) -> T) -> Field<T> {
        let side = ((2.0 * half / cell).round() as usize).max(1);
        let cell = 2.0 * half / side as f64;
        let mut data = Vec::with_capacity(side * side);
        for iz in 0..side {
            for ix in 0..side {
                data.push(value(DVec2::new(
                    -half + (ix as f64 + 0.5) * cell,
                    -half + (iz as f64 + 0.5) * cell,
                )));
            }
        }
        Field { half, cell, side, data }
    }
}

impl<T> Field<T> {
    /// Half the width of the map, metres.
    pub fn half(&self) -> f64 {
        self.half
    }

    /// Metres across one cell.
    pub fn cell(&self) -> f64 {
        self.cell
    }

    /// Cells along one side.
    pub fn side(&self) -> usize {
        self.side
    }

    /// The cell a point lies in, if it is on the map.
    pub fn cell_at(&self, at: DVec2) -> Option<(usize, usize)> {
        let ix = ((at.x + self.half) / self.cell).floor();
        let iz = ((at.y + self.half) / self.cell).floor();
        let on = |i: f64| i >= 0.0 && (i as usize) < self.side;
        (on(ix) && on(iz)).then(|| (ix as usize, iz as usize))
    }

    /// The middle of a cell.
    pub fn centre(&self, ix: usize, iz: usize) -> DVec2 {
        DVec2::new(-self.half + (ix as f64 + 0.5) * self.cell, -self.half + (iz as f64 + 0.5) * self.cell)
    }

    pub fn get(&self, ix: usize, iz: usize) -> &T {
        &self.data[iz * self.side + ix]
    }

    pub fn get_mut(&mut self, ix: usize, iz: usize) -> &mut T {
        &mut self.data[iz * self.side + ix]
    }

    /// The value of the cell a point lies in.
    pub fn at(&self, at: DVec2) -> Option<&T> {
        self.cell_at(at).map(|(ix, iz)| self.get(ix, iz))
    }

    /// Every cell, row by row from the north-west corner.
    pub fn cells(&self) -> &[T] {
        &self.data
    }

    pub fn cells_mut(&mut self) -> &mut [T] {
        &mut self.data
    }

    /// The cells that share an edge or a corner with one, with the distance to each in
    /// cells (1 or the square root of 2).
    pub fn neighbours(&self, ix: usize, iz: usize) -> impl Iterator<Item = (usize, usize, f64)> + '_ {
        const ROUND: [(i64, i64); 8] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];
        ROUND.iter().filter_map(move |&(dx, dz)| {
            let (nx, nz) = (ix as i64 + dx, iz as i64 + dz);
            let on = |i: i64| i >= 0 && (i as usize) < self.side;
            (on(nx) && on(nz)).then(|| (nx as usize, nz as usize, if dx != 0 && dz != 0 { std::f64::consts::SQRT_2 } else { 1.0 }))
        })
    }
}

impl Field<f32> {
    /// The value at a point, blended between the four nearest cell centres; `None` off
    /// the map.
    pub fn sample(&self, at: DVec2) -> Option<f32> {
        self.cell_at(at)?;
        let most = (self.side - 1) as f64;
        let fx = ((at.x + self.half) / self.cell - 0.5).clamp(0.0, most);
        let fz = ((at.y + self.half) / self.cell - 0.5).clamp(0.0, most);
        let (x0, z0) = (fx.floor() as usize, fz.floor() as usize);
        let (x1, z1) = ((x0 + 1).min(self.side - 1), (z0 + 1).min(self.side - 1));
        let (tx, tz) = ((fx - x0 as f64) as f32, (fz - z0 as f64) as f32);
        let north = self.get(x0, z0) * (1.0 - tx) + self.get(x1, z0) * tx;
        let south = self.get(x0, z1) * (1.0 - tx) + self.get(x1, z1) * tx;
        Some(north * (1.0 - tz) + south * tz)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_finds_its_cell_and_the_cell_its_middle() {
        let field = Field::new(1000.0, 100.0, 0u8);
        assert_eq!(field.side(), 20);
        assert_eq!(field.cell_at(DVec2::new(-1000.0, -1000.0)), Some((0, 0)));
        assert_eq!(field.cell_at(DVec2::new(999.0, 0.0)), Some((19, 10)));
        assert_eq!(field.cell_at(DVec2::new(1000.0, 0.0)), None);
        assert_eq!(field.centre(0, 0), DVec2::new(-950.0, -950.0));
    }

    #[test]
    fn a_sample_blends_between_cell_middles() {
        let field = Field::from_fn(100.0, 100.0, |at| at.x as f32);
        assert_eq!(field.sample(DVec2::new(-50.0, 0.0)), Some(-50.0));
        assert_eq!(field.sample(DVec2::new(0.0, 0.0)), Some(0.0));
        assert_eq!(field.sample(DVec2::new(99.0, 0.0)), Some(50.0));
    }

    #[test]
    fn a_corner_has_three_neighbours() {
        let field = Field::new(100.0, 50.0, ());
        assert_eq!(field.neighbours(0, 0).count(), 3);
        assert_eq!(field.neighbours(1, 1).count(), 8);
    }
}
