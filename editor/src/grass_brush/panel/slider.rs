use super::Draft;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Slider {
    Density,
    Gap,
    Exposure,
    Clumping,
    Slope,
}

impl Slider {
    pub(super) fn fraction(self, d: &Draft) -> f32 {
        let density = f32::from(u16::try_from(d.stroke.density.min(100)).unwrap_or_default());
        let Some(f) = d.formation else {
            return (density - 1.).max(0.) / 99.;
        };
        match self {
            Self::Density => density / 100.,
            Self::Gap => f.gap / 4.,
            Self::Exposure => (f.exposure - 0.05) / 0.95,
            Self::Clumping => f.clumping,
            Self::Slope => f.slope,
        }
    }

    pub(super) fn label(self, d: &Draft) -> String {
        if let Some(f) = d.formation {
            match self {
                Self::Gap => return format!("Gap  {:.2} m", f.gap),
                Self::Exposure => return format!("Exposed  {:.0}%", f.exposure * 100.),
                Self::Clumping => return format!("Clumping  {:.0}%", f.clumping * 100.),
                Self::Slope => return format!("Slope  {:.0}%", f.slope * 100.),
                Self::Density => {}
            }
        }
        format!("Site density  {}%", d.stroke.density)
    }

    pub(super) fn set(self, d: &mut Draft, value: f32) -> bool {
        let fraction = value.clamp(0., 1.);
        if self == Self::Density {
            let tick = if d.formation.is_some() {
                fraction * 100.
            } else {
                fraction * 99. + 1.
            };
            let density = u32::from(
                (0..100u16)
                    .find(|&i| f32::from(i) >= tick.round())
                    .unwrap_or(100),
            );
            return std::mem::replace(&mut d.stroke.density, density) != density;
        }
        let Some(f) = d.formation.as_mut() else {
            return false;
        };
        let (field, scaled) = match self {
            Self::Gap => (&mut f.gap, fraction * 4.),
            Self::Exposure => (&mut f.exposure, 0.05 + 0.95 * fraction),
            Self::Clumping => (&mut f.clumping, fraction),
            Self::Slope => (&mut f.slope, fraction),
            Self::Density => unreachable!(),
        };
        let rounded = (scaled * 100.).round() / 100.;
        std::mem::replace(field, rounded) != rounded
    }
}
