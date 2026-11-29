use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/hub.ico");
    println!("cargo:rerun-if-env-changed=RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let icon = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("assets/hub.ico");
    let script = out.join("hub-icon.rc");
    fs::write(
        &script,
        format!("1 ICON \"{}\"\n", icon.to_string_lossy().replace('\\', "/")),
    )
    .expect("write icon resource script");
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let object = out.join(if msvc { "hub-icon.res" } else { "hub-icon.o" });
    let compiler = env::var_os("RC").unwrap_or_else(|| if msvc { "rc" } else { "windres" }.into());
    let mut command = Command::new(compiler);
    if msvc {
        command.arg("/nologo").arg("/fo").arg(&object).arg(&script);
    } else {
        command.arg("-O").arg("coff").arg(&script).arg(&object);
    }
    assert!(
        command
            .status()
            .expect("start Windows resource compiler")
            .success(),
        "could not embed the hub icon"
    );
    println!(
        "cargo:rustc-link-arg-bin=hub-blizzard-kysona={}",
        object.display()
    );
}
