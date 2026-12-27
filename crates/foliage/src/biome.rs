//! Regional candidates use bounded sets of generic shapes until a species has
//! verified geometry. See docs/systems/flora-inventory.md for sources and gaps.
use crate::{catalogue::RECIPES, grass::mix, procedural::Plant};
use std::{collections::BTreeMap, ops::Range};

#[derive(Debug)]
pub struct Candidate {
    pub wcvp_id: u32,
    pub name: &'static str,
    pub weight: u32,
    pub height_m: f32,
    variants: Range<usize>,
}

impl Candidate {
    #[must_use]
    pub fn variants(&self) -> Range<usize> {
        self.variants.clone()
    }

    #[must_use]
    pub fn variant(&self, site_key: u32) -> usize {
        let hash = mix(site_key ^ self.wcvp_id);
        self.variants.start + usize::from(hash.to_le_bytes()[0]) % self.variants.len()
    }
}

#[derive(Debug)]
pub struct BiomeFlora {
    pub id: &'static str,
    candidates: &'static [Candidate],
}

impl BiomeFlora {
    #[must_use]
    pub fn find(id: &str) -> Option<&'static Self> {
        BIOMES.iter().find(|b| b.id == id)
    }

    #[must_use]
    pub fn candidates(&self) -> &'static [Candidate] {
        self.candidates
    }

    /// Use a stable world site key, independent of camera and cell load order.
    #[must_use]
    pub fn choose(&self, site_key: u32) -> &'static Candidate {
        let mut ticket = mix(site_key) % 100;
        for candidate in self.candidates {
            if ticket < candidate.weight {
                return candidate;
            }
            ticket -= candidate.weight;
        }
        &self.candidates[0]
    }
}

/// Collect all resident sites together. A site holds a transform or game data,
/// never a copy of the generated geometry.
pub struct Planting<T> {
    batches: BTreeMap<usize, Vec<T>>,
}

impl<T> Default for Planting<T> {
    fn default() -> Self {
        Self {
            batches: BTreeMap::new(),
        }
    }
}

impl<T> Planting<T> {
    pub fn place(&mut self, plant: &Candidate, site_key: u32, site: T) {
        self.batches
            .entry(plant.variant(site_key))
            .or_default()
            .push(site);
    }

    pub fn into_batches(self) -> impl ExactSizeIterator<Item = (usize, Plant, Vec<T>)> {
        self.batches
            .into_iter()
            .map(|(id, sites)| (id, RECIPES[id].generate(), sites))
    }
}

const fn proxy(
    wcvp_id: u32,
    name: &'static str,
    weight: u32,
    height_m: f32,
    variants: Range<usize>,
) -> Candidate {
    assert!(variants.end <= RECIPES.len() && variants.start < variants.end);
    let count = variants.end - variants.start;
    assert!(count >= 3 && count <= 10);
    assert!(weight > 0 && height_m > 0. && height_m.is_finite());
    Candidate {
        wcvp_id,
        name,
        weight,
        height_m,
        variants,
    }
}

const fn profile(id: &'static str, candidates: &'static [Candidate]) -> BiomeFlora {
    let mut total = 0;
    let mut i = 0;
    while i < candidates.len() {
        total += candidates[i].weight;
        i += 1;
    }
    assert!(total == 100);
    BiomeFlora { id, candidates }
}

pub static BIOMES: &[BiomeFlora] = &[
    profile(
        "western-shortgrass-prairie",
        &[
            proxy(399_423, "Bouteloua dactyloides", 45, 0.18, 50..53),
            proxy(399_440, "Bouteloua gracilis", 55, 0.35, 53..56),
        ],
    ),
    profile(
        "eastern-tallgrass-prairie",
        &[
            proxy(392_462, "Andropogon gerardi", 60, 1.9, 50..53),
            proxy(443_203, "Sorghastrum nutans", 40, 1.6, 53..56),
        ],
    ),
    profile(
        "humid-pampas",
        &[
            proxy(405_805, "Cortaderia selloana", 25, 2.6, 50..53),
            proxy(425_596, "Nassella trichotoma", 75, 0.55, 53..56),
        ],
    ),
    profile(
        "kazakh-steppe",
        &[
            proxy(445_237, "Stipa krylovii", 50, 0.4, 50..53),
            proxy(445_233, "Stipa korshinskyi", 50, 0.55, 53..56),
        ],
    ),
    profile(
        "central-veld",
        &[proxy(412_439, "Eragrostis curvula", 100, 0.6, 50..56)],
    ),
    profile(
        "western-veld",
        &[proxy(412_737, "Eragrostis lehmanniana", 100, 0.5, 50..56)],
    ),
    profile(
        "nz-short-tussock",
        &[
            proxy(435_595, "Poa cita", 50, 0.75, 50..53),
            proxy(415_779, "Festuca novae-zelandiae", 50, 0.65, 53..56),
        ],
    ),
    profile(
        "boorowa-grassy-woodland",
        &[
            proxy(73_363, "Eucalyptus melliodora", 2, 17., 12..16),
            proxy(72_538, "Eucalyptus blakelyi", 2, 14., 16..20),
            proxy(446_468, "Themeda triandra", 56, 0.8, 50..53),
            proxy(399_348, "Bothriochloa macra", 40, 0.5, 53..56),
        ],
    ),
    profile(
        "southern-rockies-ponderosa",
        &[
            proxy(379_995, "Pinus scopulorum", 8, 19., 0..8),
            proxy(172_843, "Quercus gambelii", 12, 2.5, 20..26),
            proxy(425_169, "Muhlenbergia montana", 80, 0.5, 50..56),
        ],
    ),
    profile(
        "mojave-scrub",
        &[
            proxy(2_497_190, "Larrea tridentata", 55, 1.7, 26..31),
            proxy(3_119_493, "Ambrosia dumosa", 45, 0.55, 31..36),
        ],
    ),
];
