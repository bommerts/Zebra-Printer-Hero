use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/ZebraPrinterHero.ico");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "windows" {
        build_windows();
    } else if target_os == "linux" {
        build_linux();
    }
}

fn build_windows() {
    for lib in [
        "user32",
        "gdi32",
        "comctl32",
        "setupapi",
        "kernel32",
        "advapi32",
        "dwmapi",
        "shell32",
        "ole32",
        "oleaut32",
        "winhttp",
    ] {
        println!("cargo:rustc-link-lib={lib}");
    }

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR not set"));
    let pkg_ver = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_string());
    let nums: Vec<u16> = pkg_ver
        .split('.')
        .filter_map(|s| s.parse::<u16>().ok())
        .collect();
    let maj = nums.first().copied().unwrap_or(0);
    let min = nums.get(1).copied().unwrap_or(1);
    let pat = nums.get(2).copied().unwrap_or(0);
    let ver_commas = format!("{maj},{min},{pat},0");
    let ver_dots = format!("{maj}.{min}.{pat}.0");

    let manifest_path = out_dir.join("ZebraPrinterHero.manifest");
    let manifest = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="{ver_dots}" processorArchitecture="*" name="Bommerts.ZebraPrinterHero" type="win32"/>
  <description>Zebra Printer Hero</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#
    );
    fs::write(&manifest_path, manifest).expect("write manifest");

    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
        manifest_path.display()
    );

    // Compile PE icon and VERSIONINFO resource via Windows SDK rc.exe
    if let Some(rc_exe) = find_rc_exe() {
        let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
        let ico_path = manifest_dir.join("assets").join("ZebraPrinterHero.ico");
        let ico_line = if ico_path.exists() {
            let escaped = ico_path.to_string_lossy().replace('\\', "\\\\");
            format!("1 ICON \"{escaped}\"\r\n")
        } else {
            String::new()
        };

        let rc_path = out_dir.join("resources.rc");
        let res_path = out_dir.join("resources.res");
        let rc_content = format!(
            r#"{ico_line}1 VERSIONINFO
FILEVERSION {ver_commas}
PRODUCTVERSION {ver_commas}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "Bommerts, LLC\0"
            VALUE "FileDescription", "Zebra Printer Hero\0"
            VALUE "FileVersion", "{pkg_ver}\0"
            VALUE "InternalName", "ZebraPrinterHero\0"
            VALUE "LegalCopyright", "Copyright (c) 2026 Bommerts, LLC\0"
            VALUE "OriginalFilename", "ZebraPrinterHero.exe\0"
            VALUE "ProductName", "Zebra Printer Hero\0"
            VALUE "ProductVersion", "{pkg_ver}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
        );
        fs::write(&rc_path, rc_content).expect("write rc");
        let status = Command::new(&rc_exe)
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg(&rc_path)
            .status()
            .expect("invoke rc.exe");
        assert!(status.success(), "rc.exe failed");
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = fs::read_dir(kits)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    for dir in versions.into_iter().rev() {
        let candidate = dir.join("x64").join("rc.exe");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

fn build_linux() {
    for lib in [
        "gtk-3",
        "gdk-3",
        "glib-2.0",
        "gobject-2.0",
        "cairo",
        "pango-1.0",
        "pangocairo-1.0",
    ] {
        println!("cargo:rustc-link-lib={lib}");
    }
}
