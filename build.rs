#[path = "assets/art.rs"]
mod art;
#[path = "src/draw.rs"]
mod draw;
use std::{
    env,
    fs::{self, File},
    num::NonZeroU16,
    path::PathBuf,
};
use win_resource_builder::{
    image::{Icon, PngOptimization},
    manifest::Manifest,
    resource::{CoffMachine, LanguageId, ResourceFile},
    version_info::{Version, VersionInfo},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for file in ["build.rs", "assets/art.rs", "src/draw.rs"] {
        println!("cargo:rerun-if-changed={file}")
    }
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut res = ResourceFile::new();
    res.insert_manifest(&Manifest::standard().create()?)?;
    res.insert_version_info(
        &VersionInfo::options()
            .file_description("小米充电上限")
            .create(
                "小米充电上限",
                "XiaomiChargingSwitcher.exe",
                Version::new(2, 1, 0, 0),
            )?,
    )?;
    for id in 1..=4 {
        let mut images = Vec::new();
        for n in [16, 20, 24, 32, 40, 48, 64, 128, 256] {
            let data = art::icon(n, id).encode_png()?;
            if n == 64 && id == 1 {
                fs::write(dir.join("logo.png"), &data)?;
            }
            images.push(data);
        }
        let icon = Icon::options()
            .png_optimization(PngOptimization::Retain)
            .create_from_pngs(&images)?;
        res.insert_icon(NonZeroU16::new(id).unwrap(), LanguageId::NEUTRAL, &icon)?;
    }
    let obj = dir.join("theme.obj");
    res.write_coff(File::create(&obj)?, CoffMachine::cargo_target()?)?;
    println!("cargo:rustc-link-arg-bins={}", obj.display());
    Ok(())
}
