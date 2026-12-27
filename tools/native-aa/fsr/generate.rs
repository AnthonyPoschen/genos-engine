//! Reflect the fixed Native AA shaders into FidelityFX host descriptors.
use std::{collections::BTreeMap, fs, process::Command};
const HEADER: &str = r#"
#include <ffx_shader_blobs.h>
#include <FidelityFX/host/ffx_fsr3upscaler.h>
#include <FidelityFX/host/backends/vk/ffx_vk.h>

// This build has no frame-generation swapchain or wave-size override.
FfxErrorCode ffxSetFrameGenerationConfigToSwapchainVK(FfxFrameGenerationConfig const*) {
    return FFX_ERROR_INVALID_ARGUMENT;
}
FfxErrorCode ffxIsWave64(FfxEffect, uint32_t, bool& wave) {
    wave = false;
    return FFX_OK;
}
FfxErrorCode ffxGetPermutationBlobByIndex(FfxEffect effect, FfxPass pass, FfxBindStage,
                                          uint32_t, FfxShaderBlob* out) {
    if (effect != FFX_EFFECT_FSR3UPSCALER) return FFX_ERROR_INVALID_ARGUMENT;
    switch(pass) {
"#;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().len() > 1 {
        println!(
            "generate\nRead *.spv from the working directory and print FidelityFX C++ descriptors."
        );
        return Ok(());
    }
    println!("{HEADER}");
    let mut files = fs::read_dir(".")?
        .map(|f| f.map(|x| x.path()))
        .collect::<Result<Vec<_>, _>>()?;
    files.sort();
    for file in files
        .iter()
        .filter(|f| f.extension().is_some_and(|s| s == "spv"))
    {
        let name = file
            .file_stem()
            .ok_or("no basename")?
            .to_string_lossy()
            .replace("autogen_reactive", "generate_reactive")
            .to_uppercase();
        println!("case FFX_FSR3UPSCALER_PASS_{name}: {{");
        let out = Command::new("spirv-dis")
            .arg("--raw-id")
            .arg(file)
            .output()?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).into_owned().into());
        }
        let text = String::from_utf8(out.stdout)?;
        let mut names = BTreeMap::new();
        let mut bindings = vec![];
        for line in text.lines().map(str::trim) {
            if let Some(s) = line.strip_prefix("OpName ") {
                let (key, label) = s.split_once(' ').ok_or("invalid OpName")?;
                names.insert(key, label.trim_matches('"'));
            } else if let ["OpDecorate", key, "Binding", slot] =
                line.split_whitespace().collect::<Vec<_>>().as_slice()
            {
                bindings.push((*key, *slot));
            }
        }
        let binary = fs::read(file)?
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(",");
        println!("alignas(4) static const uint8_t bytes[]={{{binary}}};");
        let mut counts = vec![];
        let mut pointers = vec![];
        // Immutable samplers belong to the SDK. Preserve FfxShaderBlob field order.
        for prefix in ["cb", "r_", "rw_"] {
            let mut labels = vec![];
            let mut slots = vec![];
            for (key, slot) in &bindings {
                let label = names
                    .get(key)
                    .ok_or_else(|| format!("unnamed binding {key}"))?;
                if label.starts_with(prefix) {
                    labels.push(format!("\"{label}\""));
                    slots.push(*slot);
                }
            }
            let count = labels.len();
            if count == 0 {
                return Err(format!("{} has no {prefix} resources", file.display()).into());
            }
            counts.push(count.to_string());
            for (field, kind, values) in [
                ("names", "char*", labels.join(",")),
                ("slots", "uint32_t", slots.join(",")),
                ("counts", "uint32_t", vec!["1"; count].join(",")),
                ("spaces", "uint32_t", vec!["0"; count].join(",")),
            ] {
                pointers.push(format!("{prefix}{field}"));
                println!("static const {kind} {prefix}{field}[]={{{values}}};");
            }
        }
        println!(
            "static const FfxShaderBlob blob={{bytes,sizeof(bytes),{},0,0,0,0,{}}};",
            counts.join(","),
            pointers.join(",")
        );
        println!("memcpy(out,&blob,sizeof(blob));return FFX_OK;}}");
    }
    println!("default:return FFX_ERROR_INVALID_ARGUMENT;}}}}");
    Ok(())
}
