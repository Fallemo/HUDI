use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");

    // Only embed requireAdministrator resource manifest in release binary so `cargo test` runs un-elevated!
    if env::var("PROFILE").as_deref() != Ok("release") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_env == "msvc" {
        let res_path = out_dir.join("app.res");
        let status = Command::new("rc.exe")
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg("app.rc")
            .status();
        if let Ok(s) = status {
            if s.success() && res_path.exists() {
                println!("cargo:rustc-link-arg-bin=hudi={}", res_path.display());
                return;
            }
        }
        panic!("Failed to compile app.rc with rc.exe on MSVC target");
    }

    let obj_path = out_dir.join("app_res.o");

    let windres_candidates = [
        r"C:\Users\pirle\.local\llvm-mingw\llvm-mingw-20261117-msvcrt-x86_64\bin\x86_64-w64-mingw32-windres.exe",
        "x86_64-w64-mingw32-windres.exe",
        "windres.exe",
    ];

    for wr in windres_candidates {
        if let Ok(status) = Command::new(wr)
            .args(["app.rc", "-O", "coff", "-o"])
            .arg(&obj_path)
            .status()
        {
            if status.success() && obj_path.exists() {
                println!("cargo:rustc-link-arg-bin=hudi={}", obj_path.display());
                return;
            }
        }
    }
}
