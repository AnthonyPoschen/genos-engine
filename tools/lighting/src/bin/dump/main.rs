mod images;
use genos_lighting_tools::{args, median, number, option, Result};
use images::{color, histogram, lum, plot, rgb};
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
};
const S: usize = 1_048_576;
struct Words(Vec<u8>);
impl Words {
    fn read(path: &Path, minimum: usize) -> Result<Self> {
        let bytes = fs::read(path)?;
        if bytes.len() / 4 < minimum {
            return Err(format!("{} needs {minimum} words", path.display()).into());
        }
        Ok(Self(bytes))
    }
    fn word(&self, i: usize) -> u32 {
        u32::from_le_bytes(self.0.as_chunks::<4>().0[i])
    }
    fn value(&self, i: usize) -> f64 {
        f64::from(f32::from_bits(self.word(i)))
    }
    fn triple(&self, i: usize) -> [f64; 3] {
        [self.value(i), self.value(i + 1), self.value(i + 2)]
    }
}
struct Layout {
    width: usize,
    height: usize,
    px: usize,
    probes: usize,
    rays: usize,
    strata: usize,
    sh: usize,
    kept: usize,
    light: usize,
    view: usize,
}
impl Layout {
    fn load(path: &Path) -> Result<Self> {
        let v: serde_json::Value = serde_json::from_slice(&fs::read(path)?)?;
        let get = |k: &str| -> Result<usize> {
            let n = usize::try_from(v[k].as_u64().ok_or_else(|| format!("missing {k}"))?)?;
            if !(1..=65536).contains(&n) {
                return Err(format!("invalid {k}").into());
            }
            Ok(n)
        };
        let px = get("probes_x")?;
        let probes = px * get("probes_y")?;
        let rays = get("rays")?;
        let strata = get("strata")?;
        let sh = 2 * probes + 98_304 * 16;
        let kept = sh + 7 * probes + 2 * probes * strata;
        let hits = probes
            .checked_mul(rays * strata)
            .filter(|&n| u32::try_from(n).is_ok() && n % 4 == 0)
            .ok_or("invalid packed hit count")?;
        let light = kept + hits;
        let view = light + hits / 4 + 5 + 64;
        Ok(Self {
            width: get("width")?,
            height: get("height")?,
            px,
            probes,
            rays,
            strata,
            sh,
            kept,
            light,
            view,
        })
    }
}
struct Slot {
    index: usize,
    pos: [f64; 3],
    size: f64,
    lum: f64,
    sets: f64,
    var: f64,
    used: u32,
}
struct Data {
    slots: Vec<Slot>,
    hits: Vec<u32>,
    direct: Vec<f64>,
}
fn csv(path: &Path, header: &str) -> Result<BufWriter<fs::File>> {
    let mut file = BufWriter::new(fs::File::create(path)?);
    writeln!(file, "{header}")?;
    Ok(file)
}
fn slots(dir: &Path, out: &Path, f: usize) -> Result<Vec<Slot>> {
    let cache = Words::read(&dir.join(format!("f{f}_cache.bin")), 23 * S * 4)?;
    let keys = Words::read(&dir.join(format!("f{f}_keys.bin")), S)?;
    let mut slots = vec![];
    for (class, fine) in [("fine", true), ("coarse", false)] {
        let mut file=csv(&out.join(format!("sc_{class}_f{f}.csv")),"slot,x,y,z,nx,ny,nz,size,r,g,b,lum,sets,last_used,sunfrac,est_var,tdl_r,tdl_g,tdl_b,tdl_frame")?;
        let mut channels = [(); 6].map(|()| vec![0.; S]);
        for i in 0..S {
            if keys.word(i) == 0 {
                continue;
            }
            let offset = i * 12;
            let size = cache.value(offset + 7);
            if (size <= 0.13) != fine {
                continue;
            }
            let pos = cache.triple(offset);
            let normal = cache.triple(offset + 4);
            let value = cache.triple(offset + 8);
            let used = cache.word(offset + 3);
            let sets = cache.value(offset + 11);
            let sun = cache.value(4 * (7 * S + i));
            let var = cache.value(4 * (4 * S + 2 * i) + 3);
            let tdl = rgb(cache.word(4 * (14 * S + i)));
            let stamp = cache.word(4 * (14 * S + i) + 3);
            let dirty = cache.word(4 * (21 * S + 2 * i));
            let age = |n| if n > 0 { number(f) - f64::from(n) } else { 0. };
            let light = lum(value);
            let [x, y, z] = pos;
            let [nx, ny, nz] = normal;
            let [red, green, blue] = value;
            let [tr, tg, tb] = tdl;
            writeln!(file,"{i},{x},{y},{z},{nx},{ny},{nz},{size},{red},{green},{blue},{light},{sets},{used},{sun},{var},{tr},{tg},{tb},{stamp}")?;
            for (v, n) in
                channels
                    .iter_mut()
                    .zip([light, sets, var, lum(tdl), age(used), age(dirty)])
            {
                v[i] = n;
            }
            slots.push(Slot {
                index: i,
                pos,
                size,
                lum: light,
                sets,
                var,
                used,
            });
        }
        file.flush()?;
        for (name, values) in [
            "value",
            "sets",
            "variance",
            "tdl_direct",
            "last_used_age",
            "dirty_stamp_age",
        ]
        .iter()
        .zip(channels)
        {
            plot(
                &out.join(format!("sc_{class}_{name}_f{f}.png")),
                1024,
                1,
                &values,
                matches!(*name, "variance" | "last_used_age" | "dirty_stamp_age"),
                None,
            )?;
        }
    }
    slots.sort_unstable_by_key(|s| s.index);
    Ok(slots)
}
fn load(dir: &Path, out: &Path, f: usize, layout: &Layout) -> Result<Data> {
    let slots = slots(dir, out, f)?;
    let n = layout.probes;
    let per = layout.strata * layout.rays;
    let work = Words::read(
        &dir.join(format!("f{f}_work.bin")),
        4 * (layout.view + 4 * n),
    )?;
    let gbuf = Words::read(
        &dir.join(format!("f{f}_gbuf.bin")),
        layout.width * layout.height * 4,
    )?;
    let sh: Vec<_> = (0..n)
        .flat_map(|i| work.triple(4 * (layout.sh + 7 * i)))
        .collect();
    color(
        &out.join(format!("probe_irradiance_f{f}.png")),
        layout.px,
        &sh,
    )?;
    let mut own = vec![0; n];
    let mut fills = vec![0; n];
    for block in 0..2 {
        let mut owned = vec![0; n];
        let mut empty = vec![0; n];
        for i in 0..n {
            for j in 0..8 {
                let v = work.word(4 * layout.view + 8 * (block * n + i) + j);
                owned[i] += usize::from(v == u32::try_from(i + 1)?);
                empty[i] += usize::from(v == 0);
            }
        }
        if owned.iter().sum::<usize>() > own.iter().sum() {
            own = owned;
            fills = empty;
        }
    }
    plot(
        &out.join(format!("probe_own_strata_f{f}.png")),
        layout.px,
        8,
        &own.iter().copied().map(number).collect::<Vec<_>>(),
        true,
        Some(8.),
    )?;
    let mut file = csv(
        &out.join(format!("kept_sources_f{f}.csv")),
        "probe,own_strata,fill_strata,kept_misses",
    )?;
    for i in 0..n {
        let miss = (0..per)
            .filter(|&j| work.value(4 * (layout.kept + i * per + j)) < 0.)
            .count();
        writeln!(file, "{i},{},{},{miss}", own[i], fills[i])?;
    }
    file.flush()?;
    let hits = (0..n * per)
        .map(|i| work.word(4 * layout.light + i))
        .collect();
    let direct: Vec<_> = (0..layout.width * layout.height)
        .map(|i| lum(rgb(gbuf.word(4 * i + 3))))
        .collect();
    plot(
        &out.join(format!("pixel_direct_f{f}.png")),
        layout.width,
        1,
        &direct,
        false,
        None,
    )?;
    Ok(Data {
        slots,
        hits,
        direct,
    })
}
fn changes(out: &Path, previous: &Data, current: &Data) -> Result {
    for (class, fine) in [("fine", true), ("coarse", false)] {
        let mut file = csv(
            &out.join(format!("sc_{class}_flips.csv")),
            "slot,x,y,z,size,lum_n,lum_n1,rel,sets_n,sets_n1,var_n,var_n1,used_n,used_n1",
        )?;
        let mut atlas = vec![0.; S];
        let mut points = vec![];
        let mut sets = vec![];
        let mut delta = vec![];
        let (mut live, mut changed) = (0, 0);
        for slot in &previous.slots {
            if (slot.size <= 0.13) != fine {
                continue;
            }
            let Ok(index) = current.slots.binary_search_by_key(&slot.index, |s| s.index) else {
                continue;
            };
            let next = &current.slots[index];
            if slot
                .pos
                .iter()
                .zip(next.pos)
                .any(|(x, y)| x.to_bits() != y.to_bits())
            {
                continue;
            }
            let rel = (next.lum - slot.lum).abs() / next.lum.max(slot.lum).max(1e-4);
            live += 1;
            changed += usize::from(rel > 0.);
            atlas[slot.index] = rel;
            if rel <= 0.05 {
                continue;
            }
            let [x, y, z] = slot.pos;
            points.push([x, z]);
            sets.push(slot.sets);
            delta.push(next.sets - slot.sets);
            writeln!(
                file,
                "{},{x},{y},{z},{},{},{},{rel},{},{},{},{},{},{}",
                slot.index,
                slot.size,
                slot.lum,
                next.lum,
                slot.sets,
                next.sets,
                slot.var,
                next.var,
                slot.used,
                next.used
            )?;
        }
        file.flush()?;
        println!("{class}: live {live} changed {changed} >5% {}, sets of flips: median {:.2}, sets delta {:.2}",points.len(),median(&mut sets),median(&mut delta));
        plot(
            &out.join(format!("sc_{class}_delta_atlas.png")),
            1024,
            1,
            &atlas,
            true,
            None,
        )?;
        if !points.is_empty() {
            histogram(&out.join(format!("sc_{class}_flip_xz.png")), &points)?;
        }
    }
    Ok(())
}
fn hash(mut v: u32) -> u32 {
    v ^= v >> 16;
    v = v.wrapping_mul(0x7feb_352d);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846c_a68b);
    v ^ (v >> 16)
}
fn probes(out: &Path, layout: &Layout, a: &Data, b: &Data, n: usize) -> Result {
    let mut counts = vec![0f64; layout.probes];
    let mut strata = vec![0; layout.strata];
    let mut checks = [0; 2];
    let mut total = 0;
    for (i, (before, after)) in a.hits.iter().zip(&b.hits).enumerate() {
        if before == after {
            continue;
        }
        let probe = i / layout.rays / layout.strata;
        let row = i / layout.rays % layout.strata;
        counts[probe] += 1.;
        strata[row] += 1;
        total += 1;
        for (j, check) in checks.iter_mut().enumerate() {
            let seed = u32::try_from(probe)?.wrapping_mul(0x9e37_79b9)
                ^ u32::try_from(n + j)?.wrapping_mul(0x85eb_ca6b);
            *check += usize::from(usize::try_from(hash(seed))? % layout.rays == i % layout.rays);
        }
    }
    let mask: Vec<_> = counts.iter().map(|&v| f64::from(v > 0.)).collect();
    plot(
        &out.join("probe_changed_mask.png"),
        layout.px,
        8,
        &mask,
        true,
        Some(1.),
    )?;
    plot(
        &out.join("probe_changed_count.png"),
        layout.px,
        8,
        &counts,
        true,
        None,
    )?;
    println!(
        "probes {}: changed {}, kept-light words changed {total}",
        layout.probes,
        mask.iter().sum::<f64>()
    );
    for (j, check) in checks.iter().enumerate() {
        let fr = n + j;
        let row = fr % layout.strata;
        println!(
            "  frame {fr}: changed in stratum {row}: {:.2}, k is the held check ray: {:.2}",
            number(strata[row]) / number(total),
            number(*check) / number(total)
        );
    }
    println!("  strata of changed hits: {strata:?}");
    let diff: Vec<_> = a
        .direct
        .iter()
        .zip(&b.direct)
        .map(|(x, y)| (x - y).abs())
        .collect();
    plot(
        &out.join("pixel_direct_delta.png"),
        layout.width,
        1,
        &diff,
        true,
        None,
    )
}
fn main() -> Result {
    let help = include_str!("../../../help/dump.txt");
    let Some(mut args) = args(help) else {
        return Ok(());
    };
    let output = option(&mut args, "--out", "")?;
    let [dir, n] = args.as_slice() else {
        return Err(help.into());
    };
    let dir = Path::new(dir);
    let n = n.parse()?;
    let out = if output.is_empty() {
        dir.join("out")
    } else {
        output.into()
    };
    fs::create_dir_all(&out)?;
    let layout = Layout::load(&dir.join(format!("f{n}_layout.json")))?;
    let a = load(dir, &out, n, &layout)?;
    let b = load(dir, &out, n + 1, &layout)?;
    changes(&out, &a, &b)?;
    probes(&out, &layout, &a, &b, n)
}
