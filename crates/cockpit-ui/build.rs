//! Embeds the Driftmark Windows `.ico` and `VERSIONINFO` metadata into `cockpit-360.exe`.

use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/cockpit360.ico");
    println!("cargo:rerun-if-env-changed=COCKPIT_REQUIRE_VERSIONINFO");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR set"));
    let version = env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION set");

    let mut res = winresource::WindowsResource::new();
    res.set("ProductName", "Cockpit 360");
    res.set("CompanyName", "Ebbwater");
    res.set(
        "FileDescription",
        "Cockpit 360 native desktop client for Linux Cockpit",
    );
    res.set("OriginalFilename", "cockpit-360.exe");
    res.set("FileVersion", &version);
    res.set("ProductVersion", &version);

    let ico = manifest_dir.join("assets/cockpit360.ico");
    if ico.is_file() {
        res.set_icon(&ico.to_string_lossy());
    }

    if let Err(err) = res.compile() {
        if env::var("COCKPIT_REQUIRE_VERSIONINFO").as_deref() == Ok("1") {
            panic!(
                "cockpit-ui build.rs: winresource failed while COCKPIT_REQUIRE_VERSIONINFO=1: {err}"
            );
        }
        println!("cargo:warning=cockpit-ui build.rs: winresource failed: {err}");
    }
}
