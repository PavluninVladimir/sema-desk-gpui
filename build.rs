use std::{env, path::Path};

fn main() {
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
