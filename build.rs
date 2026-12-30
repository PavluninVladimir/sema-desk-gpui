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
        let mut objects = Vec::new();
        for file in ["vault_presence", "alerts", "letter_html", "diagram_window", "vault_events"] {
            println!("cargo:rerun-if-changed=src/{file}.m");
            let object = format!("{dir}/{file}.o");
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
                        &format!("src/{file}.m"),
                        "-o",
                        &object
                    ])
                    .status()
                    .unwrap()
                    .success()
            );
            objects.push(object);
        }
        println!("cargo:rustc-link-lib=framework=LocalAuthentication");
        println!("cargo:rustc-link-lib=framework=WebKit");
        println!("cargo:rustc-link-lib=framework=QuartzCore");
        println!("cargo:rustc-link-lib=framework=AppKit");
        assert!(
            Command::new("xcrun")
                .args(["ar", "rcs", &format!("{dir}/libdeskalerts.a")])
                .args(&objects)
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
