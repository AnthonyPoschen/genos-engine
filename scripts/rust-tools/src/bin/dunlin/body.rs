use super::{
    forms::{self, Solid},
    math::{round, Face, Plane, Point},
    read,
    rig::{self, Rig},
    Result,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
#[derive(Deserialize)]
struct Wardrobe {
    groups: HashMap<String, String>,
    slots: Vec<Value>,
}
pub struct Body {
    pub solids: Vec<Solid>,
    pub points: Vec<Point>,
    pub faces: Vec<Face>,
    pub parts: HashMap<String, Vec<usize>>,
    pub parents: HashMap<String, String>,
    pub slots: Vec<Value>,
    pub order: Vec<String>,
    pub rig: Rig,
}
impl Body {
    pub fn build() -> Result<Self> {
        let solids = forms::make()?;
        let mut rig = Rig::new()?;
        let wardrobe: Wardrobe = read("wardrobe")?;
        let mut parents = HashMap::new();
        for (owner, children) in &wardrobe.groups {
            for child in children.split_whitespace() {
                if parents.insert(child.to_string(), owner.clone()).is_some() {
                    return Err(format!("multiple parents for {child}").into());
                }
            }
        }
        let mut points = Vec::new();
        let mut faces = Vec::new();
        let mut parts = HashMap::new();
        let mut order = Vec::new();
        let mut skin = HashMap::new();
        for solid in &solids {
            let name = &solid.part;
            if !parts.contains_key(name) {
                order.push(name.clone());
            }
            let part = parts.entry(name.clone()).or_insert_with(Vec::new);
            let owner = parents.get(name).map_or("", String::as_str);
            let mut ids = Vec::new();
            for raw in &solid.points {
                let xyz = raw.map(|x| round(x, 1e5));
                let key = xyz.map(|v| if v.abs() < 1e-10 { 0 } else { v.to_bits() });
                let joint = if name.starts_with("ear_") {
                    skin.get(&key).copied()
                } else {
                    None
                };
                let idx = joint.unwrap_or(points.len());
                if joint.is_none() {
                    points.push(xyz);
                    rig.weights.push(rig::field(name, owner, xyz)?);
                }
                if name == "face" {
                    skin.insert(key, idx);
                }
                ids.push(idx);
            }
            part.extend(ids.iter().copied());
            faces.extend(solid.triangles.iter().map(|face| face.map(|i| ids[i])));
        }
        rig.bind_hands(&parts, &points)?;
        let mut arms = Vec::new();
        for side in ["hand_l", "hand_r"] {
            let hand = parts.get_mut(side).ok_or("missing hand")?;
            arms.extend(hand.iter().copied().filter(|&i| points[i][1] >= 913.));
            hand.retain(|&i| points[i][1] <= 913.);
        }
        order.push("forearms".into());
        parts.insert("forearms".into(), arms);
        let mut names: Vec<_> = wardrobe.groups.keys().cloned().collect();
        names.sort();
        for name in names {
            parts.insert(name.clone(), Vec::new());
            order.push(name);
        }
        for (parent, name) in [
            ("face", "under_shirt"),
            ("face", "under_collar"),
            ("coat", "under_vest"),
        ] {
            parents.insert(name.into(), parent.into());
            order.push(name.into());
            let ids = parts[parent]
                .iter()
                .copied()
                .filter(|&i| {
                    let [x, y, _] = points[i];
                    match name {
                        "under_shirt" => y < 1475.,
                        "under_collar" => y < 1494.,
                        _ => x.abs() < 125. && y > 1112. && y < 1440.,
                    }
                })
                .collect();
            parts.insert(name.into(), ids);
        }
        Ok(Self {
            solids,
            points,
            faces,
            parts,
            parents,
            order,
            slots: wardrobe.slots,
            rig,
        })
    }
    pub fn parts_worn(&self) -> Result<(HashSet<&str>, HashSet<&str>)> {
        let mut shown = HashSet::new();
        let mut hidden = HashSet::new();
        for slot in &self.slots {
            let selected = slot["options"]
                .as_array()
                .ok_or("slot options")?
                .iter()
                .find(|o| o["name"] == slot["default"])
                .unwrap_or(&slot["none"]);
            for (field, set) in [("parts", &mut shown), ("hides", &mut hidden)] {
                for part in selected[field].as_array().into_iter().flatten() {
                    let mut stack = vec![part.as_str().ok_or("invalid part")?];
                    while let Some(name) = stack.pop() {
                        if !set.insert(name) {
                            continue;
                        }
                        stack.extend(
                            self.parents
                                .iter()
                                .filter(|(child, parent)| {
                                    *parent == name && !child.starts_with("under_")
                                })
                                .map(|(child, _)| child.as_str()),
                        );
                    }
                }
            }
        }
        Ok((shown, hidden))
    }
    pub fn visible(&self) -> Result<Vec<usize>> {
        let (shown, hidden) = self.parts_worn()?;
        let mut selected = vec![false; self.points.len()];
        for &name in shown.difference(&hidden) {
            for &i in &self.parts[name] {
                selected[i] = true;
            }
        }
        let mut regions = vec![0_u128; self.points.len()];
        for (i, name) in hidden.into_iter().enumerate() {
            for &idx in &self.parts[name] {
                regions[idx] |= 1_u128 << i;
            }
        }
        Ok(self
            .faces
            .iter()
            .enumerate()
            .filter(|(_, tri)| {
                tri.iter().all(|&i| selected[i])
                    && tri.iter().fold(!0_u128, |mask, &i| mask & regions[i]) == 0
            })
            .map(|(i, _)| i)
            .collect())
    }
    pub fn document(&self, uv: &[Plane], clips: &[super::motion::Clip]) -> Result<Value> {
        let mut deltas = Vec::new();
        for &i in &self.parts["shoulder"] {
            let [x, _, z] = self.points[i];
            let y = |name| forms::surface(&self.solids, name, [x, z], 1, 1.);
            deltas.push(json!([i + 1, 0, (y("tee")? - y("coat")?) / 1000., 0]));
        }
        let vertices: Vec<_> = self
            .points
            .iter()
            .enumerate()
            .map(|(i, &[x, y, z])| (i + 1, x / 1000., y / 1000., z / 1000.))
            .collect();
        let faces: Vec<_> = self
            .faces
            .iter()
            .enumerate()
            .map(|(i, tri)| (i + 1, tri.map(|k| k + 1)))
            .collect();
        let weights: Vec<_> = self
            .rig
            .weights
            .iter()
            .enumerate()
            .map(|(i, w)| (i + 1, w))
            .collect();
        let parts:Vec<_>=self.order.iter().map(|name|{
 let ids:Vec<_>=self.parts[name].iter().map(|i|i+1).collect();
 json!({"name":name,"parent":self.parents.get(name),"relation":{"kind":"unique"},"vertices":ids})
 }).collect();
        let uvs: Vec<_> = uv
            .iter()
            .enumerate()
            .flat_map(|(i, corners)| {
                corners
                    .iter()
                    .enumerate()
                    .map(move |(j, &[u, v])| (i + 1, self.faces[i][j] + 1, u, v))
            })
            .collect();
        Ok(json!({"format":"genos-mesh-document","version":1,"mesh":{
        "vertices":vertices,"faces":faces,"weights":weights,"bones":self.rig.bones,"parts":parts,"uvs":uvs,"objects":[],"slots":self.slots,"seams":[],"part_seams":[],
        "selection":{"mode":"face","vertices":[],"edges":[],"faces":[]},"references":[],"clips":clips,"correctives":[{"name":"pads_on_tee","driver":"slots","deltas":deltas}]
        }}))
    }
}
