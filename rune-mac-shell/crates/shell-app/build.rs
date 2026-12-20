use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=shell-app.manifest");

    let manifest_dir =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_os == "windows" && target_env == "msvc" {
        let manifest = manifest_dir.join("shell-app.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest.display()
        );
        compile_and_link_windows_resources(&manifest_dir, &out_dir);
    }

    build_and_stage_tray_tap_dll(&manifest_dir, &out_dir, &target_os);
    compile_stage_manager_shaders(&manifest_dir, &out_dir, &target_os);
}

fn find_windows_sdk_tool(exe_name: &str) -> Option<PathBuf> {
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let kits_bin = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let entries = fs::read_dir(&kits_bin).ok()?;
    let mut versions: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    for ver_dir in versions.into_iter().rev() {
        let candidate = ver_dir.join("x64").join(exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let direct = kits_bin.join("x64").join(exe_name);
    direct.is_file().then_some(direct)
}

fn find_windows_rc_exe() -> Option<PathBuf> {
    find_windows_sdk_tool("rc.exe")
}

fn find_windows_fxc_exe() -> Option<PathBuf> {
    find_windows_sdk_tool("fxc.exe")
}

fn compile_stage_manager_shaders(manifest_dir: &Path, out_dir: &Path, target_os: &str) {
    let shader_dir = manifest_dir
        .join("src")
        .join("os_services")
        .join("stage_manager")
        .join("shaders");
    let shaders = [
        ("card_3d.hlsl", "stage_card_3d_vs.dxbc", "stage_card_3d_ps.dxbc"),
        (
            "badge_icon.hlsl",
            "stage_badge_icon_vs.dxbc",
            "stage_badge_icon_ps.dxbc",
        ),
        (
            "downsample_blit.hlsl",
            "stage_downsample_blit_vs.dxbc",
            "stage_downsample_blit_ps.dxbc",
        ),
        (
            "solid_rect.hlsl",
            "stage_solid_rect_vs.dxbc",
            "stage_solid_rect_ps.dxbc",
        ),
    ];

    for (hlsl_name, _, _) in shaders {
        println!("cargo:rerun-if-changed={}", shader_dir.join(hlsl_name).display());
    }

    if target_os != "windows" {
        for (_, vs_out, ps_out) in shaders {
            write_if_changed(&out_dir.join(vs_out), &[]);
            write_if_changed(&out_dir.join(ps_out), &[]);
        }
        return;
    }

    let fxc_exe = find_windows_fxc_exe().expect(
        "Windows SDK fxc.exe not found in PATH or C:\\Program Files (x86)\\Windows Kits\\10\\bin\\<ver>\\x64\\fxc.exe",
    );

    for (hlsl_name, vs_out, ps_out) in shaders {
        let src_path = shader_dir.join(hlsl_name);
        compile_hlsl_to_dxbc(&fxc_exe, &src_path, "vs_main", "vs_5_0", &out_dir.join(vs_out));
        compile_hlsl_to_dxbc(&fxc_exe, &src_path, "ps_main", "ps_5_0", &out_dir.join(ps_out));
    }
}

fn compile_hlsl_to_dxbc(
    fxc_exe: &Path,
    src_path: &Path,
    entry: &str,
    profile: &str,
    out_path: &Path,
) {
    let output = Command::new(fxc_exe)
        .arg("/nologo")
        .arg("/O3")
        .arg("/T")
        .arg(profile)
        .arg("/E")
        .arg(entry)
        .arg("/Fo")
        .arg(out_path)
        .arg(src_path)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "failed to spawn fxc.exe ({}) for {} ({entry}/{profile}): {e}",
                fxc_exe.display(),
                src_path.display()
            )
        });

    assert!(
        output.status.success(),
        "fxc.exe failed for {} ({entry}/{profile}, exit={:?}):\n--- stdout ---\n{}\n--- stderr ---\n{}",
        src_path.display(),
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );

    let bytes = fs::read(out_path).unwrap_or_else(|e| {
        panic!("missing compiled DXBC output at {}: {e}", out_path.display())
    });
    assert!(
        bytes.len() >= 4 && bytes.starts_with(b"DXBC"),
        "compiled shader at {} is not a valid DXBC container (len={})",
        out_path.display(),
        bytes.len()
    );
}

