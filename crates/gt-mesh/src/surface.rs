//! What the road is made of.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Surface {
    /// Sealed: asphalt, concrete, paving.
    #[default]
    Asphalt,
    /// Unsealed, compacted: gravel, unpaved, fine gravel.
    Gravel,
    /// Unsealed, loose: dirt, earth, ground, mud, sand.
    Dirt,
}

impl Surface {
    /// Cross-fall from the crown to each edge: 2% sealed; unsealed roads shed water with more
    /// (guidelines ask for over 4%).
    pub fn crown(self) -> f64 {
        match self {
            Surface::Asphalt => 0.02,
            Surface::Gravel | Surface::Dirt => 0.045,
        }
    }

    pub fn is_sealed(self) -> bool {
        self == Surface::Asphalt
    }
}
