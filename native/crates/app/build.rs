//! The NLS index: every `localize`/`localize2` call of src/vs with literal key and message, as
//! `module\tkey\tmessage` lines (the message's escapes kept), for the display language (src/nls.rs).
//! The binary's own Info.plist, for a run outside JDE.app (`cargo run`), and the Dock icons; on Windows the
//! executable's icon and version resource.

use std::path::Path;

#[path = "src/nls/index.rs"]
mod index;

include!("../../vscode_src.rs");

fn main() {
    let vscode = emit_vscode_src();
    let src = vscode.join("src");
    println!("cargo::rerun-if-changed={}", src.join("vs").display());
    let call = regex::Regex::new(r#"\blocalize2?\(\s*(?:'([^']+)'|"([^"]+)"|\{\s*key:\s*['"]([^'"]+)['"](?:[^{}]|\{[^{}]*\})*\})\s*,\s*(?:"((?:[^"\\\n]|\\.)*)"|'((?:[^'\\\n]|\\.)*)'|`((?:[^`\\]|\\.)*)`)"#).unwrap();
    let mut index = String::new();
    let mut files = Vec::new();
    collect_ts(&src.join("vs"), &mut files);
    files.sort();
    for file in files {
        let module = file.strip_prefix(&src).unwrap().with_extension("").to_string_lossy().replace('\\', "/");
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        for captures in call.captures_iter(&text) {
            let key = captures.get(1).or(captures.get(2)).or(captures.get(3)).unwrap().as_str();
            let message = captures.get(4).or(captures.get(5)).or(captures.get(6)).unwrap().as_str();
            if message.contains('\t') || message.contains('\n') {
                continue;
            }
            index.push_str(&format!("{module}\t{key}\t{message}\n"));
        }
    }
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    compile_russian(&index, &out);
    std::fs::write(out.join("nls_index.tsv"), index).unwrap();
    match std::env::var("CARGO_CFG_TARGET_OS").unwrap().as_str() {
        "macos" => {
            if std::env::var_os("CARGO_FEATURE_JDE_UI").is_some() {
                compile_horizon(&out);
            }
            embed_info_plist();
            render_app_icons();
        }
        "windows" => embed_windows_resources(&vscode),
        _ => {}
    }
}

/// The executable's icon and version resource (resources/win32/code.ico and the VERSIONINFO electron.rc fills):
/// Explorer, the taskbar and GPUI's window class (gpui_platform_windows `load_icon`, icon id 1) show port/AppIcon.ico,
/// ImageMagick's 16-256 px render of port/AppIcon.png.
fn embed_windows_resources(vscode: &Path) {
    let port = manifest_dir().join("../../../port");
    let upstream_package = vscode.join("package.json");
    let icon = port.join(if cfg!(feature = "jde-ui") { "preview/brand/Fusion.ico" } else { "AppIcon.ico" });
    for file in [icon.clone(), port.join("product.json"), upstream_package.clone()] {
        println!("cargo::rerun-if-changed={}", file.display());
    }
    let product: serde_json::Value = serde_json::from_slice(&std::fs::read(port.join("product.json")).unwrap()).unwrap();
    let package: serde_json::Value = serde_json::from_slice(&std::fs::read(&upstream_package).unwrap()).unwrap();
    let version = format!("{}.{}", package["version"].as_str().unwrap(), product["release"]);
    let name = product["nameLong"].as_str().unwrap();
    let executable = product["applicationName"].as_str().unwrap();
    let icon = icon.display().to_string().replace('\\', "/");
    let numbers = version.replace('.', ",");
    let rc = format!(
        "1 ICON \"{icon}\"\n1 VERSIONINFO\nFILEVERSION {numbers}\nPRODUCTVERSION {numbers}\nBEGIN\n  BLOCK \"StringFileInfo\"\n  BEGIN\n    BLOCK \"040904B0\"\n    BEGIN\n      VALUE \"CompanyName\", \"{name}\"\n      VALUE \"FileDescription\", \"{name}\"\n      VALUE \"FileVersion\", \"{version}\"\n      VALUE \"InternalName\", \"{executable}\"\n      VALUE \"OriginalFilename\", \"{executable}.exe\"\n      VALUE \"ProductName\", \"{name}\"\n      VALUE \"ProductVersion\", \"{version}\"\n    END\n  END\n  BLOCK \"VarFileInfo\"\n  BEGIN\n    VALUE \"Translation\", 0x409, 1200\n  END\nEND\n"
    );
    let path = Path::new(&std::env::var("OUT_DIR").unwrap()).join("rscode.rc");
    std::fs::write(&path, rc).unwrap();
    embed_resource::compile(&path, embed_resource::NONE).manifest_optional().unwrap();
}

/// An unbundled executable takes CFBundleName from its `__TEXT,__info_plist` section: the app menu and the Dock
/// name the product instead of the executable.
fn embed_info_plist() {
    let product = manifest_dir().join("../../../port/product.json");
    println!("cargo::rerun-if-changed={}", product.display());
    let product: serde_json::Value = serde_json::from_slice(&std::fs::read(&product).unwrap()).unwrap();
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>CFBundleName</key><string>{}</string><key>CFBundleDisplayName</key><string>{}</string></dict></plist>\n",
        product["nameShort"].as_str().unwrap(),
        product["nameLong"].as_str().unwrap()
    );
    let path = Path::new(&std::env::var("OUT_DIR").unwrap()).join("Info.plist");
    std::fs::write(&path, plist).unwrap();
    println!("cargo::rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}", path.display());
}

