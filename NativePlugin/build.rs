use std::{env, fs, path::{Path, PathBuf}};

const SHADER_REVISION: &str = "cb01f2f238700eed7ec1c859be1737a9fbcdcb7c";

fn collect_files(dir: &Path, files: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).unwrap_or_else(|e| panic!("Cannot read shader directory {}: {e}", dir.display()));
    for entry in entries {
        let entry = entry.unwrap_or_else(|e| panic!("Cannot read shader entry: {e}"));
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, files);
        } else if path.is_file() {
            files.push(path);
        }
    }
}

fn main() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let shader_root = manifest.join("../Vendor/slang-shaders");
    let mut files = Vec::new();

    for folder in ["crt", "blurs", "include"] {
        let dir = shader_root.join(folder);
        if !dir.is_dir() {
            panic!("Required NTSCRT shader source folder is missing: {}", dir.display());
        }
        println!("cargo:rerun-if-changed={}", dir.display());
        collect_files(&dir, &mut files);
    }

    files.sort();
    if files.is_empty() {
        panic!("No NTSCRT CRT shader assets were found.");
    }

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is missing"));
    let generated = out_dir.join("shader_assets.rs");
    let mut source = format!(
        "pub const SHADER_ASSET_REVISION: &str = {:?};\npub static SHADER_ASSETS: &[(&str, &[u8])] = &[\n",
        SHADER_REVISION
    );

    for file in files {
        let relative = file.strip_prefix(&shader_root).expect("shader path escaped its source root");
        let relative = relative.to_string_lossy().replace('\\', "/");
        let absolute = fs::canonicalize(&file).expect("cannot canonicalize shader asset");
        let absolute = absolute.to_string_lossy().replace('\\', "/");
        source.push_str(&format!("    ({:?}, include_bytes!({:?})),\n", relative, absolute));
    }
    source.push_str("];\n");
    fs::write(&generated, source).expect("cannot write embedded shader asset index");

    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }

    println!("cargo:rerun-if-changed=native/vhs_native.cpp");
    println!("cargo:rerun-if-changed=native/tv_static_noise.cpp");
    println!("cargo:rerun-if-changed=native/static1.cpp");
    println!("cargo:rerun-if-changed=native/static2.cpp");
    println!("cargo:rerun-if-changed=native/custom_text_dialog.cpp");
    println!("cargo:rerun-if-changed=native/vhs_tracking_dsp.hpp");
    println!("cargo:rerun-if-changed=native/vhs_engine.hpp");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .include(manifest.join("native"))
        .file(manifest.join("native/vhs_native.cpp"))
        .file(manifest.join("native/tv_static_noise.cpp"))
        .file(manifest.join("native/static1.cpp"))
        .file(manifest.join("native/static2.cpp"))
        .file(manifest.join("native/custom_text_dialog.cpp"))
        .warnings(false)
        .compile("vhs_native");

    // Analog-NTSC original portable C++ DSP core. Keep the common sources unmodified.
    let analog_root = manifest.join("native/analog_ntsc");
    for path in [
        "analog_ntsc_bridge.cpp",
        "src/common/ntsc_params.cpp",
        "src/common/ntsc_processor.cpp",
        "src/common/ntsc_encoder.cpp",
        "src/common/ntsc_effects.cpp",
        "src/common/ntsc_decoder.cpp",
        "src/common/ntsc_signal.cpp",
    ] {
        println!("cargo:rerun-if-changed={}", analog_root.join(path).display());
    }
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .include(analog_root.join("include"))
        .file(analog_root.join("analog_ntsc_bridge.cpp"))
        .file(analog_root.join("src/common/ntsc_params.cpp"))
        .file(analog_root.join("src/common/ntsc_processor.cpp"))
        .file(analog_root.join("src/common/ntsc_encoder.cpp"))
        .file(analog_root.join("src/common/ntsc_effects.cpp"))
        .file(analog_root.join("src/common/ntsc_decoder.cpp"))
        .file(analog_root.join("src/common/ntsc_signal.cpp"))
        .warnings(false)
        .compile("analog_ntsc_core");

    // The after-effects entry-point macro catches Rust panics before they can unwind across the C ABI.
    println!("cargo:rustc-cfg=catch_panics");

    use pipl::*;
    pipl::plugin_build(vec![
        Property::Kind(PIPLType::AEEffect),
        Property::Name("VHS.M"),
        Property::Category("VHS.M"),
        Property::CodeWin64X86("EffectMain"),
        Property::AE_PiPL_Version { major: 2, minor: 0 },
        Property::AE_Effect_Spec_Version { major: 13, minor: 28 },
        Property::AE_Effect_Version { version: 0, subversion: 1, bugversion: 0, stage: Stage::Develop, build: 1 },
        Property::AE_Effect_Info_Flags(0),
        Property::AE_Effect_Global_OutFlags(OutFlags::NonParamVary | OutFlags::WideTimeInput | OutFlags::DeepColorAware),
        Property::AE_Effect_Global_OutFlags_2(OutFlags2::SupportsSmartRender | OutFlags2::AutomaticWideTimeInput | OutFlags2::ParamGroupStartCollapsedFlag | OutFlags2::FloatColorAware),
        Property::AE_Effect_Match_Name("VHS.M"),
        Property::AE_Reserved_Info(0),
        Property::AE_Effect_Support_URL("https://github.com/vamprieieuu/VHS.M"),
    ]);
}
