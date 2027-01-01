use std::fmt::Write;
mod mesh;
mod texture;
use genos_tools::{files, root, Result};
use serde_json::json;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
const ARCHIVES:[(&str,&str,&str);2]=[
("sponza_obj.rar","0add5d571196781fa3e819821d1b313c5dc0670bb8c89c5705d1cf9c9baa451b","https://web.archive.org/web/20140514183901id_/http://www.crytek.com/download/sponza_obj.rar"),
("SponzaPBR_Textures.rar","4480f9d64adafca57535049ef0c83e5ec74fea33ebfcdcb37b31b0e8b3a99fd7","https://web.archive.org/web/20170111213656id_/http://www.alexandre-pestana.com/downloads/SponzaPBR_Textures.rar")];
fn matches(path: &Path, hash: &str) -> Result<bool> {
    let out = Command::new("sha256sum").arg(path).output()?;
    Ok(out.status.success() && out.stdout.starts_with(hash.as_bytes()))
}
fn fetch(source: &Path, name: &str, hash: &str, url: &str) -> Result<()> {
    let path = source.join(name);
    if path.is_file() && matches(&path, hash)? {
        return Ok(());
    }
    let tmp = tempfile::NamedTempFile::new_in(source)?;
    if !Command::new("curl")
        .args(["-fLsS", url, "-o"])
        .arg(tmp.path())
        .status()?
        .success()
        || !matches(tmp.path(), hash)?
    {
        return Err(format!("download or checksum failed for {name}").into());
    }
    tmp.persist(path)?;
    Ok(())
}
fn extract(archive: &Path, dir: &Path, ext: &str) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    if !Command::new("bsdtar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dir)
        .status()?
        .success()
    {
        return Err("archive extraction failed".into());
    }
    let entries = files(dir, &[ext], &[])?;
    if let [one] = entries.as_slice() {
        Ok(one.clone())
    } else {
        Err(format!("expected one {ext} file in {}", dir.display()).into())
    }
}
fn convert(obj: &Path, mtl: &Path, out: &Path) -> Result<()> {
    fs::create_dir_all(out.join("textures"))?;
    let model = mesh::parse(obj)?;
    let mut source = texture::load(mtl)?;
    let mut textures = texture::Textures::default();
    let mut buffer = mesh::Buffer::default();
    let (mut meshes, mut nodes, mut materials) = (vec![], vec![], vec![]);
    for (name, corners) in &model.groups {
        if corners.is_empty() {
            continue;
        }
        let i = nodes.len();
        let prim = buffer.primitive(&model, corners, i)?;
        meshes.push(json!({"name":name,"primitives":[prim]}));
        nodes.push(json!({"name":name,"mesh":i}));
        materials.push(textures.material(name, &source.remove(name).unwrap_or_default(), out)?);
    }
    let doc = json!({"asset":{"version":"2.0","generator":"genos-tools fetch-sponza"},"scene":0,"scenes":[{"nodes":(0..nodes.len()).collect::<Vec<_>>()}],"nodes":nodes,"meshes":meshes,"materials":materials,"textures":textures.entries,"images":textures.images,"samplers":[{"wrapS":10497,"wrapT":10497}],"buffers":[{"uri":"sponza.bin","byteLength":buffer.data.len()}],"bufferViews":buffer.views,"accessors":buffer.accessors});
    fs::write(out.join("sponza.bin"), buffer.data)?;
    fs::write(out.join("sponza.gltf"), serde_json::to_vec(&doc)?)?;
    Ok(())
}
fn main() -> Result<()> {
    let mut out = PathBuf::from("genos-debug/sponza");
    let mut force = false;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out = args.next().ok_or("missing output path")?.into(),
            "--force" => force = true,
            "-h" | "--help" => {
                println!("fetch-sponza [--out DIR] [--force]\nVerify or download the two pinned archives in assets/source/sponza and build the glTF in ./genos-debug/sponza. --force ignores a matching source stamp. Requires sha256sum, bsdtar and curl for downloads.");
                return Ok(());
            }
            _ => return Err(format!("unknown option {arg}").into()),
        }
    }
    let source = root().join("assets/source/sponza");
    fs::create_dir_all(&source)?;
    let mut stamp = String::new();
    for (name, hash, url) in ARCHIVES {
        fetch(&source, name, hash, url)?;
        writeln!(stamp, "{hash}  {name}")?;
    }
    let mark = out.join("SOURCE.sha256");
    if force
        || fs::read_to_string(&mark).ok().as_ref() != Some(&stamp)
        || !out.join("sponza.gltf").is_file()
        || !out.join("sponza.bin").is_file()
    {
        let temp = tempfile::tempdir()?;
        let obj = extract(
            &source.join(ARCHIVES[0].0),
            &temp.path().join("mesh"),
            "obj",
        )?;
        let mtl = extract(
            &source.join(ARCHIVES[1].0),
            &temp.path().join("textures"),
            "mtl",
        )?;
        let copyright = mtl.with_file_name("copyright.txt");
        if copyright.is_file()
            && fs::read(&copyright).ok() != fs::read(source.join("copyright.txt")).ok()
        {
            fs::copy(copyright, source.join("copyright.txt"))?;
        }
        if mark.is_file() {
            fs::remove_file(&mark)?;
        }
        convert(&obj, &mtl, &out)?;
        fs::write(
            out.join("README.md"),
            include_str!("../../../../../assets/built/sponza/README.md"),
        )?;
        fs::write(mark, stamp)?;
    } else {
        println!("built sponza matches the pinned checksums");
    }
    let mut total = 0;
    for dir in [source, out] {
        let mut bytes = 0;
        for path in files(
            &dir,
            &["rar", "gltf", "bin", "png", "md", "txt", "sha256"],
            &[],
        )? {
            let size = path.metadata()?.len();
            if !matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("md" | "txt" | "sha256")
            ) {
                total += size;
            }
            bytes += size;
        }
        println!("{}: {bytes} bytes", dir.display());
    }
    println!("binary bytes to store in LFS {total}");
    Ok(())
}
