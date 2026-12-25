//! Construction supplies: what laying track and raising trestles uses up, counted in the
//! units the commodity catalogue uses for them.
//!
//! The land knows nothing of the catalogue. Whoever joins the two maps each [`Material`]
//! to the goods that serve for it: either kind of rail for [`Material::Rail`], plain or
//! creosoted sleepers for [`Material::Sleepers`], sawn lumber for [`Material::Timber`],
//! building stone for [`Material::Stone`] and iron or steel shapes for [`Material::Iron`].
use serde::{Deserialize, Serialize};

/// A kind of supply that construction draws on.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Material {
    /// Rails with their fastenings, in tonnes.
    Rail,
    /// Sleepers (ties), in pieces.
    Sleepers,
    /// Sawn timber for trestles, culverts and sheds, in cubic metres.
    Timber,
    /// Stone for masonry and walls, in cubic metres; in later years, concrete.
    Stone,
    /// Iron or steel for bridges, in tonnes.
    Iron,
}

impl Material {
    pub const ALL: [Material; 5] =
        [Material::Rail, Material::Sleepers, Material::Timber, Material::Stone, Material::Iron];

    /// What it is counted in.
    pub fn unit(self) -> &'static str {
        match self {
            Material::Rail | Material::Iron => "t",
            Material::Sleepers => "pieces",
            Material::Timber | Material::Stone => "m3",
        }
    }
}

/// A quantity of each material.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Materials {
    pub rail: f64,
    pub sleepers: f64,
    pub timber: f64,
    pub stone: f64,
    pub iron: f64,
}

impl Materials {
    pub fn get(&self, material: Material) -> f64 {
        match material {
            Material::Rail => self.rail,
            Material::Sleepers => self.sleepers,
            Material::Timber => self.timber,
            Material::Stone => self.stone,
            Material::Iron => self.iron,
        }
    }

    pub fn get_mut(&mut self, material: Material) -> &mut f64 {
        match material {
            Material::Rail => &mut self.rail,
            Material::Sleepers => &mut self.sleepers,
            Material::Timber => &mut self.timber,
            Material::Stone => &mut self.stone,
            Material::Iron => &mut self.iron,
        }
    }

    pub fn add(&mut self, other: Materials) {
        for m in Material::ALL {
            *self.get_mut(m) += other.get(m);
        }
    }

    /// Takes `other` away, leaving nothing below zero.
    pub fn take(&mut self, other: Materials) {
        for m in Material::ALL {
            let held = self.get_mut(m);
            *held = (*held - other.get(m)).max(0.0);
        }
    }

    /// What is still wanted, material by material, when this much is needed and `held`
    /// is on hand.
    pub fn short_of(&self, held: Materials) -> Materials {
        let mut short = Materials::default();
        for m in Material::ALL {
            *short.get_mut(m) = (self.get(m) - held.get(m)).max(0.0);
        }
        short
    }

    pub fn scaled(&self, factor: f64) -> Materials {
        Materials {
            rail: self.rail * factor,
            sleepers: self.sleepers * factor,
            timber: self.timber * factor,
            stone: self.stone * factor,
            iron: self.iron * factor,
        }
    }

    /// The first material of which `held` has less than this asks for, if any.
    pub fn first_short(&self, held: &Materials) -> Option<Material> {
        Material::ALL
            .into_iter()
            .find(|&m| self.get(m) > held.get(m) + 1e-9)
    }

    /// Whether every quantity is too small to matter.
    pub fn is_empty(&self) -> bool {
        Material::ALL.into_iter().all(|m| self.get(m) <= 1e-9)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortfalls_are_found_material_by_material() {
        let need = Materials { rail: 2.0, sleepers: 30.0, timber: 0.0, ..Materials::default() };
        let held = Materials { rail: 3.0, sleepers: 10.0, timber: 5.0, ..Materials::default() };
        assert_eq!(need.first_short(&held), Some(Material::Sleepers));
        assert_eq!(need.short_of(held), Materials { rail: 0.0, sleepers: 20.0, timber: 0.0, ..Materials::default() });
        let mut left = held;
        left.take(need);
        assert_eq!(left, Materials { rail: 1.0, sleepers: 0.0, timber: 5.0, ..Materials::default() });
    }
}
