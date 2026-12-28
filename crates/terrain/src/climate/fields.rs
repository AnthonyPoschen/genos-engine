#[derive(Clone, Copy, Debug, Default)]
pub struct ClimateFields {
    pub profile_weights: [f32; 13],
    pub temperature_offset_c: f32,
    pub moisture_offset_g_kg: f32,
    pub mean_m: f32,
    pub min_m: f32,
    pub max_m: f32,
    pub slope_deg: f32,
    pub aspect: [f32; 2],
    pub valley_depth_m: f32,
    pub sky: f32,
    pub shelter: [f32; 4],
    pub ocean: f32,
    pub fresh: f32,
    pub irrigation: f32,
    pub coast_distance_m: f32,
    pub fresh_distance_m: f32,
    pub canopy: f32,
    pub grass: f32,
    pub soil: f32,
    pub rock: f32,
    pub sand: f32,
    pub ice: f32,
    pub reflectance: f32,
    pub heat_capacity_j_m2_k: f32,
    pub response_hours: f32,
    pub storage_mm: f32,
    pub drainage_mm_h: f32,
    pub evaporation: f32,
    pub vegetation: f32,
    pub erodible: f32,
    pub wind_threshold_m_s: f32,
    pub extinction_per_m: f32,
    pub override_strength: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct ClimateCell {
    pub fields: ClimateFields,
    pub all_water: bool,
    pub flat: bool,
    pub override_id: u8,
    pub stream_mask: u16,
}

impl ClimateCell {
    pub(super) fn decode(b: &[u8], ids: &[bool; 256]) -> Result<Self, String> {
        let unsigned = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        let scaled = |i: usize| f32::from(unsigned(i));
        let signed = |i: usize| f32::from(i16::from_le_bytes([b[i], b[i + 1]]));
        let fraction = |i: usize| f32::from(b[i]) / 255.0;
        let sum = |bytes: &[u8]| bytes.iter().map(|&v| u16::from(v)).sum::<u16>();
        let all_water = b[13] & 1 != 0;
        let flat = b[13] & 2 != 0;
        let water = sum(&b[34..36]);
        if sum(&b[..13]) != 255 {
            return Err("invalid climate profile weights".into());
        }
        if b[13] > 3 || b[63] != 0 || !ids[usize::from(b[59])] || (b[59] == 0 && b[62] != 0) {
            return Err("invalid climate flags or override".into());
        }
        if water > 255
            || (water == 255) != all_water
            || sum(&b[42..47]) != if all_water { 0 } else { 255 }
        {
            return Err("invalid water or land fractions".into());
        }
        let aspect = [25, 26].map(|i| f32::from(i8::from_le_bytes([b[i]])) / 127.0);
        let norm = aspect[0].hypot(aspect[1]);
        if signed(20) > signed(18)
            || signed(18) > signed(22)
            || b[24] > 180
            || (flat && norm > 0.0)
            || (!flat && (norm - 1.0).abs() > 0.008)
        {
            return Err("invalid climate relief".into());
        }
        Ok(Self {
            all_water,
            flat,
            override_id: b[59],
            stream_mask: unsigned(60),
            fields: ClimateFields {
                profile_weights: std::array::from_fn(fraction),
                temperature_offset_c: signed(14) / 100.0,
                moisture_offset_g_kg: signed(16) / 100.0,
                mean_m: signed(18) / 5.0,
                min_m: signed(20) / 5.0,
                max_m: signed(22) / 5.0,
                slope_deg: f32::from(b[24]) / 2.0,
                aspect,
                valley_depth_m: scaled(27) / 5.0,
                sky: fraction(29),
                shelter: [30, 31, 32, 33].map(fraction),
                ocean: fraction(34),
                fresh: fraction(35),
                irrigation: fraction(36),
                coast_distance_m: scaled(37) * 4.0,
                fresh_distance_m: scaled(39) * 4.0,
                canopy: fraction(41),
                grass: fraction(42),
                soil: fraction(43),
                rock: fraction(44),
                sand: fraction(45),
                ice: fraction(46),
                reflectance: fraction(47),
                heat_capacity_j_m2_k: scaled(48) * 100.0,
                response_hours: f32::from(b[50]) / 4.0,
                storage_mm: f32::from(b[51]),
                drainage_mm_h: f32::from(b[52]) / 4.0,
                evaporation: fraction(53),
                vegetation: fraction(54),
                erodible: fraction(55),
                wind_threshold_m_s: f32::from(b[56]) / 10.0,
                extinction_per_m: scaled(57) / 1e7,
                override_strength: fraction(62),
            },
        })
    }
}

impl ClimateFields {
    pub(super) fn accumulate(&mut self, source: &Self, weight: f32) {
        for (a, b) in self
            .profile_weights
            .iter_mut()
            .chain(&mut self.shelter)
            .chain(&mut self.aspect)
            .zip(
                source
                    .profile_weights
                    .iter()
                    .chain(&source.shelter)
                    .chain(&source.aspect),
            )
        {
            *a += b * weight;
        }
        self.temperature_offset_c += source.temperature_offset_c * weight;
        self.moisture_offset_g_kg += source.moisture_offset_g_kg * weight;
        self.mean_m += source.mean_m * weight;
        self.min_m += source.min_m * weight;
        self.max_m += source.max_m * weight;
        self.slope_deg += source.slope_deg * weight;
        self.valley_depth_m += source.valley_depth_m * weight;
        self.sky += source.sky * weight;
        self.ocean += source.ocean * weight;
        self.fresh += source.fresh * weight;
        self.irrigation += source.irrigation * weight;
        self.coast_distance_m += source.coast_distance_m * weight;
        self.fresh_distance_m += source.fresh_distance_m * weight;
        self.canopy += source.canopy * weight;
        self.grass += source.grass * weight;
        self.soil += source.soil * weight;
        self.rock += source.rock * weight;
        self.sand += source.sand * weight;
        self.ice += source.ice * weight;
        self.reflectance += source.reflectance * weight;
        self.heat_capacity_j_m2_k += source.heat_capacity_j_m2_k * weight;
        self.response_hours += source.response_hours * weight;
        self.storage_mm += source.storage_mm * weight;
        self.drainage_mm_h += source.drainage_mm_h * weight;
        self.evaporation += source.evaporation * weight;
        self.vegetation += source.vegetation * weight;
        self.erodible += source.erodible * weight;
        self.wind_threshold_m_s += source.wind_threshold_m_s * weight;
        self.extinction_per_m += source.extinction_per_m * weight;
        self.override_strength += source.override_strength * weight;
    }
}