fn parse_pkg_version_quad() -> (u16, u16, u16, u16) {
    let raw = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_string());
    let core = raw.split('-').next().unwrap_or(&raw);
    let mut parts = core
        .split('.')
        .map(|seg| seg.parse::<u16>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

fn compile_and_link_windows_resources(manifest_dir: &Path, out_dir: &Path) {
    let repo_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent);
    let icon_path = repo_root
        .map(|r| {
            r.join("packaging")
                .join("windows")
                .join("assets")
                .join("nanodock.ico")
        })
        .filter(|p| p.is_file());
    if let Some(ref ico) = icon_path {
        println!("cargo:rerun-if-changed={}", ico.display());
    }
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");

    let Some(rc_exe) = find_windows_rc_exe() else {
        println!("cargo:warning=Windows SDK rc.exe not found; skipping NanoDock icon/version resource embedding");
        return;
    };

    let (maj, min, pat, rev) = parse_pkg_version_quad();
    let ver_str = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| format!("{maj}.{min}.{pat}"));
    let icon_line = icon_path.as_ref().map_or_else(String::new, |p| {
        let escaped = p.display().to_string().replace('\\', "/");
        format!("1 ICON \"{escaped}\"\n")
    });

    let rc_content = format!(
        "{icon_line}1 VERSIONINFO\n\
FILEVERSION {maj},{min},{pat},{rev}\n\
PRODUCTVERSION {maj},{min},{pat},{rev}\n\
FILEFLAGSMASK 0x3fL\n\
FILEFLAGS 0x0L\n\
FILEOS 0x40004L\n\
FILETYPE 0x1L\n\
FILESUBTYPE 0x0L\n\
BEGIN\n\
    BLOCK \"StringFileInfo\"\n\
    BEGIN\n\
        BLOCK \"040904b0\"\n\
        BEGIN\n\
            VALUE \"CompanyName\", \"NanoDock-vostin (unofficial modified build)\"\n\
            VALUE \"FileDescription\", \"NanoDock-vostin Desktop Shell (unofficial modified build of NanoDock)\"\n\
            VALUE \"FileVersion\", \"{ver_str}\"\n\
            VALUE \"InternalName\", \"NanoDock\"\n\
            VALUE \"LegalCopyright\", \"GPL-3.0 - NanoDock by DimoADE, modified as NanoDock-vostin\"\n\
            VALUE \"OriginalFilename\", \"NanoDock.exe\"\n\
            VALUE \"ProductName\", \"NanoDock-vostin\"\n\
            VALUE \"ProductVersion\", \"{ver_str}\"\n\
        END\n\
    END\n\
    BLOCK \"VarFileInfo\"\n\
    BEGIN\n\
        VALUE \"Translation\", 0x0409, 1200\n\
    END\n\
END\n"
    );

    let rc_path = out_dir.join("nanodock.rc");
    let res_path = out_dir.join("nanodock.res");
    write_if_changed(&rc_path, rc_content.as_bytes());

    let output = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/c65001")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .output();

    match output {
        Ok(out) if out.status.success() && res_path.is_file() => {
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
        Ok(out) => {
            println!(
                "cargo:warning=rc.exe failed ({:?}): {} {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr),
            );
        }
        Err(err) => {
            println!("cargo:warning=failed to run rc.exe ({err}); skipping resource embedding");
        }
    }
}

fn emit_rerun_tree_sorted(dir: &Path) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            emit_rerun_tree_sorted(&path);
        } else {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
}

fn write_if_changed(dest: &Path, bytes: &[u8]) {
    if let Ok(existing) = fs::read(dest)
        && existing == bytes
    {
        return;
    }
    fs::write(dest, bytes).unwrap_or_else(|e| {
        panic!("failed to stage embedded tray_tap.dll to {}: {e}", dest.display())
    });
}

