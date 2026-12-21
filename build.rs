use std::{env, path::Path};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        use std::process::Command;
        let dir = env::var("OUT_DIR").unwrap();
        let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
            "aarch64" => "arm64",
            "x86_64" => "x86_64",
            _ => panic!("unsupported macOS architecture"),
        };
        println!("cargo:rerun-if-changed=src/alerts.m");
        let object = format!("{dir}/alerts.o");
        assert!(
            Command::new("xcrun")
                .args([
                    "clang",
                    "-fobjc-arc",
                    "-fblocks",
                    "-arch",
                    arch,
                    "-mmacosx-version-min=11.0",
                    "-c",
                    "src/alerts.m",
                    "-o",
                    &object
                ])
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new("xcrun")
                .args(["ar", "rcs", &format!("{dir}/libdeskalerts.a"), &object])
                .status()
                .unwrap()
                .success()
        );
        println!("cargo:rustc-link-search=native={dir}");
        println!("cargo:rustc-link-lib=static=deskalerts");
        println!("cargo:rustc-link-lib=framework=UserNotifications");
        println!("cargo:rustc-link-lib=framework=Foundation");
        return;
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let dir = Path::new("Brand/desktop");
    let rc = dir.join("sema.rc");
    println!("cargo:rerun-if-changed={}", rc.display());
    println!("cargo:rerun-if-changed={}", dir.join("Sema.ico").display());
    embed_resource::compile(rc, embed_resource::ParamsIncludeDirs([dir]))
        .manifest_required()
        .expect("Не удалось встроить значок Сёмы в приложение Windows");
}
