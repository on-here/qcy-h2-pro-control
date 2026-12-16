//! Embebe el icono de la app en el .exe usando rc.exe del Windows SDK.

use std::path::PathBuf;
use std::process::Command;

fn find_rc() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("RC") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    // Windows Kits: busco la version mas nueva que tenga rc.exe para x64.
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        let Some(base) = std::env::var_os(var) else {
            continue;
        };
        let bin = PathBuf::from(base).join("Windows Kits").join("10").join("bin");
        let Ok(entries) = std::fs::read_dir(&bin) else {
            continue;
        };
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|dir| dir.join("x64").join("rc.exe").is_file())
            .collect();
        versions.sort();
        if let Some(best) = versions.pop() {
            return Some(best.join("x64").join("rc.exe"));
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=icon.ico");
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = manifest.join("icon.ico");
    if !icon.is_file() {
        println!("cargo:warning=no encontre icon.ico; el .exe queda sin icono");
        return;
    }
    let Some(rc) = find_rc() else {
        println!("cargo:warning=no encontre rc.exe; el .exe queda sin icono");
        return;
    };
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc_file = out_dir.join("qcy_icon.rc");
    let res_file = out_dir.join("qcy_icon.res");
    let icon_escaped = icon.display().to_string().replace('\\', "\\\\");
    // Version del ejecutable (Propiedades > Detalles), tomada de Cargo.toml.
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let mut parts: Vec<String> = version.split('.').map(|p| p.to_string()).collect();
    while parts.len() < 4 {
        parts.push("0".to_string());
    }
    let v4 = parts[..4].join(",");
    let rc_text = format!(
        "1 ICON \"{icon_escaped}\"\n\
         1 VERSIONINFO\n\
         FILEVERSION {v4}\n\
         PRODUCTVERSION {v4}\n\
         FILEOS 0x40004\n\
         FILETYPE 0x1\n\
         BEGIN\n\
         BLOCK \"StringFileInfo\"\n\
         BEGIN\n\
         BLOCK \"040904B0\"\n\
         BEGIN\n\
         VALUE \"FileDescription\", \"QCY Control\"\n\
         VALUE \"ProductName\", \"QCY Control\"\n\
         VALUE \"FileVersion\", \"{version}\"\n\
         VALUE \"ProductVersion\", \"{version}\"\n\
         VALUE \"OriginalFilename\", \"qcy-control.exe\"\n\
         END\n\
         END\n\
         BLOCK \"VarFileInfo\"\n\
         BEGIN\n\
         VALUE \"Translation\", 0x409, 1200\n\
         END\n\
         END\n"
    );
    std::fs::write(&rc_file, rc_text).expect("no pude escribir el .rc");
    let status = Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_file)
        .arg(&rc_file)
        .status();
    match status {
        Ok(status) if status.success() => {
            println!("cargo:rustc-link-arg={}", res_file.display());
        }
        other => println!("cargo:warning=rc.exe fallo ({other:?}); el .exe queda sin icono"),
    }
}