fn validate_pe_dll_bytes(path: &Path, bytes: &[u8]) {
    assert!(
        bytes.len() >= 64 && bytes.starts_with(b"MZ"),
        "staged tray_tap.dll at {} is not a valid non-empty PE DLL (len={})",
        path.display(),
        bytes.len()
    );
}

fn build_and_stage_tray_tap_dll(manifest_dir: &Path, out_dir: &Path, target_os: &str) {
    let staged_dll = out_dir.join("tray_tap.dll");
    if target_os != "windows" {
        write_if_changed(&staged_dll, &[]);
        return;
    }

    println!("cargo:rerun-if-env-changed=RUNE_EMBED_TRAY_TAP_DLL_PATH");
    let workspace_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("workspace root above crates/shell-app");
    let tap_crate_dir = manifest_dir.parent().expect("crates dir").join("tray-tap-dll");
    println!(
        "cargo:rerun-if-changed={}",
        tap_crate_dir.join("Cargo.toml").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        workspace_root.join("Cargo.lock").display()
    );
    emit_rerun_tree_sorted(&tap_crate_dir.join("src"));

    if let Some(override_path) = std::env::var_os("RUNE_EMBED_TRAY_TAP_DLL_PATH")
        .map(|v| v.to_string_lossy().trim().to_string())
        .filter(|v| !v.is_empty())
    {
        let src = PathBuf::from(&override_path);
        println!("cargo:rerun-if-changed={}", src.display());
        let bytes = fs::read(&src).unwrap_or_else(|e| {
            panic!(
                "failed to read RUNE_EMBED_TRAY_TAP_DLL_PATH={}: {e}",
                src.display()
            )
        });
        validate_pe_dll_bytes(&src, &bytes);
        write_if_changed(&staged_dll, &bytes);
        return;
    }

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "debug".to_string());
    let target = std::env::var("TARGET").unwrap_or_default();
    let host = std::env::var("HOST").unwrap_or_default();
    let nested_target_dir = out_dir.join("tt");

    let mut cmd = Command::new(cargo);
    cmd.arg("build")
        .arg("--manifest-path")
        .arg(workspace_root.join("Cargo.toml"))
        .arg("-p")
        .arg("tray-tap-dll")
        .arg("--lib")
        .arg("--target-dir")
        .arg(&nested_target_dir);

    let profile_dir = match profile.as_str() {
        "release" => {
            cmd.arg("--release");
            "release"
        }
        "debug" | "dev" => "debug",
        custom => {
            cmd.arg("--profile").arg(custom);
            custom
        }
    };

    let use_target_triple = !target.is_empty() && target != host;
    if use_target_triple {
        cmd.arg("--target").arg(&target);
    }

    for var in [
        "CARGO_TARGET_DIR",
        "CARGO_BUILD_TARGET_DIR",
        "RUSTC_WORKSPACE_WRAPPER",
        "CLIPPY_ARGS",
        "CARGO_MAKEFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
        "RUSTFLAGS",
    ] {
        cmd.env_remove(var);
    }
    if std::env::var_os("RUSTC_WRAPPER")
        .is_some_and(|w| w.to_string_lossy().to_ascii_lowercase().contains("clippy"))
    {
        cmd.env_remove("RUSTC_WRAPPER");
    }

    let output = cmd.output().expect("failed to spawn cargo build for tray-tap-dll");
    assert!(
        output.status.success(),
        "nested `cargo build -p tray-tap-dll --lib` failed ({:?}):\n--- stdout ---\n{}\n--- stderr ---\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );

    let built_dll = if use_target_triple {
        nested_target_dir
            .join(&target)
            .join(profile_dir)
            .join("tray_tap.dll")
    } else {
        nested_target_dir.join(profile_dir).join("tray_tap.dll")
    };
    let bytes = fs::read(&built_dll).unwrap_or_else(|e| {
        panic!(
            "missing compiled embedded tray_tap.dll at {}: {e}",
            built_dll.display()
        )
    });
    validate_pe_dll_bytes(&built_dll, &bytes);
    write_if_changed(&staged_dll, &bytes);
}