/// port/AppIcon.icon, port/AppIconBars.icon and port/AppIconBarsCream.icon rendered by Icon Composer's ictool, light (`Default`) and `Dark`,
/// as `<icon>-<rendition>.png`: the Dock icons app_icon.rs sets. 412 px in a 512 px canvas, Apple's 824/1024 icon grid.
fn render_app_icons() {
    let developer = std::process::Command::new("xcode-select").arg("-p").output().expect("xcode-select runs (Xcode installed)");
    let developer = String::from_utf8(developer.stdout).unwrap();
    let ictool = Path::new(developer.trim()).parent().unwrap().join("Applications/Icon Composer.app/Contents/Executables/ictool");
    let out = std::env::var("OUT_DIR").unwrap();
    for name in ["AppIcon", "AppIconBars", "AppIconBarsCream"] {
        let icon = manifest_dir().join(format!("../../../port/{name}.icon"));
        println!("cargo::rerun-if-changed={}", icon.display());
        for rendition in ["Default", "Dark"] {
            let png = Path::new(&out).join(format!("{name}-{rendition}.png"));
            if cfg!(feature = "jde-ui") && name == "AppIcon" {
                let fusion = manifest_dir().join("../../../port/preview/brand/Fusion.png");
                println!("cargo::rerun-if-changed={}", fusion.display());
                std::fs::copy(fusion, png).expect("Fusion for JDE");
                continue;
            }
            let rendered = std::process::Command::new(&ictool)
                .arg(&icon)
                .args(["--export-image", "--platform", "macOS", "--rendition", rendition, "--width", "412", "--height", "412", "--scale", "1", "--output-file"])
                .arg(&png)
                .stdout(std::process::Stdio::null())
                .status()
                .expect("ictool runs (Xcode 26 or later)");
            let padded = std::process::Command::new("sips").args(["-p", "512", "512"]).arg(&png).stdout(std::process::Stdio::null()).status().unwrap();
            assert!(rendered.success() && padded.success(), "rendering {} ({rendition}) failed", icon.display());
        }
    }
}

/// The .ts files of `dir`, without tests and type declarations.
fn collect_ts(dir: &Path, files: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "test" {
                collect_ts(&path, files);
            }
        } else if name.ends_with(".ts") && !name.ends_with(".d.ts") {
            files.push(path);
        }
    }
}

/// Keep JSON parsing and the join against TypeScript out of the application's startup.
fn compile_russian(index: &str, out: &Path) {
    use std::collections::BTreeMap;
    use std::fmt::Write;

    let pack_path = manifest_dir().join("../../i18n/ru/main.i18n.json");
    let local = manifest_dir().join("i18n");
    for path in [&pack_path, &local, &manifest_dir().join("src/nls/index.rs")] {
        println!("cargo::rerun-if-changed={}", path.display());
    }
    let pack: serde_json::Value = serde_json::from_slice(&std::fs::read(pack_path).unwrap()).unwrap();
    let mut messages = index::translations_from(index, &pack["contents"]);
    let mut keys = BTreeMap::new();
    for (module, entries) in pack["contents"].as_object().unwrap() {
        for (key, value) in entries.as_object().unwrap() {
            if let Some(value) = value.as_str().filter(|s| !s.is_empty()) {
                keys.insert(format!("{module}#{key}"), value.to_owned());
            }
        }
    }
    let mut files: Vec<_> = std::fs::read_dir(local).unwrap().map(|entry| entry.unwrap().path()).collect();
    files.sort();
    let mut seen = std::collections::BTreeSet::new();
    for path in files.iter().filter(|path| path.to_string_lossy().ends_with(".ru.json")) {
        let additions: BTreeMap<String, String> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        for (key, value) in additions {
            assert!(seen.insert(key.clone()), "Duplicate Russian translation for {key} in {}", path.display());
            assert!(!value.trim().is_empty(), "Empty Russian translation for {key}");
            if key.starts_with("vs/") && key.contains('#') {
                keys.insert(key, value);
            } else {
                messages.insert(key, value);
            }
        }
    }

    let mut code = String::new();
    for (name, table) in [("KEYS", keys), ("MESSAGES", messages)] {
        writeln!(code, "static {name}: &[(&str, &str)] = &[").unwrap();
        for (key, value) in table {
            writeln!(code, "({key:?}, {value:?}),").unwrap();
        }
        code.push_str("];\n");
    }
    std::fs::write(out.join("ru.rs"), code).unwrap();
}

/// Compile only the native surface adapter. The optional browser and UI live in jde.horizon.
fn compile_horizon(out: &Path) {
    use std::process::Command;
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        _ => panic!("unsupported macOS architecture"),
    };
    let object = out.join("horizon.o");
    let archive = out.join("libjde_horizon_view.a");
    println!("cargo::rerun-if-changed=src/webview/horizon.m");
    println!("cargo::rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    let deployment = std::env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "12.0".into());
    let compile = Command::new("xcrun")
        .args(["--sdk", "macosx", "clang", "-arch", arch, "-O2", "-fobjc-arc", "-fblocks"])
        .arg(format!("-mmacosx-version-min={deployment}"))
        .args(["-c", "src/webview/horizon.m", "-o"])
        .arg(&object).status().expect("compile the Horizon WebKit adapter");
    assert!(compile.success(), "could not compile Horizon");
    let pack = Command::new("xcrun").args(["ar","rcs"]).arg(archive).arg(object)
        .status().expect("archive the Horizon WebKit adapter");
    assert!(pack.success(), "could not archive Horizon");
    println!("cargo::rustc-link-search=native={}", out.display());
    println!("cargo::rustc-link-lib=static=jde_horizon_view");
    println!("cargo::rustc-link-lib=framework=WebKit");
}
