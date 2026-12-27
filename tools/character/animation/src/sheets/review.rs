use super::{
    execute, fs, overlay, rounded, views, write, Command, Overlay, Result, Sheet, Views, MESH,
};
#[derive(clap::Args)]
pub struct Review {
    /// Folder containing armed.gmesh and `pistol_armed.gmesh`.
    #[arg(long, default_value = "genos-debug/soldier/a3/render")]
    work: String,
    /// Baked animator clips.
    #[arg(
        long,
        default_value = "genos-debug/soldier/a3/baked/humanoid_baked.clips"
    )]
    clips: String,
    /// Filename tag.
    #[arg(long, default_value = "r1")]
    tag: String,
    /// Folder containing `c_low.png` and `c_ready.png`.
    #[arg(long, default_value = "genos-debug/soldier/a3/ref_dl")]
    refs: String,
    /// Sheet folder.
    #[arg(long, default_value = "genos-debug/soldier/a3/sheets")]
    out: String,
    /// Mesh executable.
    #[arg(long,default_value=MESH)]
    mesh_do: String,
}
fn grid(
    v: &Views,
    order: &[usize],
    names: &[String],
    cols: usize,
    size: usize,
    title: &str,
    path: &str,
) -> Result {
    let mut sheet = Sheet::new(cols * size, 14 + order.len().div_ceil(cols) * (size + 14))?;
    sheet.text(2, 1, title, false);
    for (i, &k) in order.iter().enumerate() {
        let x = i % cols * size;
        let y = 14 + i / cols * (size + 14);
        sheet.text(x + 2, y + 1, &names[k], false);
        sheet.paste(&v.png(&v.only[0], v.times[k], v.yaws[0]), x, y + 14, size);
    }
    sheet.save(path, Some("768x2000>"))
}
#[expect(
    clippy::too_many_lines,
    reason = "Keep the ordered stages of this sheet layout together"
)]
pub fn review(a: &Review) -> Result {
    let render_views = |tag: &str, only: &str, times: &[f64], yaws: &[f64]| -> Result<Views> {
        let v = Views {
            body: format!(
                "{}/{}armed.gmesh",
                a.work,
                if tag == "pistol" { "pistol_" } else { "" }
            ),
            clips: a.clips.clone(),
            out: a.out.clone(),
            tag: format!("{tag}_{}", a.tag),
            only: only.split(',').map(str::to_owned).collect(),
            times: times.to_vec(),
            yaws: yaws.to_vec(),
            mesh_do: a.mesh_do.clone(),
        };
        views(&v)?;
        Ok(v)
    };
    let file_for = |tag: &str| format!("{}/{tag}_{}.png", a.out, a.tag);
    let mut made = vec![
        render_views(
            "carry",
            "carry_crouch_idle,carry_crouch_walk,carry_walk",
            &[0.5],
            &[90., 0., 40.],
        )?
        .file(),
        render_views(
            "aim",
            "idle_to_aim,walk_to_aim",
            &[0.99],
            &[90., 0., 30., 150.],
        )?
        .file(),
    ];
    let times = (0..9)
        .map(|k| rounded(f64::from(k) / 9., 1e4))
        .collect::<Vec<_>>();
    let view = render_views("gridf", "aim_grid", &times, &[25.])?;
    let names = [
        "centre",
        "up",
        "up left",
        "left",
        "down left",
        "down",
        "down right",
        "right",
        "up right",
    ]
    .map(str::to_owned);
    grid(
        &view,
        &[8, 1, 2, 7, 0, 3, 6, 5, 4],
        &names,
        3,
        250,
        "aim grid, 45 degree steps (camera 25 degrees left of front)",
        &file_for("grid"),
    )?;
    made.push(file_for("grid"));
    made.push(render_views("fire", "fire", &[0.1, 0.2, 0.27, 0.45], &[90.])?.file());
    let times = [0.03, 0.2, 0.33, 0.45, 0.6, 0.72, 0.86, 0.99];
    let view = render_views("reloadf", "reload", &times, &[40.])?;
    grid(
        &view,
        &[0, 1, 2, 3, 4, 5, 6, 7],
        &times.map(|t| format!("{:0.2} s", t * 2.5)),
        4,
        190,
        "reload (2.2 s from 0.08 s), camera 40 degrees left of front",
        &file_for("reload"),
    )?;
    made.push(file_for("reload"));
    made.push(
        render_views(
            "pistol",
            "pistol_carry_walk,pistol_idle_to_aim,pistol_reload",
            &[0.5, 0.99],
            &[90., 30.],
        )?
        .file(),
    );
    let view = render_views("ovr", "carry_walk,idle_to_aim", &[0., 0.99], &[70.])?;
    let mut join = Command::new("magick");
    for (clip, share, file, crown, sole, head_col, label) in [
        (
            "carry_walk",
            0.,
            "c_low.png",
            154,
            584,
            170,
            "carry (walking) on TC 3-22.9 fig 6-5, low ready",
        ),
        (
            "idle_to_aim",
            0.99,
            "c_ready.png",
            114,
            516,
            198,
            "aim on TC 3-22.9 fig 6-7, ready",
        ),
    ] {
        let path = file_for(&format!("overlay_{clip}"));
        overlay(&Overlay {
            render: view.png(clip, share, 70.),
            reference: format!("{}/{file}", a.refs),
            crown,
            sole,
            head_col,
            mirror: true,
            label: label.into(),
            out: path.clone(),
        })?;
        join.arg(path);
    }
    execute(join.args(["-background", "white", "-append", &file_for("overlay")]))?;
    made.push(file_for("overlay"));
    let paths = made
        .iter()
        .map(fs::canonicalize)
        .collect::<std::io::Result<Vec<_>>>()?;
    write(format!("{}/sheets_{}.json", a.out, a.tag), &paths)
}
