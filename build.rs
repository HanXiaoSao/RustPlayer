//! Stage 4 - embed the application icon into the executable.
//!
//! `winresource` shells out to the MSVC resource compiler (`rc.exe`) and links
//! the produced `.res` into every binary of this crate, so the icon lives in the
//! PE resource section (RT_GROUP_ICON / RT_ICON, id `1`) instead of sitting next
//! to the exe as a loose file.

use std::path::PathBuf;

/// winresource normally locates `rc.exe` through the registry. When that lookup
/// is unavailable (locked-down/sandboxed shells) it falls back to a relative
/// path and the build dies. Probe the Windows SDK layout ourselves and hand the
/// absolute path over through `RC_PATH`, which winresource honours first.
///
/// Resolution order: existing RC_PATH (respect the user) > newest SDK version
/// under `Windows Kits\10\bin\<ver>\<arch>\rc.exe` > whatever winresource does.
fn locate_rc() -> Option<PathBuf> {
    if std::env::var_os("RC_PATH").is_some() {
        return None;
    }
    let mut best: Option<(Vec<u32>, PathBuf)> = None;
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        let Some(root) = std::env::var_os(var).map(PathBuf::from) else { continue };
        let bin = root.join("Windows Kits").join("10").join("bin");
        let Ok(entries) = std::fs::read_dir(&bin) else { continue };
        for entry in entries.flatten() {
            let ver: Vec<u32> = entry.file_name().to_string_lossy()
                .split('.').filter_map(|p| p.parse().ok()).collect();
            if ver.len() != 4 {
                continue;
            }
            for arch in ["x64", "x86"] {
                let exe = entry.path().join(arch).join("rc.exe");
                if exe.is_file() {
                    if best.as_ref().map_or(true, |(v, _)| *v < ver) {
                        best = Some((ver, exe));
                    }
                    break;
                }
            }
        }
    }
    best.map(|(_, exe)| exe)
}

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    // Only Windows needs a resource section; keep the script a no-op elsewhere.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    if let Some(rc) = locate_rc() {
        std::env::set_var("RC_PATH", rc);
    }

    let mut res = winresource::WindowsResource::new();
    // 16/24/32/48 (BMP) + 64/128/256 (PNG) live inside the single .ico file.
    res.set_icon("assets/icon.ico");
    res.set("ProductName", "RustPlayer");
    res.set("FileDescription", "RustPlayer - FLAC player");
    res.set("OriginalFilename", "RustPlayer.exe");
    res.set("InternalName", "RustPlayer");
    res.set_language(0x0409); // en-US, keeps the version block readable everywhere

    if let Err(e) = res.compile() {
        // Fail loudly: silently shipping an icon-less exe is worse than a build error.
        panic!("failed to embed icon resource: {}", e);
    }
}
