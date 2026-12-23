//! Puts the icon, name and version into the Windows program. Other systems
//! keep theirs beside the program, in files under `packaging/`.

use std::path::Path;
use std::{env, fs};

const TEMPLATE: &str = "packaging/windows/symphh.rc";
const ICON: &str = "packaging/windows/symphh.ico";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={TEMPLATE}");
    println!("cargo::rerun-if-changed={ICON}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // Windows wants the version as four plain numbers, and as text, which can
    // say "-beta" too.
    let [major, minor, patch] =
        ["MAJOR", "MINOR", "PATCH"].map(|part| env::var(format!("CARGO_PKG_VERSION_{part}")).expect("set by Cargo"));
    let version = env::var("CARGO_PKG_VERSION").expect("set by Cargo");
    let resources = fs::read_to_string(TEMPLATE)
        .expect("the resource template is readable")
        .replace("@NUMBERS@", &format!("{major},{minor},{patch},0"))
        .replace("@VERSION@", &version);

    // The icon goes beside it, where every resource compiler looks.
    let out = env::var_os("OUT_DIR").expect("set by Cargo");
    let filled_in = Path::new(&out).join("symphh.rc");
    fs::write(&filled_in, resources).expect("the build folder is writable");
    fs::copy(ICON, Path::new(&out).join("symphh.ico")).expect("the icon can be copied");
    embed_resource::compile(&filled_in, embed_resource::NONE)
        .manifest_required()
        .expect("the Windows resource compiler accepts symphh.rc");
}
