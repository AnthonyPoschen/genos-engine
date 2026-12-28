//! Surface exchanges between an aligned fine site and its regional neighbours.
use super::{Transport, WeatherGrid};
use std::collections::BTreeMap;

pub(super) struct Outlets {
    pub exits: Vec<bool>,
    // (fine index, regional index, fraction of the regional discharge)
    incoming: Vec<(usize, usize, f64)>,
    outgoing: BTreeMap<usize, usize>,
}

impl Outlets {
    pub fn connect(
        parent: &WeatherGrid,
        sites: &[&mut WeatherGrid],
        covered: &[bool],
    ) -> (Vec<bool>, Vec<Self>) {
        let mut exits = vec![false; parent.columns.len()];
        let mut links = Vec::new();
        let mut inlets = BTreeMap::<usize, Vec<(usize, usize)>>::new();
        for (id, site) in sites.iter().enumerate() {
            let mut link = Self {
                exits: vec![false; site.columns.len()],
                incoming: Vec::new(),
                outgoing: BTreeMap::new(),
            };
            for (axis, faces) in site.faces(parent, None).iter().enumerate() {
                for (along, pair) in faces.iter().enumerate() {
                    for (side, face) in pair.iter().enumerate() {
                        let Some(p) = face.and_then(|f| f.parent) else {
                            continue;
                        };
                        let mut pos = [along; 2];
                        pos[axis] = side * (site.size[axis] - 1);
                        let i = pos[1] * site.size[0] + pos[0];
                        let regional_m = parent.columns[p].ground_m;
                        let local_m = site.columns[i].ground_m;
                        if regional_m > local_m {
                            inlets.entry(p).or_default().push((id, i));
                        } else if regional_m < local_m {
                            let local = site.lowest_neighbour(i, &[]);
                            let best = link
                                .outgoing
                                .get(&i)
                                .map_or(site.columns[local].ground_m, |&j| {
                                    parent.columns[j].ground_m
                                });
                            if regional_m < best {
                                link.outgoing.insert(i, p);
                                link.exits[i] = true;
                            }
                        }
                    }
                }
            }
            links.push(link);
        }
        // A parent can border several sites. Debit it once, splitting a tied
        // lowest outlet by face width. Same-grid neighbours win equal drops.
        for (p, mut faces) in inlets {
            let height = |&(id, i): &(usize, usize)| sites[id].columns[i].ground_m;
            let lowest = faces.iter().map(height).fold(f64::INFINITY, f64::min);
            if lowest >= parent.columns[parent.lowest_neighbour(p, covered)].ground_m {
                continue;
            }
            faces.retain(|f| height(f) == lowest);
            let width: f64 = faces.iter().map(|&(id, _)| sites[id].spacing_m).sum();
            exits[p] = true;
            for (id, i) in faces {
                links[id].incoming.push((i, p, sites[id].spacing_m / width));
            }
        }
        (exits, links)
    }

    pub fn exchange(
        &self,
        parent: &mut WeatherGrid,
        site: &mut WeatherGrid,
        regional: &Transport,
        fine: &mut Transport,
    ) {
        let area = (site.spacing_m / parent.spacing_m).powi(2);
        // Pay one second of the regional ten-second discharge after each
        // fine update. Cross-grid receipts can only flow on a later tick.
        let scale = site.tick_seconds() / parent.tick_seconds() / area;
        for &(i, p, share) in &self.incoming {
            let source = regional.fluxes[p];
            let pond = source.pond_sent_mm * scale * share;
            let snow = source.snow_sent_mm * scale * share;
            site.columns[i].surface.pond_mm += pond;
            site.columns[i].surface.snow_mm += snow;
            fine.incoming_mm += pond + snow;
            fine.incoming_surface_mm += pond + snow;
        }
        for (&i, &p) in &self.outgoing {
            let source = fine.fluxes[i];
            parent.columns[p].surface.pond_mm += source.pond_sent_mm * area;
            parent.columns[p].surface.snow_mm += source.snow_sent_mm * area;
            fine.outgoing_mm += source.pond_sent_mm + source.snow_sent_mm;
            fine.outgoing_surface_mm += source.pond_sent_mm + source.snow_sent_mm;
        }
    }
}
