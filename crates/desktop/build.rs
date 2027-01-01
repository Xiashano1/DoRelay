use std::{env, path::PathBuf, process::Command};

fn main() {
    slint_build::compile("ui/main.slint").unwrap();
    println!("cargo:rerun-if-changed=assets/dorelay.ico");
    println!("cargo:rerun-if-changed=assets/dorelay.rc");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    // Use the Windows SDK already required by the MSVC toolchain. No new dependency.
    let mut candidates = Vec::new();
    if let Some(rc) = env::var_os("RC") {
        candidates.push(PathBuf::from(rc));
    }
    if let Some(sdk) = env::var_os("WindowsSdkDir") {
        if let Some(version) = env::var_os("WindowsSDKVersion") {
            candidates.push(PathBuf::from(sdk).join("bin").join(version).join("x64").join("rc.exe"));
        }
    }
    if let Some(pf) = env::var_os("ProgramFiles(x86)") {
        let bin = PathBuf::from(pf).join("Windows Kits").join("10").join("bin");
        if let Ok(entries) = std::fs::read_dir(&bin) {
            let mut versions: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
            versions.sort();
            candidates.extend(versions.into_iter().rev().map(|v| v.join("x64").join("rc.exe")).filter(|p| p.is_file()));
        }
    }
    candidates.push(PathBuf::from("rc.exe"));
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("dorelay.res");
    let mut success = false;
    for rc in candidates {
        if Command::new(rc).current_dir(manifest.join("assets"))
            .arg("/nologo").arg("/fo").arg(&out).arg("dorelay.rc")
            .status().is_ok_and(|s| s.success()) {
            success = true;
            break;
        }
    }
    assert!(success, "Windows SDK resource compiler required for the application icon");
    println!("cargo:rustc-link-arg-bin=dorelay={}", out.display());
}
