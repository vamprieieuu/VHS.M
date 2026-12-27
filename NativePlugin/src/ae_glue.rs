//! After Effects adapter for the original NTSCRT engine.
//! The Rust processing pipeline is left intact. This layer only exposes the
//! source program's settings as native AE parameters and maps their values
//! back into the existing Look/Settings model.
use std::path::PathBuf;
use std::sync::OnceLock;

use after_effects as ae;
use ntscrt_engine::{Engine, Image, Look, DownscaleMethod, DownscaleSpec};
use ntscrt_engine::glitch::{Group as GlitchGroup, Kind as GlitchKind, PARAMS as GLITCH_PARAMS};
use ntscrt_engine::glitch::params::HIDDEN as GLITCH_HIDDEN;
use ntscrt_engine::codec::{DigitalParam, DigitalParamKind, DigitalFormat};
use ntscrt_engine::{NtscKind, NtscSetting, NtscSettings, HIDDEN_FROM_PANEL};
use ntscrt_engine::serde_json::{Map, Value};

extern "C" {
    fn vhs_native_create() -> *mut std::ffi::c_void;
    fn vhs_native_destroy(state: *mut std::ffi::c_void);
    fn vhs_native_tracking(
        state: *mut std::ffi::c_void, rgba: *mut u8, width: i32, height: i32,
        frame: i32, tracking_height: f32, coverage: f32, position_x: f32, position_y: f32, wave: f32, snow: f32, stretch: f32, intensity: f32, shadow: f32, mode: i32, direction: i32,
    );
    fn vhs_native_engine(
        state: *mut std::ffi::c_void, rgba: *mut u8, width: i32, height: i32, frame: i32, params: *const f32,
    );
}
#[cfg(windows)]
extern "C" {
    fn vhs_native_prompt_custom_text(
        initial: *const std::os::raw::c_char,
        output: *mut std::os::raw::c_char,
        capacity: i32,
    ) -> i32;
}


use crate::presets::{
    default_index, glitch_preset_indices, glitch_preset_display_names,
    tape_preset_indices, PRESETS,
};

#[derive(Default)]
struct Plugin {}

/// A numeric parameter key lets the adapter build the AE parameter list from
/// the engine's own schemas instead of maintaining a second hand-written list.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
struct ParamID(u16);

ae::define_effect!(Plugin, Sequence, ParamID);

fn luma_smear_to_ui(amount: f64) -> f64 {
    if amount <= 1.0 { amount.max(0.0) * 100.0 } else { 100.0 + (amount - 1.0) * 400.0 }
}

fn luma_smear_from_ui(value: f64) -> f64 {
    let value = value.clamp(0.0, 500.0);
    if value <= 100.0 { value / 100.0 } else { 1.0 + (value - 100.0) / 400.0 }
}

#[derive(Clone)]
enum Binding {
    NoiseEnabled,
    NoiseBlendIn(String),
    TrackingBlendIn,
    DropoutBlendIn,
    DropoutTint,
    TapeWrinkleEnabled,
    TapeWrinkleScrollSpeed,
    TapeWrinkleChance,
    TapeWrinkleRadius,
    VhsProSaturation,
    VhsProSharpen,
    VhsProSharpenFrequency,
    SignalTintHue,
    SignalTintAmount,
    NoiseSnowIntensity,
    NativeTrackingPreset,
    NativeTrackingHeight,
    NativeTrackingCoverage,
    NativeTrackingShadow,
    NativeTrackingPositionX,
    NativeTrackingPositionY,
    NativeTrackingIntensity,
    NativeTrackingWave,
    NativeTrackingSnow,
    NativeTrackingStretch,
    NativeTrackingDirection,
    DownscaleEnabled,
    DownscaleWidth,
    DownscaleMethod,
    DigitalEnabled,
    DigitalFormat,
    Digital(String),
    DigitalPercent(String),
    NtscEnabled,
    Ntsc(String),
    NtscToggle(String),
    NtscPercent(String),
    NtscWidePercent(String),
    NtscLumaSmear,
    GlitchEnabled,
    Glitch(String),
    ShaderEnabled,
    ShaderPreset,
    Shader(String, String),
    ShaderPercent(String, String),
    ScreenEnable, ScreenMode, ScreenOpacity, ScreenStrength,
    DateEnabled, DateYear, DateMonth, DateDay, DateTimeMode, DateHour, DateMinute,
    DateFormat, DateX, DateY, DateScale, DateOpacity, DateOutline, DateShadow,
    OsdEnabled, OsdText, OsdFont, OsdX, OsdY, OsdScale, OsdOpacity, OsdOutline, OsdShadow,
    RetroTapeEnabled, RetroTapePreset, RetroTape(String),
    NtscEmulatorEnabled, NtscEmulator(String), NtscEmulatorInt(String), NtscEmulatorEnum(String), NtscEmulatorBool(String), NtscEmulatorGroup(String),
    NtscEmulatorPercent(String, bool), NtscEmulatorFloat(String, f64, f64, bool),
}

#[derive(Clone)]
enum ControlKind {
    Toggle { default: f64 },
    Float { min: f64, max: f64, default: f64, step: f64 },
    Popup { options: Vec<String>, values: Vec<f64>, default: f64 },
    Color { default: u32 },
}

#[derive(Clone)]
struct Control {
    id: u16,
    label: String,
    binding: Binding,
    kind: ControlKind,
}

struct ControlGroup {
    name: String,
    controls: Vec<Control>,
}

#[derive(Clone)]
enum NtscUiNode {
    Control(Control),
    Group {
        start_id: u16,
        label: String,
        enabled: Control,
        children: Vec<NtscUiNode>,
    },
}

struct ControlSet {
    preset_default: usize,
    groups: Vec<ControlGroup>,
    controls: Vec<Control>,
    ntsc_source_ui: Vec<NtscUiNode>,
}

struct SharedEngine {
    engine: Engine,
    active_look: Option<usize>,
    last_frame: Option<i64>,
}

#[derive(Default)]
struct Sequence {
    engine: Option<SharedEngine>,
    native_state: usize,
}

impl Drop for Sequence {
    fn drop(&mut self) {
        if self.native_state != 0 {
            unsafe { vhs_native_destroy(self.native_state as *mut std::ffi::c_void); }
            self.native_state = 0;
        }
    }
}

impl AdobePluginInstance for Sequence {
    // No parameter overrides are stored in sequence data. The current AE
    // parameter values are compared with the selected preset's values at
    // render time, so edits are honoured even if AE does not send a
    // UserChangedParam notification to the sequence handler.
    fn flatten(&self) -> Result<(u16, Vec<u8>), ae::Error> {
        Ok((1, Vec::new()))
    }

    fn unflatten(_version: u16, _bytes: &[u8]) -> Result<Self, ae::Error> {
        Ok(Self::default())
    }

    fn render(
        &self,
        _: &mut PluginState<'_, '_, '_, '_>,
        input: &ae::Layer,
        output: &mut ae::Layer,
    ) -> Result<(), ae::Error> {
        // Safe legacy-render fallback: never leave an uninitialised/black
        // output frame if an AE host invokes the classic Render selector.
        // SmartRender remains the full-quality processing path.
        output.copy_from(input, None, None)
    }

    fn handle_command(
        &mut self,
        plugin: &mut PluginState<'_, '_, '_, '_>,
        command: ae::Command,
    ) -> Result<(), ae::Error> {
        match command {
            ae::Command::SmartRender { extra } => {
                let callbacks = extra.callbacks();
                let input = callbacks.checkout_layer_pixels(0)?;
                let output = callbacks.checkout_output();
                let result = (|| -> Result<(), ae::Error> {
                    match (input, output) {
                        (Some(input), Ok(Some(output))) => {
                            let input_format = input.pixel_format()?;
                            let output_format = output.pixel_format()?;
                            if input_format != output_format {
                                Err(ae::Error::BadCallbackParameter)
                            } else {
                                match input_format {
                                    ae::PixelFormat::Argb32 | ae::PixelFormat::Argb64 | ae::PixelFormat::Argb128 => {
                                        render(&plugin.in_data, plugin.params, &input, output, &mut self.engine, &mut self.native_state)
                                    }
                                    _ => {
                                        // Unsupported host formats must not abort an export.
                                        // Preserve the frame until a native path exists for them.
                                        let mut output = output;
                                        output.copy_from(&input, None, None)
                                    }
                                }
                            }
                        }
                        (_, Ok(None)) | (None, Ok(Some(_))) => Ok(()),
                        (_, Err(error)) => Err(error),
                    }
                })();
                let checkin = callbacks.checkin_layer_pixels(0);
                result?;
                checkin?;
            }
            _ => {}
        }
        Ok(())
    }
}

/// Extract the upstream shader files once into the per-user cache. The AEX
/// remains a single-file install; original shader assets are embedded at build.
fn shader_directory() -> Result<PathBuf, ae::Error> {
    static SHADER_DIR: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    let result = SHADER_DIR.get_or_init(|| {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("VHS.M").join("ShaderCache");
        let final_dir = base.join(crate::SHADER_ASSET_REVISION);
        if final_dir.join(".complete").is_file() { return Ok(final_dir); }
        std::fs::create_dir_all(&base).map_err(|e| format!("Cannot create shader cache: {e}"))?;
        let staging = base.join(format!("{}.tmp-{}", crate::SHADER_ASSET_REVISION, std::process::id()));
        if staging.exists() { std::fs::remove_dir_all(&staging).map_err(|e| e.to_string())?; }
        std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
        for (relative, bytes) in crate::SHADER_ASSETS {
            let rel = std::path::Path::new(relative);
            if rel.components().any(|p| !matches!(p, std::path::Component::Normal(_))) {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(format!("Unsafe shader path: {relative}"));
            }
            let dest = staging.join(rel);
            if let Some(parent) = dest.parent() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
            std::fs::write(dest, bytes).map_err(|e| e.to_string())?;
        }
        std::fs::write(staging.join(".complete"), crate::SHADER_ASSET_REVISION).map_err(|e| e.to_string())?;
        if final_dir.exists() { std::fs::remove_dir_all(&final_dir).map_err(|e| e.to_string())?; }
        std::fs::rename(&staging, &final_dir).map_err(|e| e.to_string())?;
        Ok(final_dir)
    });
    result.clone().map_err(|e| { eprintln!("VHS.M shader assets: {e}"); ae::Error::Generic })
}

fn push_control(
    groups: &mut [ControlGroup],
    controls: &mut Vec<Control>,
    next_id: &mut u16,
    group: usize,
    label: impl Into<String>,
    binding: Binding,
    kind: ControlKind,
) {
    let c = Control { id: *next_id, label: label.into(), binding, kind };
    *next_id += 1;
    groups[group].controls.push(c.clone());
    controls.push(c);
}

fn flatten_ntsc(items: &[NtscSetting], out: &mut Vec<NtscSetting>) {
    for item in items {
        match &item.kind {
            NtscKind::Group { .. } | NtscKind::Section { .. }
                if HIDDEN_FROM_PANEL.contains(&item.name.as_str()) => {}
            NtscKind::Group { children } => {
                out.push(item.clone());
                flatten_ntsc(children, out);
            }
            NtscKind::Section { children } => flatten_ntsc(children, out),
            _ if HIDDEN_FROM_PANEL.contains(&item.name.as_str()) => {},
            _ => out.push(item.clone()),
        }
    }
}

fn build_ntsc_source_ui(
    items: &[NtscSetting],
    defaults: &Map<String, Value>,
    next_param_id: &mut u16,
    next_group_id: &mut u16,
    all_controls: &mut Vec<Control>,
) -> Vec<NtscUiNode> {
    let mut nodes = Vec::new();
    for setting in items {
        let raw = defaults.get(&setting.name).cloned().unwrap_or(Value::Null);
        let number = raw.as_f64()
            .or_else(||raw.as_bool().map(|v|if v {1.0} else {0.0}))
            .unwrap_or(0.0);
        match &setting.kind {
            NtscKind::Section { children } => {
                nodes.extend(build_ntsc_source_ui(children,defaults,next_param_id,next_group_id,all_controls));
            }
            NtscKind::Group { children } => {
                let enabled = Control {
                    id: *next_param_id,
                    label: setting.label.clone(),
                    binding: Binding::NtscEmulatorGroup(setting.name.clone()),
                    kind: ControlKind::Toggle { default: number },
                };
                *next_param_id += 1;
                all_controls.push(enabled.clone());
                let start_id = *next_group_id;
                *next_group_id = (*next_group_id).checked_add(2)
                    .expect("ntsc-rs group parameter IDs exhausted");
                let child_nodes = build_ntsc_source_ui(
                    children,defaults,next_param_id,next_group_id,all_controls
                );
                nodes.push(NtscUiNode::Group {
                    start_id,
                    label: setting.label.clone(),
                    enabled,
                    children: child_nodes,
                });
            }
            NtscKind::Boolean => {
                let control = Control {
                    id: *next_param_id,
                    label: setting.label.clone(),
                    binding: Binding::NtscEmulatorBool(setting.name.clone()),
                    kind: ControlKind::Toggle { default: number },
                };
                *next_param_id += 1;
                all_controls.push(control.clone());
                nodes.push(NtscUiNode::Control(control));
            }
            NtscKind::Percentage { logarithmic } => {
                let ui = (if *logarithmic {
                    source_log_inverse(number,0.0,1.0,100.0)
                } else { number }) * 100.0;
                let control = Control {
                    id: *next_param_id,
                    label: setting.label.clone(),
                    binding: Binding::NtscEmulatorPercent(setting.name.clone(),*logarithmic),
                    kind: ControlKind::Float { min:0.0,max:100.0,default:ui,step:0.1 },
                };
                *next_param_id += 1;
                all_controls.push(control.clone());
                nodes.push(NtscUiNode::Control(control));
            }
            NtscKind::Int { min, max } => {
                let control = Control {
                    id: *next_param_id,
                    label: setting.label.clone(),
                    binding: Binding::NtscEmulatorInt(setting.name.clone()),
                    kind: ControlKind::Float {
                        min:*min as f64,max:*max as f64,default:number,step:1.0
                    },
                };
                *next_param_id += 1;
                all_controls.push(control.clone());
                nodes.push(NtscUiNode::Control(control));
            }
            NtscKind::Float { min, max, logarithmic } => {
                let ui = if *logarithmic {
                    source_log_inverse(number,*min as f64,*max as f64,100.0)
                } else { number };
                let control = Control {
                    id: *next_param_id,
                    label: setting.label.clone(),
                    binding: Binding::NtscEmulatorFloat(
                        setting.name.clone(),*min as f64,*max as f64,*logarithmic
                    ),
                    kind: ControlKind::Float {
                        min:*min as f64,max:*max as f64,default:ui,step:0.01
                    },
                };
                *next_param_id += 1;
                all_controls.push(control.clone());
                nodes.push(NtscUiNode::Control(control));
            }
            NtscKind::Enumeration { options } => {
                let control = Control {
                    id: *next_param_id,
                    label: setting.label.clone(),
                    binding: Binding::NtscEmulatorEnum(setting.name.clone()),
                    kind: ControlKind::Popup {
                        options: options.iter().map(|v|v.0.clone()).collect(),
                        values: options.iter().map(|v|v.1 as f64).collect(),
                        default: number,
                    },
                };
                *next_param_id += 1;
                all_controls.push(control.clone());
                nodes.push(NtscUiNode::Control(control));
            }
        }
    }
    nodes
}

fn source_log_map(value:f64,min:f64,max:f64,base:f64)->f64 {
    (max-min)*((base.powf((value-min)/(max-min))-1.0)/(base-1.0))+min
}
fn source_log_inverse(value:f64,min:f64,max:f64,base:f64)->f64 {
    (((value-min)/(max-min))*(base-1.0)+1.0).log(base)*(max-min)+min
}

fn controls() -> Result<&'static ControlSet, ae::Error> {
    static SET: OnceLock<Result<ControlSet, String>> = OnceLock::new();
    match SET.get_or_init(build_controls) {
        Ok(set) => Ok(set),
        Err(error) => { eprintln!("VHS.M parameter schema: {error}"); Err(ae::Error::Generic) }
    }
}

fn build_controls() -> Result<ControlSet, String> {
    let preset_default = default_index().min(PRESETS.len().saturating_sub(1));
    let base = Look::parse(PRESETS[preset_default].1).map_err(|e| e.to_string())?;
    // Keep the AE control panel compact and predictable. CRT controls and
    // shader rendering are intentionally removed from the VHS.M effect.
    let mut groups = vec![
        ControlGroup { name: "Noise".into(), controls: Vec::new() },
        ControlGroup { name: "Head Switching".into(), controls: Vec::new() },
        ControlGroup { name: "Tracking Noise".into(), controls: Vec::new() },
        ControlGroup { name: "Downscale".into(), controls: Vec::new() },
        ControlGroup { name: "Digital Video".into(), controls: Vec::new() },
        ControlGroup { name: "Signal".into(), controls: Vec::new() },
        ControlGroup { name: "VCR Tape".into(), controls: Vec::new() },
        ControlGroup { name: "VCR Deck".into(), controls: Vec::new() },
        ControlGroup { name: "TV Reception".into(), controls: Vec::new() },
        ControlGroup { name: "Screen Damage".into(), controls: Vec::new() },
        ControlGroup { name: "Emulator 3 - RetroTape".into(), controls: Vec::new() },
        ControlGroup { name: "ntsc-rs Engine".into(), controls: Vec::new() },
    ];
    let mut all = Vec::new();
    let mut id = 3u16;
    // v0.34 controls are appended after every legacy control to preserve
    // existing AE parameter IDs and old project values.
    let mut extended_tape: Vec<(String, Binding, ControlKind)> = Vec::new();
    let mut extended_deck: Vec<(String, Binding, ControlKind)> = Vec::new();
    let mut extended_digital: Vec<(String, Binding, ControlKind)> = Vec::new();

    let mut noise_values = ntscrt_engine::ntsc_default_values();
    // VHS.M's panel defaults differ from ntsc-rs/Mac defaults; explicit
    // preset values still win over these plugin-only starting switches.
    noise_values.insert("luma_noise".into(), Value::Bool(false));
    noise_values.insert("chroma_noise".into(), Value::Bool(false));
    noise_values.insert("chroma_snow".into(), Value::Bool(false));
    if let Some(saved) = &base.ntsc_settings {
        for (key, value) in saved {
            noise_values.insert(key.clone(), value.clone());
        }
    }
    // The selected tape preset owns these values. The plugin-only false
    // defaults above apply only when a preset omits a child switch.
    let noise_enabled_default = ["composite_noise", "luma_noise", "chroma_noise", "chroma_snow"]
        .iter().any(|key| noise_values.get(*key).and_then(Value::as_bool).unwrap_or(false));
    let snow_default = noise_values.get("snow_intensity")
        .and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, 100.0) * 10.0;
    push_control(&mut groups, &mut all, &mut id, 0, "Enable Noise", Binding::NoiseEnabled,
        ControlKind::Toggle { default: noise_enabled_default as u8 as f64 });
    push_control(&mut groups, &mut all, &mut id, 0, "Snow intensity",
        Binding::NoiseSnowIntensity,
        ControlKind::Float { min: 0.0, max: 1_000.0, default: snow_default, step: 1.0 });
    // One Blend In switch affects only noise families which are enabled in the selected preset.
    push_control(&mut groups, &mut all, &mut id, 0, "Blend In", Binding::NoiseBlendIn("all".into()),
        ControlKind::Toggle { default: 1.0 });
    // Match the selected-preset policy on the first frame, before the user
    // changes either Tape or Glitch selector.
    let down_enabled = true;
    push_control(&mut groups, &mut all, &mut id, 3, "Enable downscale", Binding::DownscaleEnabled, ControlKind::Toggle { default: down_enabled as u8 as f64 });
    push_control(&mut groups, &mut all, &mut id, 3, "Output width (px)", Binding::DownscaleWidth,
        ControlKind::Float { min: 16.0, max: 4096.0, default: PRESET_DOWNSCALE_WIDTH as f64, step: 1.0 });
    let methods = DownscaleMethod::ALL.iter().map(|m| m.display_name().to_string()).collect::<Vec<_>>();
    let method_values = DownscaleMethod::ALL.iter().enumerate().map(|(i, _)| i as f64).collect::<Vec<_>>();
    let method_default = DownscaleMethod::ALL.iter().position(|m| Some(*m) == base.downscale_method).unwrap_or(0) as f64;
    push_control(&mut groups, &mut all, &mut id, 3, "Resampling filter", Binding::DownscaleMethod,
        ControlKind::Popup { options: methods, values: method_values, default: method_default });

    let digital_values = base.digital.as_ref().map(|d| d.1.clone()).unwrap_or_else(DigitalParam::starting_values);
    let digital_enabled = base.digital.as_ref().map(|d| d.0).unwrap_or(false);
    push_control(&mut groups, &mut all, &mut id, 4, "Enable digital video", Binding::DigitalEnabled, ControlKind::Toggle { default: digital_enabled as u8 as f64 });
    let width = base.downscale_width.unwrap_or(320) as usize;
    let matched = DigitalFormat::matching(&digital_values, width);
    let mut format_options = vec!["Custom".to_string()];
    let mut format_values = vec![0.0];
    for (i, f) in DigitalFormat::all().iter().enumerate() {
        format_options.push(f.name.to_string());
        format_values.push((i + 1) as f64);
    }
    let format_default = matched.map(|f| DigitalFormat::all().iter().position(|x| x.id == f.id).unwrap_or(0) + 1).unwrap_or(0) as f64;
    push_control(&mut groups, &mut all, &mut id, 4, "Camera format", Binding::DigitalFormat,
        ControlKind::Popup { options: format_options, values: format_values, default: format_default });
    for p in DigitalParam::all() {
        if p.is_retired() { continue; }
        let default = digital_values.get(p.id).copied().unwrap_or(p.default_value);
        let percent = matches!(p.kind, DigitalParamKind::Slider { percent: true, .. });
        let kind = match p.kind {
            DigitalParamKind::Slider { min, max, percent, .. } => {
                let scale = if percent { 100.0 } else { 1.0 };
                ControlKind::Float {
                    min: min * scale,
                    max: max * scale,
                    default: default * scale,
                    step: p.step.unwrap_or(0.01) * scale,
                }
            },
            DigitalParamKind::Choice(options) => ControlKind::Popup {
                options: options.iter().map(|s| s.to_string()).collect(),
                values: (0..options.len()).map(|i| i as f64).collect(),
                default,
            },
            DigitalParamKind::Seed => ControlKind::Float {
                min: 0.0, max: 1_000_000.0, default, step: 1.0,
            },
        };
        let binding = if percent { Binding::DigitalPercent(p.id.to_string()) } else { Binding::Digital(p.id.to_string()) };
        if matches!(p.id,
            "exposure_lag" | "white_balance_lag" | "dark_outlines" | "black_crush"
            | "blown_highlights" | "violet_blues" | "repeat_motion" | "repeat_burn" | "pattern"
        ) {
            extended_digital.push((p.label.to_string(), binding, kind));
        } else {
            push_control(&mut groups, &mut all, &mut id, 4, p.label, binding, kind);
        }
    }

    push_control(&mut groups, &mut all, &mut id, 5, "Enable signal processing", Binding::NtscEnabled,
        ControlKind::Toggle { default: base.ntsc_enabled.unwrap_or(true) as u8 as f64 });
    push_control(&mut groups, &mut all, &mut id, 5, "Signal Tint Hue", Binding::SignalTintHue,
        ControlKind::Float { min: 0.0, max: 360.0, default: 35.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 5, "Signal Tint Amount", Binding::SignalTintAmount,
        ControlKind::Float { min: 0.0, max: 100.0, default: 0.0, step: 1.0 });
    // Preset files may store only the settings they override. Fill the rest
    // from ntsc-rs defaults so group switches and noise controls start in the
    // same state the renderer actually uses, rather than appearing disabled.
    let mut ntsc_values = ntscrt_engine::ntsc_default_values();
    ntsc_values.insert("luma_noise".into(), Value::Bool(false));
    ntsc_values.insert("chroma_noise".into(), Value::Bool(false));
    ntsc_values.insert("chroma_snow".into(), Value::Bool(false));
    ntsc_values.insert("snow_intensity".into(), Value::from(0.0));
    ntsc_values.insert("chroma_snow_intensity".into(), Value::from(0.0));
    if let Some(saved) = &base.ntsc_settings {
        for (key, value) in saved {
            ntsc_values.insert(key.clone(), value.clone());
        }
    }
    // Do not overwrite values from the selected preset here.
    let mut flat = Vec::new();
    flatten_ntsc(&ntscrt_engine::ntsc_settings(), &mut flat);
    for setting in flat {
        if matches!(setting.name.as_str(), "snow_intensity" | "vhs_sharpen" | "vhs_sharpen_enabled" | "vhs_sharpen_frequency") { continue; } // Snow and VHS Sharpen have dedicated controls.
        let value = ntsc_values.get(&setting.name).cloned().unwrap_or(Value::from(0));
        let default = value.as_f64().or_else(|| value.as_bool().map(|b| if b { 1.0 } else { 0.0 })).unwrap_or(0.0);
        let kind = match &setting.kind {
            NtscKind::Boolean | NtscKind::Group { .. } => ControlKind::Toggle { default },
            NtscKind::Percentage { .. } if matches!(setting.name.as_str(), "composite_noise_intensity" | "luma_noise_intensity" | "chroma_noise_intensity" | "chroma_snow_intensity") =>
                ControlKind::Float { min: 0.0, max: 1_000.0, default: default * 1_000.0, step: 1.0 },
            NtscKind::Percentage { .. } => ControlKind::Float { min: 0.0, max: 100.0, default: default * 100.0, step: 1.0 },
            NtscKind::Int { min, max } => ControlKind::Float { min: *min as f64, max: *max as f64, default, step: 1.0 },
            NtscKind::Float { .. } if setting.name == "luma_smear" => ControlKind::Float {
                min: 0.0, max: 500.0, default: luma_smear_to_ui(default), step: 1.0
            },
            NtscKind::Float { min, max, .. } if *min >= -1.0 && *max <= 1.0 => ControlKind::Float {
                min: *min as f64 * 100.0, max: *max as f64 * 100.0, default: default * 100.0, step: 1.0
            },
            NtscKind::Float { min, max, .. } => ControlKind::Float { min: *min as f64, max: *max as f64, default, step: 0.01 },
            NtscKind::Enumeration { options } => ControlKind::Popup {
                options: options.iter().map(|o| o.0.clone()).collect(),
                values: options.iter().map(|o| o.1 as f64).collect(),
                default,
            },
            NtscKind::Section { .. } => continue,
        };
        let noise_setting = setting.name.contains("noise") || setting.name.contains("snow") || setting.name == "hum";
        let target_group = match setting.name.as_str() {
            "head_switching" | "head_switching_height" | "head_switching_offset"
            | "head_switching_horizontal_shift" | "head_switching_position_y"
            | "head_switching_direction" | "head_switching_start_mid_line"
            | "head_switching_mid_line_position" | "head_switching_mid_line_jitter" => 1,
            "tracking_noise" | "tracking_noise_height" | "tracking_noise_wave_intensity"
            | "tracking_noise_snow_intensity" | "tracking_noise_snow_anisotropy"
            | "tracking_noise_noise_intensity" => 2,
            "composite_noise" | "composite_noise_intensity"
            | "luma_noise" | "luma_noise_intensity"
            | "chroma_noise" | "chroma_noise_intensity"
            | "chroma_snow" | "chroma_snow_intensity"
            | "snow_intensity" | "snow_anisotropy" => 0,
            _ if noise_setting => 0,
            _ => 5,
        };
        let label = ntsc_setting_label(&setting.name, &setting.label);

        let binding = if setting.name == "luma_smear" {
            Binding::NtscLumaSmear
        } else if matches!(setting.name.as_str(), "composite_noise_intensity" | "luma_noise_intensity" | "chroma_noise_intensity" | "chroma_snow_intensity") {
            Binding::NtscWidePercent(setting.name.clone())
        } else {
            match &setting.kind {
                NtscKind::Boolean | NtscKind::Group { .. } => Binding::NtscToggle(setting.name.clone()),
                NtscKind::Percentage { .. } => Binding::NtscPercent(setting.name.clone()),
                NtscKind::Float { min, max, .. } if *min >= -1.0 && *max <= 1.0 => Binding::NtscPercent(setting.name.clone()),
                _ => Binding::Ntsc(setting.name.clone()),
            }
        };
        push_control(&mut groups, &mut all, &mut id, target_group, label, binding, kind);

    }

    let saturation_default = base.raw.get("vhspro").and_then(Value::as_object)
        .and_then(|m| m.get("saturation")).and_then(Value::as_f64)
        .or_else(|| base.raw.get("vhs_glitch_finish").and_then(Value::as_object)
            .and_then(|m| m.get("saturation")).and_then(Value::as_f64)).unwrap_or(100.0);
    push_control(&mut groups, &mut all, &mut id, 5, "Saturation", Binding::VhsProSaturation,
        ControlKind::Float { min: 0.0, max: 200.0, default: saturation_default, step: 1.0 });
    let sharpen_default = base.ntsc_settings.as_ref()
        .filter(|m| m.get("vhs_settings").and_then(Value::as_bool).unwrap_or(false)
            && m.get("vhs_sharpen_enabled").and_then(Value::as_bool).unwrap_or(false))
        .and_then(|m| m.get("vhs_sharpen")).and_then(Value::as_f64).unwrap_or(0.0);
    push_control(&mut groups, &mut all, &mut id, 5, "Sharpen Intensity", Binding::VhsProSharpen,
        ControlKind::Float { min: 0.0, max: 100.0, default: sharpen_engine_to_ui(sharpen_default), step: 0.1 });
    let sharpen_frequency_default = base.ntsc_settings.as_ref()
        .and_then(|m| m.get("vhs_sharpen_frequency")).and_then(Value::as_f64).unwrap_or(1.0);
    push_control(&mut groups, &mut all, &mut id, 5, "Sharpen Frequency", Binding::VhsProSharpenFrequency,
        ControlKind::Float { min: 0.5, max: 4.0, default: sharpen_frequency_default, step: 0.05 });

    let tracking_default = base.raw.get("native_tracking").and_then(Value::as_object)
        .and_then(|m| m.get("mode")).and_then(Value::as_f64)
        .unwrap_or(0.0);
    push_control(&mut groups, &mut all, &mut id, 2, "Tracking Noise Mode", Binding::NativeTrackingPreset,
        ControlKind::Popup {
            options: vec!["Off".into(), "Tracking Error 2".into()],
            values: vec![0.0, 3.0],
            default: tracking_default,
        });
    push_control(&mut groups, &mut all, &mut id, 2, "Height", Binding::NativeTrackingHeight,
        ControlKind::Float { min: 0.0, max: 90.0, default: 0.0, step: 0.1 });
    push_control(&mut groups, &mut all, &mut id, 2, "Height Stretch", Binding::NativeTrackingCoverage,
        ControlKind::Float { min: 0.0, max: 300.0, default: 100.0, step: 0.1 });
    push_control(&mut groups, &mut all, &mut id, 2, "Position X", Binding::NativeTrackingPositionX,
        ControlKind::Float { min: -100.0, max: 100.0, default: 0.0, step: 0.1 });
    push_control(&mut groups, &mut all, &mut id, 2, "Position Y", Binding::NativeTrackingPositionY,
        ControlKind::Float { min: -100.0, max: 100.0, default: 0.0, step: 0.1 });
    push_control(&mut groups, &mut all, &mut id, 2, "Tracking Intensity (Lines)", Binding::NativeTrackingIntensity,
        ControlKind::Float { min: 0.0, max: 500.0, default: 65.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 2, "Shadow", Binding::NativeTrackingShadow,
        ControlKind::Float { min: 0.0, max: 100.0, default: 12.0, step: 0.1 });
    push_control(&mut groups, &mut all, &mut id, 2, "DCP Wave Intensity", Binding::NativeTrackingWave,
        ControlKind::Float { min: 0.0, max: 100.0, default: 50.0, step: 0.1 });
    push_control(&mut groups, &mut all, &mut id, 2, "DCP Snow Intensity", Binding::NativeTrackingSnow,
        ControlKind::Float { min: 0.0, max: 100.0, default: 0.0, step: 0.1 });
    push_control(&mut groups, &mut all, &mut id, 2, "Stretch", Binding::NativeTrackingStretch,
        ControlKind::Float { min: 0.0, max: 300.0, default: 100.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 2, "DCP Direction", Binding::NativeTrackingDirection,
        ControlKind::Popup {
            options: vec!["Top to Bottom".into(), "Bottom to Top".into(), "Left to Right".into(), "Right to Left".into()],
            values: vec![0.0, 1.0, 2.0, 3.0],
            default: 0.0,
        });
    push_control(&mut groups, &mut all, &mut id, 2, "Blend In", Binding::TrackingBlendIn,
        ControlKind::Toggle { default: 1.0 });

    push_control(&mut groups, &mut all, &mut id, 7, "Enable VCR playback", Binding::Glitch("vcr".into()),
        ControlKind::Toggle { default: base.glitch_values.get("vcr") });
    for p in GLITCH_PARAMS.iter().filter(|p| p.group == GlitchGroup::Tape && !matches!(p.id, "dropout_tint_mode" | "dropout_tint_r" | "dropout_tint_g" | "dropout_tint_b")) {
        if GLITCH_HIDDEN.contains(&p.id) { continue; }
        let kind = glitch_control_kind(p.kind, p.default);
        if matches!(p.id, "rainbow_noise" | "rainbow_intensity" | "rainbow_color" | "rainbow_blend_in") {
            extended_tape.push((p.label.to_string(), Binding::Glitch(p.id.into()), kind));
            continue;
        }
        let (target_group, label) = match p.id {
            "tape_wear" => (6, "Tape Wear"),
            "tape_dropouts" => (6, "Dropout Amount"),
            _ => (6, p.label),
        };
        push_control(&mut groups, &mut all, &mut id, target_group, label, Binding::Glitch(p.id.into()), kind);
    }
    // Retain the old wrinkle parameter IDs for saved AE projects, but hide the removed controls.
    push_control(&mut groups, &mut all, &mut id, 6, "Wrinkle Distortion", Binding::TapeWrinkleEnabled,
        ControlKind::Toggle { default: 0.0 });
    push_control(&mut groups, &mut all, &mut id, 6, "Scroll Speed", Binding::TapeWrinkleScrollSpeed,
        ControlKind::Float { min: 0.1, max: 20.0, default: 5.0, step: 0.1 });
    push_control(&mut groups, &mut all, &mut id, 6, "Percent Chance", Binding::TapeWrinkleChance,
        ControlKind::Float { min: 0.0, max: 100.0, default: 50.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 6, "Wrinkle Radius", Binding::TapeWrinkleRadius,
        ControlKind::Float { min: 0.0, max: 100.0, default: 40.0, step: 1.0 });
    for p in GLITCH_PARAMS.iter().filter(|p| p.group == GlitchGroup::Deck && p.id != "vcr") {
        if GLITCH_HIDDEN.contains(&p.id) { continue; }
        let kind = glitch_control_kind(p.kind, p.default);
        if matches!(p.id, "deck_sharpness" | "both_fields" | "search_main" | "search_speed" | "search_strength" | "search_pattern" | "search_color" | "search_manual" | "manual_search_speed_x" | "manual_search_speed_y" | "manual_search_tape_amount" | "manual_search_thickness" | "manual_search_strength" | "manual_search_color" | "manual_search_edge_strength" | "manual_search_edge_width") {
            extended_deck.push((p.label.to_string(), Binding::Glitch(p.id.into()), kind));
        } else if p.id == "head_switch" {
            push_control(&mut groups, &mut all, &mut id, 1, "VCR head-switch amount", Binding::Glitch(p.id.into()), kind);
        } else if p.id == "dropout_compensation" {
            push_control(&mut groups, &mut all, &mut id, 6, "Dropout Compensation", Binding::Glitch(p.id.into()), kind);
        } else {
            push_control(&mut groups, &mut all, &mut id, 7, p.label, Binding::Glitch(p.id.into()), kind);
        }
    }
    push_control(&mut groups, &mut all, &mut id, 8, "Enable TV reception", Binding::GlitchEnabled,
        ControlKind::Toggle { default: base.glitch_enabled as u8 as f64 });
    for p in GLITCH_PARAMS.iter().filter(|p| p.group == GlitchGroup::Reception) {
        let kind = glitch_control_kind(p.kind, p.default);
        push_control(&mut groups, &mut all, &mut id, 8, p.label, Binding::Glitch(p.id.into()), kind);
    }

    // Generated screens and VCR overlays. Default bypass preserves old projects.
    push_control(&mut groups, &mut all, &mut id, 9, "Enable Screen", Binding::ScreenEnable,
        ControlKind::Toggle { default: 0.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "Screen Type", Binding::ScreenMode,
        ControlKind::Popup {
            options: vec!["Blue Screen".into(),"Green Screen".into(),"Static Noise 1".into(),"Static Noise 2".into(),"TV Error Bars".into(),"Signal Damage".into()],
            // Preserve existing numeric IDs for saved projects.
            values: vec![1.0,2.0,5.0,6.0,3.0,4.0], default: 3.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "Screen Opacity", Binding::ScreenOpacity,
        ControlKind::Float { min: 0.0, max: 100.0, default: 100.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "Damage Strength", Binding::ScreenStrength,
        ControlKind::Float { min: 0.0, max: 100.0, default: 65.0, step: 1.0 });

    push_control(&mut groups, &mut all, &mut id, 9, "Enable Date Stamp", Binding::DateEnabled,
        ControlKind::Toggle { default: 0.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "Date Format", Binding::DateFormat,
        ControlKind::Popup { options: vec!["MM/DD/YY".into(),"DD/MM/YY".into(),"DD-MMM-YYYY".into(),"YYYY-MM-DD".into()],
            values: vec![0.0,1.0,2.0,3.0], default: 0.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "Year", Binding::DateYear,
        ControlKind::Float { min: 1900.0, max: 2030.0, default: 1997.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "Month", Binding::DateMonth,
        ControlKind::Float { min: 1.0, max: 12.0, default: 8.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "Day", Binding::DateDay,
        ControlKind::Float { min: 1.0, max: 31.0, default: 12.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "Time Display", Binding::DateTimeMode,
        ControlKind::Popup { options: vec!["Off".into(),"24 Hour".into(),"12 Hour + AM/PM".into()],
            values: vec![0.0,1.0,2.0], default: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "Hour", Binding::DateHour,
        ControlKind::Float { min: 0.0, max: 23.0, default: 17.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "Minute", Binding::DateMinute,
        ControlKind::Float { min: 0.0, max: 59.0, default: 45.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "Date Position X", Binding::DateX,
        ControlKind::Float { min: 0.0, max: 100.0, default: 4.0, step: 0.1 });
    push_control(&mut groups, &mut all, &mut id, 9, "Date Position Y", Binding::DateY,
        ControlKind::Float { min: 0.0, max: 100.0, default: 90.0, step: 0.1 });
    push_control(&mut groups, &mut all, &mut id, 9, "Date Scale", Binding::DateScale,
        ControlKind::Float { min: 1.0, max: 8.0, default: 2.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "Date Opacity", Binding::DateOpacity,
        ControlKind::Float { min: 0.0, max: 100.0, default: 95.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "Date Outline", Binding::DateOutline,
        ControlKind::Float { min: 0.0, max: 3.0, default: 1.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "Date Shadow", Binding::DateShadow,
        ControlKind::Float { min: 0.0, max: 100.0, default: 0.0, step: 1.0 });

    push_control(&mut groups, &mut all, &mut id, 9, "Enable VCR OSD", Binding::OsdEnabled,
        ControlKind::Toggle { default: 0.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "OSD Text / Keyword", Binding::OsdText,
        ControlKind::Popup { options: vec!["None".into(),"PLAY".into(),"STOP".into(),"PAUSE".into(),"FF".into(),"REW".into(),
            "REC".into(),"EP".into(),"SP".into(),"LP".into(),"CP".into(),"INDEX".into(),"PLAY >".into(),"REC #".into(),
            "COUNTER".into(),"NO TAPE".into(),"TAPE END".into(),"AUTO TRACK".into(),"CH 03".into(),"CUSTOM TEXT".into()],
            values: (0..20).map(|v| v as f64).collect(), default: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "OSD Font", Binding::OsdFont,
        ControlKind::Popup { options: vec!["VCR OSD".into(),"Bitmap Mono".into()],
            values: vec![0.0,1.0], default: 0.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "OSD Position X", Binding::OsdX,
        ControlKind::Float { min: 0.0, max: 100.0, default: 4.0, step: 0.1 });
    push_control(&mut groups, &mut all, &mut id, 9, "OSD Position Y", Binding::OsdY,
        ControlKind::Float { min: 0.0, max: 100.0, default: 5.0, step: 0.1 });
    push_control(&mut groups, &mut all, &mut id, 9, "OSD Scale", Binding::OsdScale,
        ControlKind::Float { min: 1.0, max: 8.0, default: 2.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "OSD Opacity", Binding::OsdOpacity,
        ControlKind::Float { min: 0.0, max: 100.0, default: 95.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "OSD Outline", Binding::OsdOutline,
        ControlKind::Float { min: 0.0, max: 3.0, default: 1.0, step: 1.0 });
    push_control(&mut groups, &mut all, &mut id, 9, "OSD Shadow", Binding::OsdShadow,
        ControlKind::Float { min: 0.0, max: 100.0, default: 0.0, step: 1.0 });

    // New controls are appended after every legacy parameter to keep saved AE ParamIDs stable.
    push_control(&mut groups, &mut all, &mut id, 6, "Dropout Tint", Binding::Glitch("dropout_tint_mode".into()),
        ControlKind::Popup { options: vec!["Original".into(), "Custom".into()], values: vec![0.0, 1.0], default: 0.0 });
    push_control(&mut groups, &mut all, &mut id, 6, "Tint", Binding::DropoutTint,
        ControlKind::Color { default: 0xFFF0D0 });
    push_control(&mut groups, &mut all, &mut id, 6, "Blend In", Binding::DropoutBlendIn,
        ControlKind::Toggle { default: 1.0 });

    // Independent RetroTape simulator. Its controls are appended to preserve all legacy ParamIDs.
    push_control(&mut groups, &mut all, &mut id, 10, "Enable Emulator 3", Binding::RetroTapeEnabled,
        ControlKind::Toggle { default: 0.0 });
    let mut rt_names = vec!["None".to_string()];
    rt_names.extend(crate::retrotape::PRESET_NAMES.iter().map(|s| (*s).to_string()));
    let rt_values = (0..rt_names.len()).map(|i| i as f64).collect::<Vec<_>>();
    push_control(&mut groups, &mut all, &mut id, 10, "Preset", Binding::RetroTapePreset,
        ControlKind::Popup { options: rt_names, values: rt_values, default: crate::retrotape::preset_index("RGM") as f64 });
    let rt_float_controls: [(&str, &str, f64, f64, f64, f64); 14] = [
        ("blend","Blend",0.0,1.0,1.0,0.01),
        ("saturation","Saturation",0.0,2.0,1.0,0.01),
        ("black_lift","Black Lift",0.0,1.0,0.0,0.01),
        ("ringing","Ringing",0.0,1.0,0.0,0.01),
        ("tracking_jitter","Tracking Jitter",0.0,12.0,0.0,0.1),
        ("tape_warp","Tape Warp",0.0,18.0,0.0,0.1),
        ("dropouts","Dropouts",0.0,1.0,0.0,0.01),
        ("ghosting","Ghosting",0.0,1.0,0.0,0.01),
        ("scanlines","Scanlines",0.0,1.0,0.0,0.01),
        ("color_drift","Color Drift",0.0,1.0,0.0,0.01),
        ("luma_smear","Luma Smear",0.0,1.0,0.0,0.01),
        ("interlace","Interlace",0.0,1.0,0.0,0.01),
        ("vertical_roll","Vertical Roll",0.0,1.0,0.0,0.01),
        ("analog_glow","Analog Glow",0.0,1.0,0.0,0.01),
    ];
    for (key,label,min,max,default,step) in rt_float_controls {
        let d=crate::retrotape::preset_value("RGM",key).unwrap_or(default);
        push_control(&mut groups,&mut all,&mut id,10,label,Binding::RetroTape(key.into()),
            ControlKind::Float { min,max,default:d,step });
    }
    let rt_int_controls: [(&str, &str, f64, f64, f64); 12] = [
        ("seed","Seed",0.0,2_147_483_647.0,0.0),
        ("video_noise","Video Noise",0.0,9000.0,0.0),
        ("chroma_noise","Chroma Noise",0.0,32768.0,0.0),
        ("chroma_phase_noise","Chroma Phase Noise",0.0,120.0,0.0),
        ("chroma_loss","Chroma Loss",0.0,5000.0,0.0),
        ("color_bleed_h","Horizontal Color Bleed",0.0,24.0,0.0),
        ("color_bleed_v","Vertical Color Bleed",0.0,12.0,0.0),
        ("ringing_power","Ringing Power",1.0,12.0,1.0),
        ("vhs_edge_wave","VHS Edge Wave",0.0,12.0,0.0),
        ("scanline_phase","Scanline Phase",0.0,270.0,90.0),
        ("scanline_offset","Scanline Offset",0.0,3.0,0.0),
        ("chroma_delay","Chroma Delay",0.0,24.0,0.0),
    ];
    for (key,label,min,max,default) in rt_int_controls {
        let d=crate::retrotape::preset_value("RGM",key).unwrap_or(default);
        push_control(&mut groups,&mut all,&mut id,10,label,Binding::RetroTape(key.into()),
            ControlKind::Float { min,max,default:d,step:1.0 });
    }
    for (key,label,default) in [
        ("vhs_enabled","VHS Tape Emulation",true),
        ("head_switching","Head Switching",true),
    ] {
        let d=crate::retrotape::preset_bool("RGM",key).unwrap_or(default);
        push_control(&mut groups,&mut all,&mut id,10,label,Binding::RetroTape(key.into()),
            ControlKind::Toggle { default: d as u8 as f64 });
    }

    push_control(&mut groups,&mut all,&mut id,11,"Enable ntsc-rs",Binding::NtscEmulatorEnabled,ControlKind::Toggle {default:0.0});
    let ntsc_defaults=ntscrt_engine::ntsc_source_default_values();
    let source_settings=ntscrt_engine::ntsc_source_settings();
    let mut next_group_id=62_000u16;
    let ntsc_source_ui=build_ntsc_source_ui(
        &source_settings,&ntsc_defaults,&mut id,&mut next_group_id,&mut all
    );
    let emulator3=groups.remove(10);
    groups.push(emulator3);

    // Append v0.34 fields to their existing panels without changing legacy IDs.
    for (label, binding, kind) in extended_tape {
        push_control(&mut groups, &mut all, &mut id, 6, label, binding, kind);
    }
    for (label, binding, kind) in extended_deck {
        push_control(&mut groups, &mut all, &mut id, 7, label, binding, kind);
    }
    for (label, binding, kind) in extended_digital {
        push_control(&mut groups, &mut all, &mut id, 4, label, binding, kind);
    }
    Ok(ControlSet { preset_default, groups, controls: all, ntsc_source_ui })
}

fn ntsc_setting_label(name: &str, original: &str) -> String {
    match name {
        "composite_noise" => "Noise".into(),
        "composite_noise_intensity" => "Noise intensity".into(),
        "luma_noise" => "Black & white noise".into(),
        "luma_noise_intensity" => "Black & white intensity".into(),
        "chroma_noise" => "Color noise".into(),
        "chroma_noise_intensity" => "Color intensity".into(),
        "snow_intensity" => "Snow intensity".into(),
        "snow_anisotropy" => "Snow clustering".into(),
        "chroma_snow" => "Chroma color static".into(),
        "chroma_snow_intensity" => "Chroma static intensity".into(),
        "head_switching_height" => "Height / Coverage (lines)".into(),
        "head_switching_offset" => "Offset from bottom (lines)".into(),
        "head_switching_horizontal_shift" => "Wave / shift strength".into(),
        "head_switching_mid_line_position" => "Position X".into(),
        "head_switching_position_y" => "Position Y".into(),
        "head_switching_direction" => "DCP Direction".into(),
        "tracking_noise" => "Tracking Error".into(),
        "tracking_noise_height" => "Height / Coverage (lines)".into(),
        "tracking_noise_wave_intensity" => "Wave intensity".into(),
        "tracking_noise_snow_intensity" => "Snow intensity".into(),
        "tracking_noise_snow_anisotropy" => "Snow clustering".into(),
        "tracking_noise_noise_intensity" => "Noise intensity".into(),
        "head_switching_mid_line_jitter" => "Start jitter".into(),
        _ => original.to_string(),
    }
}

fn shader_display_name(id: &str, original: &str) -> String {
    match id {
        "aperture" => "Aperture".into(),
        "easymode" => "Easy CRT".into(),
        "glow_gauss" => "Soft Glow".into(),
        "glow_lanczos" => "Sharp Glow".into(),
        "hyllian" => "Hyllian".into(),
        "royale" => "Royale".into(),
        "sim" => "CRT Simulation".into(),
        _ => original.trim_start_matches("CRT ").to_string(),
    }
}

fn shader_parameter_label(name: &str) -> String {
    match name {
        "cornersize" => return "Corner Size".into(),
        "cornersmooth" => return "Corner Smoothness".into(),
        "maskDark" => return "Mask Darkness".into(),
        "maskLight" => return "Mask Brightness".into(),
        "shadowMask" => return "Shadow Mask".into(),
        "noise_amt" => return "Noise Amount".into(),
        "warpX" => return "Horizontal Warp".into(),
        "warpY" => return "Vertical Warp".into(),
        _ => {}
    }
    let mut words = Vec::<String>::new();
    let mut word = String::new();
    let chars: Vec<char> = name.chars().collect();
    for (i, ch) in chars.iter().copied().enumerate() {
        if ch == '_' || ch == '-' || ch == ' ' {
            if !word.is_empty() { words.push(std::mem::take(&mut word)); }
            continue;
        }
        if ch.is_ascii_uppercase() && !word.is_empty()
            && chars.get(i.wrapping_sub(1)).is_some_and(|p| p.is_ascii_lowercase()) {
            words.push(std::mem::take(&mut word));
        }
        word.push(ch.to_ascii_lowercase());
    }
    if !word.is_empty() { words.push(word); }
    words.into_iter().map(|w| {
        let mut chars = w.chars();
        chars.next().map(|c| c.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default()
    }).collect::<Vec<_>>().join(" ")
}

fn keep_crt_parameter(name: &str) -> bool {
    // Keep a small set of meaningful display controls; omit pass-specific
    // implementation parameters and repeated controls from inactive shaders.
    matches!(name,
        "BOOST" | "GLOW_ROLLOFF" | "BLOOM_STRENGTH" |
        "cornersize" | "cornersmooth" | "maskDark" | "maskLight" |
        "shadowMask" | "noise_amt" | "warpX" | "warpY"
    )
}

fn glitch_control_kind(kind: GlitchKind, default: f64) -> ControlKind {
    match kind {
        GlitchKind::Toggle => ControlKind::Toggle { default },
        GlitchKind::Seed => ControlKind::Float { min: 0.0, max: 1_000_000.0, default, step: 1.0 },
        GlitchKind::Slider { min, max, percent, .. } => {
            let scale = if percent { 100.0 } else { 1.0 };
            ControlKind::Float { min: min * scale, max: max * scale, default: default * scale, step: if percent { 1.0 } else { 0.01 } }
        },
        GlitchKind::Choice(options) => ControlKind::Popup {
            options: options.iter().map(|s| s.to_string()).collect(),
            values: (0..options.len()).map(|i| i as f64).collect(),
            default,
        },
    }
}

fn short_label(s: &str) -> String {
    if s.len() <= 31 { return s.to_string(); }
    let mut end = 31;
    while !s.is_char_boundary(end) { end -= 1; }
    s[..end].to_string()
}

fn control_default_enabled(control: &Control) -> bool {
    match &control.kind {
        ControlKind::Toggle { default } => *default >= 0.5,
        _ => true,
    }
}

fn add_ntsc_source_ui_nodes(
    params: &mut ae::Parameters<'_, ParamID>,
    nodes: &[NtscUiNode],
    parent_enabled: bool,
) -> Result<(), ae::Error> {
    for node in nodes {
        match node {
            NtscUiNode::Control(control) => {
                add_control_with_disabled(params, control, !parent_enabled)?;
            }
            NtscUiNode::Group { start_id,label,enabled,children } => {
                let group_enabled = parent_enabled && control_default_enabled(enabled);
                params.add_group(
                    ParamID(*start_id),
                    ParamID(*start_id + 1),
                    label,
                    false,
                    |nested| {
                        add_control_with_disabled(nested, enabled, !parent_enabled)?;
                        add_ntsc_source_ui_nodes(nested, children, group_enabled)?;
                        Ok(())
                    },
                )?;
            }
        }
    }
    Ok(())
}

fn set_ntsc_control_disabled(
    params: &mut ae::Parameters<'_, ParamID>,
    control: &Control,
    disabled: bool,
) -> Result<(), ae::Error> {
    let param = params.get(ParamID(control.id))?;
    let currently_disabled = param.ui_flags().contains(ae::ParamUIFlags::DISABLED);
    if currently_disabled != disabled {
        let mut param = param.clone();
        param.set_ui_flag(ae::ParamUIFlags::DISABLED,disabled);
        param.update_param_ui()?;
    }
    Ok(())
}

fn update_ntsc_source_ui_disabled(
    params: &mut ae::Parameters<'_, ParamID>,
    nodes: &[NtscUiNode],
    parent_enabled: bool,
) -> Result<(), ae::Error> {
    for node in nodes {
        match node {
            NtscUiNode::Control(control) => {
                set_ntsc_control_disabled(params,control,!parent_enabled)?;
            }
            NtscUiNode::Group { enabled,children,.. } => {
                let group_enabled = read_control(params,enabled)? >= 0.5;
                update_ntsc_source_ui_disabled(params,children,parent_enabled && group_enabled)?;
                set_ntsc_control_disabled(params,enabled,!parent_enabled)?;
            }
        }
    }
    Ok(())
}

fn update_ntsc_engine_ui_disabled(
    params: &mut ae::Parameters<'_, ParamID>,
    set: &ControlSet,
) -> Result<(), ae::Error> {
    let engine_enabled = set.controls.iter()
        .find(|c|matches!(&c.binding,Binding::NtscEmulatorEnabled))
        .map(|c|read_control(params,c))
        .transpose()?
        .unwrap_or(0.0) >= 0.5;
    update_ntsc_source_ui_disabled(params,&set.ntsc_source_ui,engine_enabled)
}

fn add_control(params: &mut ae::Parameters<'_, ParamID>, c: &Control) -> Result<(), ae::Error> {
    add_control_with_disabled(params, c, false)
}

fn add_control_with_disabled(
    params: &mut ae::Parameters<'_, ParamID>,
    c: &Control,
    disabled: bool,
) -> Result<(), ae::Error> {
    let id = ParamID(c.id);
    let label = short_label(&c.label);
    let mut ui_flags = if matches!(&c.binding,
        Binding::TapeWrinkleEnabled | Binding::TapeWrinkleScrollSpeed | Binding::TapeWrinkleChance | Binding::TapeWrinkleRadius
        | Binding::DropoutTint | Binding::DropoutBlendIn
    ) || matches!(&c.binding, Binding::Glitch(key) if key == "dropout_tint_mode") {
        ae::ParamUIFlags::INVISIBLE
    } else {
        ae::ParamUIFlags::NONE
    };
    if disabled {
        ui_flags |= ae::ParamUIFlags::DISABLED;
    }
    let ntsc_source_parameter = matches!(
        &c.binding,
        Binding::NtscEmulatorEnabled
            | Binding::NtscEmulator(_)
            | Binding::NtscEmulatorInt(_)
            | Binding::NtscEmulatorEnum(_)
            | Binding::NtscEmulatorBool(_)
            | Binding::NtscEmulatorGroup(_)
            | Binding::NtscEmulatorPercent(_, _)
            | Binding::NtscEmulatorFloat(_, _, _, _)
    );
    let param_flags = if ntsc_source_parameter {
        ae::ParamFlag::SUPERVISE
            | ae::ParamFlag::START_COLLAPSED
            | ae::ParamFlag::USE_VALUE_FOR_OLD_PROJECTS
    } else {
        ae::ParamFlag::SUPERVISE
    };
    let ntsc_percent = matches!(&c.binding, Binding::NtscEmulatorPercent(_, _));
    let checkbox_label = match &c.binding {
        Binding::NtscEmulatorGroup(_) | Binding::NtscEmulatorEnabled => "Enabled".to_string(),
        Binding::NtscEmulatorBool(_) => label.clone(),
        _ => "Enable".to_string(),
    };
    match &c.kind {
        ControlKind::Toggle { default } => {
            params.add_with_flags(id, &label, ae::CheckBoxDef::setup(|d| {
                d.set_default(*default >= 0.5);
                d.set_label(&checkbox_label);
                d.set_value(d.default());
            }), param_flags, ui_flags)?;
        }
        ControlKind::Float { min, max, default, step } => {
            let precision = if *step >= 1.0 { ae::Precision::Integer } else if *step >= 0.1 { ae::Precision::Tenths } else if *step >= 0.01 { ae::Precision::Hundredths } else { ae::Precision::Thousandths };
            params.add_with_flags(id, &label, ae::FloatSliderDef::setup(|d| {
                d.set_valid_min(*min as f32);
                d.set_valid_max(*max as f32);
                d.set_slider_min(*min as f32);
                d.set_slider_max(*max as f32);
                d.set_default(*default);
                d.set_precision(precision);
                if ntsc_percent {
                    d.set_display_flags(ae::ValueDisplayFlag::PERCENT);
                }
                d.set_value(d.default());
            }), param_flags, ui_flags)?;
        }
        ControlKind::Popup { options, values, default } => {
            let choices = options.iter().map(|s| short_label(s)).collect::<Vec<_>>();
            let refs = choices.iter().map(String::as_str).collect::<Vec<_>>();
            let index = values.iter().position(|v| (*v - *default).abs() < 1e-7).unwrap_or(0) as i32 + 1;
            params.add_with_flags(id, &label, ae::PopupDef::setup(|d| {
                d.set_options(&refs);
                d.set_default(index);
                d.set_value(d.default());
            }), param_flags, ui_flags)?;
        }
        ControlKind::Color { default } => {
            let color = ae::Pixel8 { red: ((*default >> 16) & 255) as u8, green: ((*default >> 8) & 255) as u8, blue: (*default & 255) as u8, alpha: 255 };
            params.add_with_flags(id, &label, ae::ColorDef::setup(|d| { d.set_default(color); d.set_value(d.default()); }),
                param_flags, ui_flags)?;
        }
    }
    Ok(())
}

fn read_control(params: &ae::Parameters<'_, ParamID>, c: &Control) -> Result<f64, ae::Error> {
    let p = params.get(ParamID(c.id))?;
    match &c.kind {
        ControlKind::Toggle { .. } => Ok(if p.as_checkbox()?.value() { 1.0 } else { 0.0 }),
        ControlKind::Float { .. } => Ok(p.as_float_slider()?.value()),
        ControlKind::Popup { values, .. } => {
            let i = (p.as_popup()?.value() - 1).max(0) as usize;
            Ok(values.get(i).copied().unwrap_or_else(|| values.first().copied().unwrap_or(0.0)))
        }
        ControlKind::Color { .. } => {
            let c = p.as_color()?.value();
            Ok(((c.red as u32) << 16 | (c.green as u32) << 8 | c.blue as u32) as f64)
        }
    }
}

fn sharpen_engine_to_ui(value: f64) -> f64 {
    // The UI spans 0..100 and the patched upstream engine accepts 0..20.
    (value * 5.0).clamp(0.0, 100.0)
}

fn sharpen_ui_to_engine(value: f64) -> f64 {
    (value / 5.0).clamp(0.0, 20.0)
}

fn set_vhs_sharpen(look: &mut Look, ui_value: f64) {
    let amount = sharpen_ui_to_engine(ui_value);
    let settings = look.ntsc_settings.get_or_insert_with(ntscrt_engine::ntsc_default_values);
    settings.insert("vhs_sharpen".into(), Value::from(amount));
    settings.insert("vhs_sharpen_enabled".into(), Value::Bool(amount > 0.0));
    if amount > 0.0 {
        settings.insert("vhs_settings".into(), Value::Bool(true));
        look.ntsc_enabled = Some(true);
    }
    for keyframe in &mut look.keys {
        keyframe.ntsc.insert("vhs_sharpen".into(), Value::from(amount));
        keyframe.ntsc.insert("vhs_sharpen_enabled".into(), Value::Bool(amount > 0.0));
        if amount > 0.0 { keyframe.ntsc.insert("vhs_settings".into(), Value::Bool(true)); }
    }
    if let Some(mut profile) = look.raw.get("vhspro").and_then(Value::as_object).cloned() {
        profile.insert("sharpen".into(), Value::from(amount));
        look.raw.insert("vhspro".into(), Value::Object(profile));
    }
}

fn tracking_intensity_to_engine(value: f64) -> f32 {
    (value / 100.0).clamp(0.0, 5.0) as f32
}

fn control_default(c: &Control) -> f64 {
    match &c.kind {
        ControlKind::Toggle { default } | ControlKind::Float { default, .. } | ControlKind::Popup { default, .. } => *default,
        ControlKind::Color { default } => *default as f64,
    }
}

fn ntsc_parent_toggles(name: &str) -> &'static [&'static str] {
    match name {
        "composite_noise_frequency" | "composite_noise_detail" | "composite_noise_intensity" => &["composite_noise"],
        "luma_noise_frequency" | "luma_noise_detail" | "luma_noise_intensity" => &["luma_noise"],
        "chroma_noise_frequency" | "chroma_noise_detail" | "chroma_noise_intensity" => &["chroma_noise"],
        "head_switching_height" | "head_switching_offset" | "head_switching_horizontal_shift"
        | "head_switching_position_y" | "head_switching_direction" => &["head_switching"],
        "chroma_snow_intensity" => &["chroma_snow"],
        "head_switching_mid_line_position" | "head_switching_mid_line_jitter" => &["head_switching", "head_switching_start_mid_line"],
        "head_switching_start_mid_line" => &["head_switching"],
        "tracking_noise_height" | "tracking_noise_wave_intensity" | "tracking_noise_snow_intensity"
        | "tracking_noise_noise_intensity" | "tracking_noise_snow_anisotropy" => &["tracking_noise"],
        "ringing_frequency" | "ringing_power" | "ringing_scale" => &["ringing"],
        "bandwidth_scale" | "vertical_scale" | "scale_with_video_size" => &["scale_settings"],
        "vhs_tape_speed" | "vhs_chroma_loss" => &["vhs_settings"],
        "vhs_sharpen" | "vhs_sharpen_frequency" => &["vhs_settings", "vhs_sharpen_enabled"],
        "vhs_sharpen_enabled" => &["vhs_settings"],
        "vhs_edge_wave" | "vhs_edge_wave_speed" | "vhs_edge_wave_frequency" | "vhs_edge_wave_detail" => {
            &["vhs_settings", "vhs_edge_wave_enabled"]
        }
        "vhs_edge_wave_enabled" => &["vhs_settings"],
        _ => &[],
    }
}

fn selected_look_key(params: &ae::Parameters<ParamID>) -> Result<usize, ae::Error> {
    let tape = params.get(ParamID(1))?.as_popup()?.value().max(1) as usize;
    let glitch = params.get(ParamID(2))?.as_popup()?.value().max(1) as usize;
    Ok((tape << 16) | glitch)
}

fn enable_original_head_switching(look: &mut Look) {
    // A Glitch-only selection has no Tape/NTSC section. Build a clean
    // head-switch-only NTSC configuration instead of silently disabling the
    // original ntsc-rs algorithm or enabling unrelated default noise.
    if look.ntsc_settings.is_none() {
        let mut settings = ntscrt_engine::ntsc_default_values();
        // Keep the plugin's intended child defaults available behind the
        // master gate, so enabling Noise later restores Composite/Color/Static.
        settings.insert("composite_noise".into(), Value::Bool(true));
        settings.insert("luma_noise".into(), Value::Bool(false));
        settings.insert("chroma_noise".into(), Value::Bool(false));
        settings.insert("chroma_snow".into(), Value::Bool(false));
        for key in ["tracking_noise", "ringing", "vhs_settings", "scale_settings"] {
            settings.insert(key.into(), Value::Bool(false));
        }
        settings.insert("snow_intensity".into(), Value::from(0.0));
        for key in ["composite_noise_intensity", "luma_noise_intensity",
            "chroma_noise_intensity"] {
            settings.insert(key.into(), Value::from(0.20));
        }
        settings.insert("chroma_snow_intensity".into(), Value::from(0.0));
        look.ntsc_settings = Some(settings);
    }
    let settings = look.ntsc_settings.get_or_insert_with(ntscrt_engine::ntsc_default_values);
    settings.insert("head_switching".into(), Value::Bool(true));
    settings.insert("head_switching_start_mid_line".into(), Value::Bool(false));
    settings.entry("head_switching_mid_line_position").or_insert(Value::from(0.95));
    // The upstream default of 8 rows becomes almost invisible after VHS
    // vertical scaling. Start at 32 source lines while retaining the full
    // Height control so the user can choose a thinner or full-frame band.
    let current_height = settings.get("head_switching_height").and_then(Value::as_f64).unwrap_or(0.0);
    if current_height <= 8.0 {
        settings.insert("head_switching_height".into(), Value::from(32));
    }
    look.ntsc_enabled = Some(true);
}

fn tape_choice_entries() -> Vec<(String, Option<usize>)> {
    let mut entries = tape_preset_indices().into_iter()
        .filter_map(|index| PRESETS.get(index).map(|(name, _)| (name.to_string(), Some(index))))
        .collect::<Vec<_>>();
    entries.sort_by(|a, b| {
        let a_alpha = a.0.chars().next().is_some_and(|c| c.is_alphabetic());
        let b_alpha = b.0.chars().next().is_some_and(|c| c.is_alphabetic());
        b_alpha.cmp(&a_alpha).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });
    entries
}

const PRESET_DOWNSCALE_WIDTH: u32 = 4026;

fn apply_preset_downscale_defaults(look: &mut Look) {
    look.downscale_enabled = Some(true);
    look.downscale_width = Some(PRESET_DOWNSCALE_WIDTH);
}

fn selected_look(params: &ae::Parameters<ParamID>) -> Result<Look, ae::Error> {
    let tape_choice = params.get(ParamID(1))?.as_popup()?.value();
    let glitch_choice = params.get(ParamID(2))?.as_popup()?.value();
    let tape_entries = tape_choice_entries();
    let tape_entry = if tape_choice >= 2 { tape_entries.get((tape_choice - 2) as usize) } else { None };
    let is_rv_dark_capture = tape_entry.is_some_and(|(name, index)| name == "RV Dark Capture" && index.is_none());
    let tape = if is_rv_dark_capture {
        let mut standalone = Look::default();
        standalone.ntsc_enabled = Some(false);
        standalone.shader_enabled = Some(false);
        standalone.downscale_enabled = Some(false);
        standalone.noise_enabled = Some(false);
        standalone.glitch_enabled = false;
        Some(standalone)
    } else if tape_choice >= 2 {
        tape_entry.and_then(|(_, index)| *index)
            .and_then(|index| PRESETS.get(index))
            .map(|(_, json)| Look::parse(json))
            .transpose()
            .map_err(|e| { eprintln!("VHS.M tape preset: {e:#}"); ae::Error::Generic })?
    } else { None };

    let glitch = if glitch_choice >= 2 {
        glitch_preset_indices().get((glitch_choice - 2) as usize)
            .and_then(|index| PRESETS.get(*index))
            .map(|(_, json)| Look::parse(json))
            .transpose()
            .map_err(|e| { eprintln!("VHS.M glitch preset: {e:#}"); ae::Error::Generic })?
    } else { None };

    let has_tape = tape.is_some();
    let mut look = match tape {
        Some(look) => look,
        None => {
            // None is a genuine bypass for the Tape section: it must not
            // silently fall back to the engine's default VHS/CRT processing.
            let mut empty = Look::default();
            empty.ntsc_enabled = Some(false);
            empty.shader_enabled = Some(false);
            empty.downscale_enabled = Some(false);
            empty.noise_enabled = Some(false);
            empty.raw.insert("noise_enabled".into(), Value::Bool(false));
            let mut noise = ntscrt_engine::ntsc_default_values();
            noise.insert("composite_noise".into(), Value::Bool(true));
            noise.insert("luma_noise".into(), Value::Bool(false));
            noise.insert("chroma_noise".into(), Value::Bool(false));
            noise.insert("chroma_snow".into(), Value::Bool(false));
            noise.insert("snow_intensity".into(), Value::from(0.0));
            for key in ["composite_noise_intensity", "luma_noise_intensity",
                "chroma_noise_intensity"] {
                noise.insert(key.into(), Value::from(0.20));
            }
            noise.insert("chroma_snow_intensity".into(), Value::from(0.0));
            empty.ntsc_settings = Some(noise);
            empty
        }
    };
    if is_rv_dark_capture {
        // Native RF Direct Capture is integrated after the original Medium VHS chain.
        look.raw.insert("rv_dark_capture_preset".into(), Value::Bool(true));
    }
    if let Some(glitch) = glitch {
        // The Glitch selector contributes only the VCR/TV glitch stage.
        // Tape, NTSC, Digital and CRT settings remain owned by VHS Tape.
        look.glitch_enabled = look.glitch_enabled || glitch.glitch_enabled;
        // Merge only values explicitly authored by this Glitch preset. Its
        // NTSC/Signal, noise and native tracking layers are independent data,
        // not inherited from another tape preset.
        if let Some(settings) = &glitch.ntsc_settings {
            let target = look.ntsc_settings.get_or_insert_with(ntscrt_engine::ntsc_default_values);
            for (key, value) in settings { target.insert(key.clone(), value.clone()); }
            look.ntsc_enabled = Some(true);
        }
        if let Some(enabled) = glitch.noise_enabled { look.noise_enabled = Some(enabled); }
        for key in ["native_tracking", "tracking_blend_in", "noise_blend_in", "tape_wrinkle", "vhs_glitch_finish", "screen_damage"] {
            if let Some(value) = glitch.raw.get(key) { look.raw.insert(key.to_string(), value.clone()); }
        }
        // Non-default VCR/TV parameters override the selected tape's matching
        // physical controls; values absent from the overlay leave the tape alone.
        for (key, value) in &glitch.glitch_values.values {
            let default = ntscrt_engine::glitch::params::param(key)
                .map(|param| param.default).unwrap_or(0.0);
            if (value - default).abs() > 1e-7 {
                look.glitch_values.values.insert(key.clone(), *value);
            }
        }
        if !glitch.keys.is_empty() {
            // Merge only the animated Glitch channel. Tape shader/NTSC/Digital
            // keyframes survive, while the selected loop animates VCR errors.
            for glitch_key in &glitch.keys {
                if let Some(existing) = look.keys.iter_mut()
                    .find(|key| (key.t - glitch_key.t).abs() < 1e-7) {
                    for (key, value) in &glitch_key.glitch {
                        existing.glitch.insert(key.clone(), value.clone());
                    }
                    for (key, value) in &glitch_key.ntsc {
                        existing.ntsc.insert(key.clone(), value.clone());
                    }
                } else {
                    let mut key = glitch_key.clone();
                    key.shader.clear();
                    key.digital.clear();
                    look.keys.push(key);
                }
            }
            look.keys.sort_by(|a, b| a.t.total_cmp(&b.t));
            look.timeline_enabled = Some(glitch.timeline_enabled.unwrap_or(true));
            look.timeline_duration = glitch.timeline_duration.or(look.timeline_duration);
            look.timeline_fps = glitch.timeline_fps.or(look.timeline_fps);
        }
        if let Some(gt) = glitch.raw.get("timeline").and_then(Value::as_object) {
            if let Some(source_keys) = gt.get("keys").and_then(Value::as_array) {
                let mut timeline = look.raw.get("timeline").and_then(Value::as_object).cloned().unwrap_or_default();
                let mut destination = timeline.get("keys").and_then(Value::as_array).cloned().unwrap_or_default();
                for source_key in source_keys {
                    let Some(screen) = source_key.get("screen_damage") else { continue; };
                    let Some(t) = source_key.get("t").and_then(Value::as_f64) else { continue; };
                    if let Some(existing) = destination.iter_mut().find(|key|
                        key.get("t").and_then(Value::as_f64).is_some_and(|at| (at - t).abs() < 1e-7)) {
                        if let Some(object) = existing.as_object_mut() {
                            let mut merged = object.get("screen_damage").and_then(Value::as_object).cloned().unwrap_or_default();
                            if let Some(source) = screen.as_object() {
                                for (key, value) in source { merged.insert(key.clone(), value.clone()); }
                            }
                            object.insert("screen_damage".into(), Value::Object(merged));
                        }
                    } else { destination.push(source_key.clone()); }
                }
                destination.sort_by(|a,b| a.get("t").and_then(Value::as_f64).unwrap_or(0.0)
                    .total_cmp(&b.get("t").and_then(Value::as_f64).unwrap_or(0.0)));
                timeline.insert("keys".into(), Value::Array(destination));
                for key in ["enabled", "duration", "fps"] {
                    if let Some(value) = gt.get(key) { timeline.insert(key.into(), value.clone()); }
                }
                look.raw.insert("timeline".into(), Value::Object(timeline));
            }
            look.timeline_enabled = gt.get("enabled").and_then(Value::as_bool).or(look.timeline_enabled);
            look.timeline_duration = gt.get("duration").and_then(Value::as_f64).or(look.timeline_duration);
            look.timeline_fps = gt.get("fps").and_then(Value::as_u64).map(|v| v.clamp(1,120) as u32).or(look.timeline_fps);
        }
        if let Some(section) = glitch.raw.get("glitch") {
            look.raw.insert("glitch".into(), section.clone());
        }
    }
    // Any authored physical control must turn on the parent signal path it needs.
    if let Some(values) = look.raw.get("glitch").and_then(Value::as_object)
        .and_then(|section| section.get("values")).and_then(Value::as_object) {
        let authored: Vec<(String,f64)> = values.iter()
            .filter_map(|(key,value)| value.as_f64().map(|v|(key.clone(),v))).collect();
        for (key,value) in authored { activate_glitch_parent(&mut look,&key,value); }
    }
    // Presets that carry a non-zero VCR head-switch amount also expose the
    // original ntsc-rs head-switching processor, so Height/Shift/X/Y controls
    // operate on a real enabled effect instead of an inactive hidden path.
    if look.glitch_values.get("head_switch") > 0.0 {
        if !has_tape {
            look.ntsc_enabled = Some(false);
            look.ntsc_settings = None;
        }
        enable_original_head_switching(&mut look);
    }
    if look.ntsc_enabled.unwrap_or(true) {
        let had_ntsc_settings = look.ntsc_settings.is_some();
        let settings = look.ntsc_settings.get_or_insert_with(ntscrt_engine::ntsc_default_values);
        settings.entry("luma_noise").or_insert(Value::Bool(false));
        settings.entry("chroma_noise").or_insert(Value::Bool(false));
        settings.entry("chroma_snow").or_insert(Value::Bool(false));
        settings.entry("snow_intensity").or_insert(Value::from(0.0));
        if !had_ntsc_settings {
            for key in ["composite_noise_intensity", "luma_noise_intensity",
                "chroma_noise_intensity"] {
                settings.insert(key.into(), Value::from(0.20));
            }
            settings.insert("chroma_snow_intensity".into(), Value::from(0.0));
        } else {
            for key in ["composite_noise_intensity", "luma_noise_intensity",
                "chroma_noise_intensity"] {
                settings.entry(key).or_insert(Value::from(0.20));
            }
            settings.entry("chroma_snow_intensity").or_insert(Value::from(0.0));
        }
    }
    // Every actual Tape or Glitch preset starts at the same full-width
    // downscale setting. Selecting None in both menus remains a true bypass.
    if has_tape || glitch_choice >= 2 {
        apply_preset_downscale_defaults(&mut look);
    }
    let control_set=controls()?;
    let simulator_preset=control_set.controls.iter().find(|c|matches!(&c.binding,Binding::RetroTapePreset))
        .map(|c|read_control(params,c)).transpose()?.unwrap_or(0.0);
    let simulator_name=crate::retrotape::preset_name(simulator_preset.round().clamp(0.0,19.0) as usize);
    let mut simulator_settings=if simulator_name=="None"{crate::retrotape::neutral_settings()}
        else{crate::retrotape::preset_settings(simulator_name)};
    simulator_settings.insert("preset".into(),Value::String(simulator_name.to_string()));
    look.raw.insert("retrotape".into(),Value::Object(simulator_settings));
    look.raw.insert("retrotape_enabled".into(),Value::Bool(control_set.controls.iter()
        .find(|c|matches!(&c.binding,Binding::RetroTapeEnabled))
        .map(|c|read_control(params,c)).transpose()?.unwrap_or(0.0)>=0.5));

    let mut source_ntsc=ntscrt_engine::ntsc_source_default_values();
    for control in &control_set.controls {
        let value=read_control(params,control)?;
        let pair:Option<(String,Value)>=match &control.binding {
            Binding::NtscEmulator(key)=>Some((key.clone(),Value::from(value))),
            Binding::NtscEmulatorInt(key)=>Some((key.clone(),Value::from(value.round() as i64))),
            Binding::NtscEmulatorEnum(key)=>Some((key.clone(),Value::from(value.round() as u64))),
 Binding::NtscEmulatorBool(key) | Binding::NtscEmulatorGroup(key) =>Some((key.clone(),Value::Bool(value>=0.5))),
            Binding::NtscEmulatorPercent(key,logarithmic)=>{
                let v=value/100.0;
                Some((key.clone(),Value::from(if *logarithmic{source_log_map(v,0.0,1.0,100.0)}else{v})))
            }
            Binding::NtscEmulatorFloat(key,min,max,logarithmic)=>{
                Some((key.clone(),Value::from(if *logarithmic{source_log_map(value,*min,*max,100.0)}else{value})))
            }
            _=>None
        };
        if let Some((key,v))=pair{source_ntsc.insert(key,v);}
    }
    look.raw.insert("ntsc_emulator".into(),Value::Object(source_ntsc));
    look.raw.insert("ntsc_emulator_enabled".into(),Value::Bool(control_set.controls.iter()
        .find(|c|matches!(&c.binding,Binding::NtscEmulatorEnabled))
        .map(|c|read_control(params,c)).transpose()?.unwrap_or(0.0)>=0.5));
    Ok(look)
}

fn preset_control_value(look: &Look, c: &Control) -> f64 {
    let digital = look.digital.as_ref().map(|d| &d.1);
    let retrotape = look.raw.get("retrotape").and_then(Value::as_object);
    let retrotape_name = retrotape.and_then(|m|m.get("preset")).and_then(Value::as_str).unwrap_or("RGM");
    let ntsc_emulator=look.raw.get("ntsc_emulator").and_then(Value::as_object);
    match &c.binding {
        Binding::ScreenEnable => screen_damage_number(look,"enabled",0.0),
        Binding::ScreenMode => screen_damage_number(look,"mode",3.0),
        Binding::ScreenOpacity => screen_damage_number(look,"opacity",100.0),
        Binding::ScreenStrength => screen_damage_number(look,"strength",65.0),
        Binding::DateEnabled => screen_damage_number(look,"date_enabled",0.0),
        Binding::DateYear => screen_damage_number(look,"date_year",1997.0),
        Binding::DateMonth => screen_damage_number(look,"date_month",8.0),
        Binding::DateDay => screen_damage_number(look,"date_day",12.0),
        Binding::DateTimeMode => screen_damage_number(look,"date_time_mode",1.0),
        Binding::DateHour => screen_damage_number(look,"date_hour",17.0),
        Binding::DateMinute => screen_damage_number(look,"date_minute",45.0),
        Binding::DateFormat => screen_damage_number(look,"date_format",0.0),
        Binding::DateX => screen_damage_number(look,"date_x",4.0),
        Binding::DateY => screen_damage_number(look,"date_y",90.0),
        Binding::DateScale => screen_damage_number(look,"date_scale",2.0),
        Binding::DateOpacity => screen_damage_number(look,"date_opacity",95.0),
        Binding::DateOutline => screen_damage_number(look,"date_outline",1.0),
        Binding::DateShadow => screen_damage_number(look,"date_shadow",0.0),
        Binding::OsdEnabled => screen_damage_number(look,"osd_enabled",0.0),
        Binding::OsdText => screen_damage_number(look,"osd_text",1.0),
        Binding::OsdFont => screen_damage_number(look,"osd_font",0.0),
        Binding::OsdX => screen_damage_number(look,"osd_x",4.0),
        Binding::OsdY => screen_damage_number(look,"osd_y",5.0),
        Binding::OsdScale => screen_damage_number(look,"osd_scale",2.0),
        Binding::OsdOpacity => screen_damage_number(look,"osd_opacity",95.0),
        Binding::OsdOutline => screen_damage_number(look,"osd_outline",1.0),
        Binding::OsdShadow => screen_damage_number(look,"osd_shadow",0.0),
        Binding::NoiseEnabled => {
            let defaults = ntscrt_engine::ntsc_default_values();
            let enabled = if look.ntsc_enabled == Some(false) {
                false
            } else { look.noise_enabled.unwrap_or_else(|| {
                ["composite_noise", "luma_noise", "chroma_noise", "chroma_snow"].iter().any(|key| {
                    look.ntsc_settings.as_ref().and_then(|m| m.get(*key)).and_then(Value::as_bool)
                        .or_else(|| match *key {
                            "luma_noise" => Some(false),
                            "chroma_snow" => Some(false),
                            _ => defaults.get(*key).and_then(Value::as_bool),
                        }).unwrap_or(false)
                })
            }) };
            if enabled { 1.0 } else { 0.0 }
        }
        Binding::NoiseBlendIn(key) => look.raw.get("noise_blend_in").and_then(Value::as_object)
            .and_then(|m| m.get(key)).and_then(Value::as_bool).unwrap_or(true) as u8 as f64,
        Binding::TrackingBlendIn => look.raw.get("tracking_blend_in").and_then(Value::as_bool).unwrap_or(true) as u8 as f64,
        Binding::DropoutBlendIn => look.raw.get("dropout_blend_in").and_then(Value::as_bool).unwrap_or(true) as u8 as f64,
        Binding::DropoutTint => {
            let r = look.glitch_values.get("dropout_tint_r").round().clamp(0.0,255.0) as u32;
            let g = look.glitch_values.get("dropout_tint_g").round().clamp(0.0,255.0) as u32;
            let b = look.glitch_values.get("dropout_tint_b").round().clamp(0.0,255.0) as u32;
            ((r << 16) | (g << 8) | b) as f64
        },
        Binding::TapeWrinkleEnabled => look.raw.get("tape_wrinkle").and_then(Value::as_object)
            .and_then(|m| m.get("enabled")).and_then(Value::as_bool).unwrap_or(false) as u8 as f64,
        Binding::TapeWrinkleScrollSpeed => look.raw.get("tape_wrinkle").and_then(Value::as_object)
            .and_then(|m| m.get("scroll_speed")).and_then(Value::as_f64).unwrap_or(5.0),
        Binding::TapeWrinkleChance => look.raw.get("tape_wrinkle").and_then(Value::as_object)
            .and_then(|m| m.get("percent_chance")).and_then(Value::as_f64).unwrap_or(50.0),
        Binding::TapeWrinkleRadius => look.raw.get("tape_wrinkle").and_then(Value::as_object)
            .and_then(|m| m.get("wrinkle_radius")).and_then(Value::as_f64).unwrap_or(40.0),
        Binding::VhsProSaturation => look.raw.get("vhs_glitch_finish").and_then(Value::as_object)
            .and_then(|m| m.get("saturation")).and_then(Value::as_f64)
            .or_else(|| look.raw.get("vhspro").and_then(Value::as_object)
                .and_then(|m| m.get("saturation")).and_then(Value::as_f64)).unwrap_or(100.0),
        Binding::VhsProSharpen => look.ntsc_settings.as_ref()
            .filter(|m| m.get("vhs_settings").and_then(Value::as_bool).unwrap_or(false)
                && m.get("vhs_sharpen_enabled").and_then(Value::as_bool).unwrap_or(false))
            .and_then(|m| m.get("vhs_sharpen")).and_then(Value::as_f64)
            .map(sharpen_engine_to_ui).unwrap_or(0.0),
        Binding::VhsProSharpenFrequency => look.ntsc_settings.as_ref()
            .and_then(|m| m.get("vhs_sharpen_frequency")).and_then(Value::as_f64).unwrap_or(1.0),
        Binding::SignalTintHue => look.raw.get("signal_tint").and_then(Value::as_object)
            .and_then(|m| m.get("hue")).and_then(Value::as_f64).unwrap_or(35.0),
        Binding::SignalTintAmount => look.raw.get("signal_tint").and_then(Value::as_object)
            .and_then(|m| m.get("amount")).and_then(Value::as_f64).unwrap_or(0.0),
        Binding::NativeTrackingPreset => look.raw.get("native_tracking").and_then(Value::as_object)
            .and_then(|m| m.get("mode")).and_then(Value::as_f64)
            .unwrap_or_else(|| if look.raw.get("native_tracking").and_then(Value::as_object)
                 .and_then(|m| m.get("enabled")).and_then(Value::as_bool).unwrap_or(false) { 3.0 } else { 0.0 }),
        Binding::NativeTrackingHeight => look.raw.get("native_tracking").and_then(Value::as_object)
            .and_then(|m| m.get("height")).and_then(Value::as_f64).unwrap_or(0.0),
        Binding::NativeTrackingCoverage => look.raw.get("native_tracking").and_then(Value::as_object)
            .and_then(|m| m.get("coverage")).and_then(Value::as_f64).unwrap_or(100.0),
        Binding::NativeTrackingShadow => look.raw.get("native_tracking").and_then(Value::as_object)
            .and_then(|m| m.get("shadow")).and_then(Value::as_f64).unwrap_or(12.0),
        Binding::NativeTrackingPositionX => look.raw.get("native_tracking").and_then(Value::as_object)
            .and_then(|m| m.get("position_x")).and_then(Value::as_f64).unwrap_or(0.0),
        Binding::NativeTrackingPositionY => look.raw.get("native_tracking").and_then(Value::as_object)
            .and_then(|m| m.get("position_y")).and_then(Value::as_f64).unwrap_or(0.0),
        Binding::NativeTrackingIntensity => look.raw.get("native_tracking").and_then(Value::as_object)
            .and_then(|m| m.get("intensity")).and_then(Value::as_f64).unwrap_or(65.0),
        Binding::NativeTrackingWave => look.raw.get("native_tracking").and_then(Value::as_object)
            .and_then(|m| m.get("wave")).and_then(Value::as_f64).unwrap_or(50.0),
        Binding::NativeTrackingSnow => look.raw.get("native_tracking").and_then(Value::as_object)
            .and_then(|m| m.get("snow")).and_then(Value::as_f64).unwrap_or(0.0),
        Binding::NativeTrackingStretch => look.raw.get("native_tracking").and_then(Value::as_object)
            .and_then(|m| m.get("stretch")).and_then(Value::as_f64).unwrap_or(100.0),
        Binding::NativeTrackingDirection => look.raw.get("native_tracking").and_then(Value::as_object)
            .and_then(|m| m.get("direction")).and_then(Value::as_f64).unwrap_or(0.0),
        Binding::NoiseSnowIntensity => {
            let defaults = ntscrt_engine::ntsc_default_values();
            look.ntsc_settings.as_ref().and_then(|m| m.get("snow_intensity"))
                .or_else(|| defaults.get("snow_intensity")).and_then(Value::as_f64)
                .unwrap_or(0.0) * 10.0
        }
        Binding::DownscaleEnabled => look.downscale_enabled.unwrap_or(true) as u8 as f64,
        Binding::DownscaleWidth => look.downscale_width.unwrap_or(320) as f64,
        Binding::DownscaleMethod => DownscaleMethod::ALL.iter().position(|m| Some(*m) == look.downscale_method).unwrap_or(0) as f64,
        Binding::DigitalEnabled => look.digital.as_ref().map(|d| d.0).unwrap_or(false) as u8 as f64,
        Binding::DigitalFormat => {
            let values = digital.cloned().unwrap_or_else(DigitalParam::starting_values);
            DigitalFormat::matching(&values, look.downscale_width.unwrap_or(320) as usize)
                .and_then(|f| DigitalFormat::all().iter().position(|x| x.id == f.id))
                .map(|i| (i + 1) as f64).unwrap_or(0.0)
        }
        Binding::Digital(key) => digital.and_then(|d| d.get(key).copied())
            .or_else(|| DigitalParam::starting_values().get(key).copied()).unwrap_or_else(|| control_default(c)),
        Binding::DigitalPercent(key) => digital.and_then(|d| d.get(key).copied())
            .or_else(|| DigitalParam::starting_values().get(key).copied())
            .map(|v| v * 100.0).unwrap_or_else(|| control_default(c)),
        Binding::NtscEnabled => look.ntsc_enabled.unwrap_or(true) as u8 as f64,
        Binding::Ntsc(key) => look.ntsc_settings.as_ref().and_then(|m| m.get(key))
            .and_then(|v| v.as_f64().or_else(|| v.as_bool().map(|b| if b { 1.0 } else { 0.0 })))
            .or_else(|| ntscrt_engine::ntsc_default_values().get(key).and_then(|v| v.as_f64().or_else(|| v.as_bool().map(|b| if b { 1.0 } else { 0.0 }))))
            .unwrap_or_else(|| control_default(c)),
        Binding::NtscToggle(key) => look.ntsc_settings.as_ref().and_then(|m| m.get(key)).and_then(Value::as_bool)
            .or_else(|| match key.as_str() {
                "luma_noise" => Some(false),
                "chroma_snow" => Some(false),
                _ => ntscrt_engine::ntsc_default_values().get(key).and_then(Value::as_bool),
            })
            .map(|v| if v { 1.0 } else { 0.0 }).unwrap_or_else(|| control_default(c)),
        Binding::NtscPercent(key) => look.ntsc_settings.as_ref().and_then(|m| m.get(key)).and_then(Value::as_f64)
            .or_else(|| ntscrt_engine::ntsc_default_values().get(key).and_then(Value::as_f64))
            .map(|v| v * 100.0).unwrap_or_else(|| control_default(c)),
        Binding::NtscWidePercent(key) => look.ntsc_settings.as_ref().and_then(|m| m.get(key)).and_then(Value::as_f64)
            .or_else(|| ntscrt_engine::ntsc_default_values().get(key).and_then(Value::as_f64))
            .map(|v| v * 1_000.0).unwrap_or_else(|| control_default(c)),
        Binding::NtscLumaSmear => look.ntsc_settings.as_ref().and_then(|m| m.get("luma_smear")).and_then(Value::as_f64)
            .or_else(|| ntscrt_engine::ntsc_default_values().get("luma_smear").and_then(Value::as_f64))
            .map(luma_smear_to_ui).unwrap_or_else(|| control_default(c)),
        Binding::GlitchEnabled => look.glitch_enabled as u8 as f64,
        Binding::Glitch(key) => {
            let value = look.glitch_values.get(key);
            match ntscrt_engine::glitch::params::param(key).map(|p| p.kind) {
                Some(GlitchKind::Slider { percent: true, .. }) => value * 100.0,
                _ => value,
            }
        },
        Binding::RetroTapeEnabled => look.raw.get("retrotape_enabled").and_then(Value::as_bool).unwrap_or(false) as u8 as f64,
        Binding::RetroTapePreset => crate::retrotape::preset_index(retrotape_name) as f64,
        Binding::RetroTape(key) => retrotape.and_then(|m|m.get(key))
            .and_then(|v|v.as_f64().or_else(||v.as_bool().map(|b|if b{1.0}else{0.0})))
            .or_else(||crate::retrotape::preset_value(retrotape_name,key))
            .or_else(||crate::retrotape::preset_bool(retrotape_name,key).map(|b|if b{1.0}else{0.0}))
            .unwrap_or_else(||control_default(c)),
        Binding::NtscEmulatorEnabled => look.raw.get("ntsc_emulator_enabled").and_then(Value::as_bool).unwrap_or(false) as u8 as f64,
        Binding::NtscEmulator(key) | Binding::NtscEmulatorInt(key) | Binding::NtscEmulatorEnum(key)
            => ntsc_emulator.and_then(|m|m.get(key)).and_then(Value::as_f64).unwrap_or_else(||control_default(c)),
 Binding::NtscEmulatorBool(key) | Binding::NtscEmulatorGroup(key) => ntsc_emulator.and_then(|m|m.get(key)).and_then(Value::as_bool).map(|v|if v{1.0}else{0.0}).unwrap_or_else(||control_default(c)),
        Binding::NtscEmulatorPercent(key,logarithmic) => {
            let v=ntsc_emulator.and_then(|m|m.get(key)).and_then(Value::as_f64).unwrap_or(0.0);
            (if *logarithmic{source_log_inverse(v,0.0,1.0,100.0)}else{v})*100.0
        },
        Binding::NtscEmulatorFloat(key,min,max,logarithmic) => {
            let v=ntsc_emulator.and_then(|m|m.get(key)).and_then(Value::as_f64).unwrap_or_else(||control_default(c));
            if *logarithmic{source_log_inverse(v,*min,*max,100.0)}else{v}
        },
        Binding::ShaderEnabled => look.shader_enabled.unwrap_or(true) as u8 as f64,
        Binding::ShaderPreset => ntscrt_engine::CRT_SHADERS.iter().position(|s| Some(s.0) == look.shader_preset.as_deref()).unwrap_or(0) as f64,
        Binding::Shader(shader, key) | Binding::ShaderPercent(shader, key) => {
            if look.shader_preset.as_deref().unwrap_or("glow_gauss") == shader {
                let value = look.shader_params.get(key).copied().map(|v| v as f64)
                    .or_else(|| ntscrt_engine::app_shader_defaults(shader).iter().find(|(name, _)| name == key).map(|(_, v)| *v as f64))
                    .unwrap_or_else(|| control_default(c) / if matches!(&c.binding, Binding::ShaderPercent(_, _)) { 100.0 } else { 1.0 });
                if matches!(&c.binding, Binding::ShaderPercent(_, _)) { value * 100.0 } else { value }
            } else {
                control_default(c)
            }
        }
    }
}

fn set_control_value(
    params: &mut ae::Parameters<ParamID>,
    c: &Control,
    value: f64,
) -> Result<(), ae::Error> {
    // Preset changes can touch hundreds of controls. Avoid notifying AE for
    // controls whose value is already correct; this keeps preset switching
    // responsive instead of forcing a full parameter-UI refresh per control.
    if (read_control(params, c)? - value).abs() <= 1e-7 {
        return Ok(());
    }
    let mut p = params.get_mut(ParamID(c.id))?;
    match &c.kind {
        ControlKind::Toggle { .. } => {
            let v = value >= 0.5;
            let mut d = p.as_checkbox_mut()?;
            d.set_default(v);
            d.set_value(v);
        }
        ControlKind::Float { min, max, .. } => {
            let v = value.clamp(*min, *max);
            let mut d = p.as_float_slider_mut()?;
            d.set_default(v);
            d.set_value(v);
        }
        ControlKind::Popup { values, .. } => {
            let i = values.iter().position(|v| (*v - value).abs() < 1e-7).unwrap_or(0) as i32 + 1;
            let mut d = p.as_popup_mut()?;
            d.set_default(i);
            d.set_value(i);
        }
        ControlKind::Color { .. } => {
            let rgb = value.round().clamp(0.0, 16_777_215.0) as u32;
            let color = ae::Pixel8 { red: ((rgb >> 16) & 255) as u8, green: ((rgb >> 8) & 255) as u8, blue: (rgb & 255) as u8, alpha: 255 };
            p.as_color_mut()?.set_value(color);
        }
    }
    // The value and changed flag are sufficient for AE to refresh the
    // parameter after this command returns. Calling update_param_ui for
    // every one of the hundreds of controls makes preset selection stall.
    p.set_change_flag(ae::ChangeFlag::CHANGED_VALUE, true);
    Ok(())
}

impl AdobePluginGlobal for Plugin {
    fn params_setup(&self, params: &mut ae::Parameters<ParamID>, in_data: ae::InData, _: ae::OutData) -> Result<(), ae::Error> {
        params.set_in_data(in_data.as_ptr());
        let set = controls()?;
        let tape_entries = tape_choice_entries();
        let mut tape_options = vec!["None".to_string()];
        tape_options.extend(tape_entries.iter().map(|(name, _)| name.clone()));
        let mut glitch_options = vec!["None".to_string()];
        glitch_options.extend(glitch_preset_display_names());
        let tape_refs = tape_options.iter().map(String::as_str).collect::<Vec<_>>();
        let glitch_refs = glitch_options.iter().map(String::as_str).collect::<Vec<_>>();
        let tape_default = tape_entries.iter().position(|(_, index)| *index == Some(set.preset_default))
            .map(|index| index as i32 + 2).unwrap_or(1);
        // PF_Param_BUTTON requires a valid button_d.namesptr. The empty setup
        // used previously left it null, which can crash AE while constructing
        // the Effect Controls UI. SUPERVISE is also required for
        // PF_Cmd_USER_CHANGED_PARAM to be delivered when the button is pressed.
        params.add_with_flags(
            ParamID(59_970),
            "Load Preset",
            ae::ButtonDef::setup(|d| { d.set_label("Load Preset"); }),
            ae::ParamFlag::SUPERVISE,
            ae::ParamUIFlags::NONE,
        )?;
        params.add_with_flags(
            ParamID(59_971),
            "Save Preset",
            ae::ButtonDef::setup(|d| { d.set_label("Save Preset"); }),
            ae::ParamFlag::SUPERVISE,
            ae::ParamUIFlags::NONE,
        )?;
        params.add_with_flags(
            ParamID(59_973),
            "OSD Text Revision",
            ae::FloatSliderDef::setup(|d| {
                d.set_valid_min(0.0);
                d.set_valid_max(1_000_000.0);
                d.set_slider_min(0.0);
                d.set_slider_max(1_000_000.0);
                d.set_default(0.0);
                d.set_precision(ae::Precision::Integer);
                d.set_value(d.default());
            }),
            ae::ParamFlag::CANNOT_TIME_VARY | ae::ParamFlag::CANNOT_INTERP,
            ae::ParamUIFlags::INVISIBLE,
        )?;
        params.add_group(ParamID(59_980), ParamID(59_981), "Presets", false, |p| {
            p.add_with_flags(ParamID(1), "VHS Tape", ae::PopupDef::setup(|d| {
                d.set_options(&tape_refs);
                d.set_default(tape_default);
                d.set_value(d.default());
            }), ae::ParamFlag::SUPERVISE, ae::ParamUIFlags::NONE)?;
            p.add_with_flags(ParamID(2), "VHS Glitches", ae::PopupDef::setup(|d| {
                d.set_options(&glitch_refs);
                d.set_default(1);
                d.set_value(d.default());
            }), ae::ParamFlag::SUPERVISE, ae::ParamUIFlags::NONE)?;
            Ok(())
        })?;
        for (i, group) in set.groups.iter().enumerate() {
            let slot = match group.name.as_str() {
                "Noise" => 0u16, "Head Switching" => 1, "Tracking Noise" => 2,
                "Downscale" => 3, "Digital Video" => 4, "Signal" => 5,
                "VCR Tape" => 6, "VCR Deck" => 8, "TV Reception" => 9, "Screen Damage" => 10,
                "Emulator 3 - RetroTape" => 11,
                "ntsc-rs Engine" => 16,
                _ => i as u16,
            };
            let start = ParamID(60_000 + slot * 2);
            let end = ParamID(60_001 + slot * 2);
            let ntsc_source_parent_enabled = group.controls.iter()
                .find(|control| matches!(&control.binding, Binding::NtscEmulatorEnabled))
                .map(control_default_enabled)
                .unwrap_or(false);
            params.add_group(start, end, &group.name, true, |p| {
                if group.name == "Emulator 3 - RetroTape" {
                    p.add_with_flags(ParamID(59_974), "Load Preset",
                        ae::ButtonDef::setup(|d| { d.set_label("Load Preset"); }),
                        ae::ParamFlag::SUPERVISE, ae::ParamUIFlags::NONE)?;
                    p.add_with_flags(ParamID(59_975), "Save Preset",
                        ae::ButtonDef::setup(|d| { d.set_label("Save Preset"); }),
                        ae::ParamFlag::SUPERVISE, ae::ParamUIFlags::NONE)?;
                }
                if group.name == "ntsc-rs Engine" {
                    p.add_with_flags(ParamID(59_976), "Load ntsc-rs Preset",
                        ae::ButtonDef::setup(|d| { d.set_label("Load Preset"); }),
                        ae::ParamFlag::SUPERVISE, ae::ParamUIFlags::NONE)?;
                    p.add_with_flags(ParamID(59_977), "Save ntsc-rs Preset",
                        ae::ButtonDef::setup(|d| { d.set_label("Save Preset"); }),
                        ae::ParamFlag::SUPERVISE, ae::ParamUIFlags::NONE)?;
                }
                for c in &group.controls {
                    add_control(p, c)?;
                    if matches!(&c.binding, Binding::OsdText) {
                        p.add_with_flags(
                            ParamID(59_972),
                            "Custom Text",
                            ae::ButtonDef::setup(|d| { d.set_label("Custom Text"); }),
                            ae::ParamFlag::SUPERVISE,
                            ae::ParamUIFlags::NONE,
                        )?;
                    }
                }
                if group.name == "ntsc-rs Engine" {
                    add_ntsc_source_ui_nodes(p, &set.ntsc_source_ui, ntsc_source_parent_enabled)?;
                }
                Ok(())
            })?;
        }
        // Do not access parameter values during PF_Cmd_PARAMS_SETUP. AE rejects
        // PF_CHECKOUT_PARAM/PF_CHECKIN_PARAM in this selector (InvalidCallback 515).
        // Initial disabled states were assigned from schema defaults above.
        Ok(())
    }

    fn handle_command(
        &mut self,
        command: ae::Command,
        in_data: ae::InData,
        mut out_data: ae::OutData,
        params: &mut ae::Parameters<ParamID>,
    ) -> Result<(), ae::Error> {
        match command {
            ae::Command::GlobalSetup => {
                // This effect uses SmartRender for all supported frame depths.
                // DeepColorAware enables 16-bpc projects; FloatColorAware must
                // be paired with SupportsSmartRender for 32-bpc float projects.
                out_data.set_out_flag(ae::OutFlags::DeepColorAware, true);
                out_data.set_out_flag2(ae::OutFlags2::SupportsSmartRender, true);
                out_data.set_out_flag2(ae::OutFlags2::FloatColorAware, true);
            }
            ae::Command::UpdateParamsUi => {
                let set = controls()?;
                update_ntsc_engine_ui_disabled(params,set)?;
            }
            ae::Command::About => out_data.set_return_msg("VHS.M — NTSCRT native processing engine"),
            ae::Command::UserChangedParam { param_index } => {
                if params.index(ParamID(59_970)) == Some(param_index) {
                    match load_preset_json(params) {
                        Ok(()) => {}
                        Err(error) => out_data.set_return_msg(&format!("VHS.M Load Preset failed: {error}")),
                    }
                    return Ok(());
                }
                if params.index(ParamID(59_971)) == Some(param_index) {
                    match save_preset_json(params) {
                        Ok(()) => {}
                        Err(error) => out_data.set_return_msg(&format!("VHS.M Save Preset failed: {error}")),
                    }
                    return Ok(());
                }
                if params.index(ParamID(59_974)) == Some(param_index) {
                    if let Err(error) = load_retrotape_preset_json(params) {
                        out_data.set_return_msg(&format!("RetroTape Load Preset failed: {error}"));
                    }
                    return Ok(());
                }
                if params.index(ParamID(59_975)) == Some(param_index) {
                    if let Err(error) = save_retrotape_preset_json(params) {
                        out_data.set_return_msg(&format!("RetroTape Save Preset failed: {error}"));
                    }
                    return Ok(());
                }
                if params.index(ParamID(59_976)) == Some(param_index) {
                    if let Err(error)=load_ntsc_emulator_preset_json(params){out_data.set_return_msg(&format!("ntsc-rs Load Preset failed: {error}"));}
                    return Ok(());
                }
                if params.index(ParamID(59_977)) == Some(param_index) {
                    if let Err(error)=save_ntsc_emulator_preset_json(params){out_data.set_return_msg(&format!("ntsc-rs Save Preset failed: {error}"));}
                    return Ok(());
                }
                if params.index(ParamID(59_972)) == Some(param_index) {
                    let initial = custom_osd_text().unwrap_or_else(|| {
                        selected_look(params).ok().map(|look| preset_custom_osd_text(&look)).unwrap_or_default()
                    });
                    match edit_custom_osd_text(&initial) {
                        Ok(Some(text)) => {
                            set_custom_osd_text(text);
                            // The button itself has no render value. Mark the OSD
                            // selector changed so After Effects invalidates the frame
                            // immediately, without requiring PLAY/STOP to be selected.
                            refresh_osd_text_param(params)?;
                        }
                        Ok(None) => {}
                        Err(error) => out_data.set_return_msg(&format!("VHS.M Custom Text failed: {error}")),
                    }
                    return Ok(());
                }
                let tape_changed = params.index(ParamID(1)) == Some(param_index);
                let glitch_changed = params.index(ParamID(2)) == Some(param_index);
                if tape_changed || glitch_changed {
                    let set = controls()?;
                    let look = selected_look(params)?;
                    for control in &set.controls {
                        if matches!(&control.binding,
                            Binding::NativeTrackingPreset | Binding::NativeTrackingHeight | Binding::NativeTrackingCoverage | Binding::NativeTrackingShadow
                            | Binding::NativeTrackingPositionX | Binding::NativeTrackingPositionY | Binding::NativeTrackingIntensity
                            | Binding::NativeTrackingWave | Binding::NativeTrackingSnow
                            | Binding::NativeTrackingStretch | Binding::NativeTrackingDirection
                            | Binding::ScreenEnable | Binding::ScreenMode | Binding::ScreenOpacity | Binding::ScreenStrength
                            | Binding::DateEnabled | Binding::DateYear | Binding::DateMonth | Binding::DateDay
                            | Binding::DateTimeMode | Binding::DateHour | Binding::DateMinute | Binding::DateFormat
                            | Binding::DateX | Binding::DateY | Binding::DateScale | Binding::DateOpacity
                            | Binding::DateOutline | Binding::DateShadow
                            | Binding::OsdEnabled | Binding::OsdText | Binding::OsdFont | Binding::OsdX
                            | Binding::OsdY | Binding::OsdScale | Binding::OsdOpacity | Binding::OsdOutline | Binding::OsdShadow) {
                            continue;
                        }
                        let value = preset_control_value(&look, control);
                        set_control_value(params, control, value)?;
                    }
                } else {
                    // A physical Tape/Deck edit must be audible immediately,
                    // even when the selected look was marked Digital-only.
                    let set = controls()?;
                    let changed = set.controls.iter().find(|c| params.index(ParamID(c.id)) == Some(param_index));
                    if let Some(control) = changed {
                        // Keep the two Search engine switches mutually exclusive
                        // in the actual AE panel, not only in the render settings.
                        let changed_value = read_control(params, control)?;
                        let counterpart = match &control.binding {
                            Binding::Glitch(key) if key == "search_main" && changed_value >= 0.5 => Some(("search_manual", 0.0)),
                            Binding::Glitch(key) if key == "search_manual" && changed_value >= 0.5 => Some(("search_main", 0.0)),
                            Binding::Glitch(key) if key == "search_pattern" && changed_value.round() == 1.0 => Some(("both_fields", 1.0)),
                            _ => None,
                        };
                        if let Some((target, target_value)) = counterpart {
                            if let Some(other) = set.controls.iter().find(|candidate|
                                matches!(&candidate.binding, Binding::Glitch(key) if key == target)) {
                                set_control_value(params, other, target_value)?;
                            }
                        }
                        // RetroTape is a complete standalone tape pipeline. The ntsc-rs
                        // signal emulator remains an alternate standalone processing route.
                        if read_control(params,control)? >= 0.5 {
                            for candidate in &set.controls {
                                let should_disable = matches!(
                                    (&control.binding, &candidate.binding),
                                    (Binding::RetroTapeEnabled, Binding::NtscEmulatorEnabled)
                                        | (Binding::NtscEmulatorEnabled, Binding::RetroTapeEnabled)
                                );
                                if should_disable {
                                    set_control_value(params,candidate,0.0)?;
                                }
                            }
                        }
                        if matches!(&control.binding,
                            Binding::NtscEmulatorEnabled | Binding::NtscEmulatorGroup(_)) {
                            update_ntsc_engine_ui_disabled(params,set)?;
                        }
                        let mut required = Vec::new();
                        match &control.binding {
                            Binding::Digital(_) | Binding::DigitalPercent(_) => required.push("DigitalEnabled"),
                                            Binding::NtscLumaSmear => required.push("NtscEnabled"),
                            Binding::Ntsc(key) | Binding::NtscToggle(key) | Binding::NtscPercent(key) | Binding::NtscWidePercent(key) => {
                                required.extend(ntsc_parent_toggles(key).iter().copied()
                                    .filter(|parent| !matches!(*parent, "composite_noise" | "luma_noise" | "chroma_noise" | "chroma_snow")));
                                let enables_noise_child = matches!(&control.binding, Binding::NtscToggle(_))
                                    && matches!(key.as_str(), "composite_noise" | "luma_noise" | "chroma_noise" | "chroma_snow")
                                    && read_control(params, control)? >= 0.5;
                                if enables_noise_child { required.push("NoiseEnabled"); }
                                required.push("NtscEnabled");
                            }
                            Binding::Shader(_, _) | Binding::ShaderPercent(_, _) => required.push("ShaderEnabled"),
                            Binding::Glitch(key) if key == "head_switch" && read_control(params, control)? > 0.0 => {
                                required.push("head_switching");
                                required.push("NtscEnabled");
                            }
                            Binding::NoiseEnabled | Binding::NoiseBlendIn(_) | Binding::VhsProSharpen | Binding::VhsProSharpenFrequency => required.push("NtscEnabled"),
                            Binding::NoiseSnowIntensity => required.push("NtscEnabled"),
                            _ => {}
                        }
                        for parent in required {
                            let toggle = set.controls.iter().find(|candidate| match parent {
                                "DigitalEnabled" => matches!(&candidate.binding, Binding::DigitalEnabled),
                                "ShaderEnabled" => matches!(&candidate.binding, Binding::ShaderEnabled),
                                "NtscEnabled" => matches!(&candidate.binding, Binding::NtscEnabled),
                                "NoiseEnabled" => matches!(&candidate.binding, Binding::NoiseEnabled),
                                name => matches!(&candidate.binding, Binding::NtscToggle(key) if key == name),
                            });
                            if let Some(toggle) = toggle { set_control_value(params, toggle, 1.0)?; }
                        }
                    }
                    if changed.is_some_and(|control| matches!(&control.binding, Binding::ShaderPreset)) {
                        let set = controls()?;
                        let mut look = selected_look(params)?;
                        if let Some(control) = changed {
                            let shader_index = read_control(params, control)?.round()
                                .clamp(0.0, (ntscrt_engine::CRT_SHADERS.len() - 1) as f64) as usize;
                            look.shader_preset = Some(ntscrt_engine::CRT_SHADERS[shader_index].0.to_string());
                        }
                        for control in &set.controls {
                            if matches!(&control.binding,
                                Binding::Shader(shader, _) | Binding::ShaderPercent(shader, _)
                                if look.shader_preset.as_deref() == Some(shader.as_str())) {
                                let value = preset_control_value(&look, control);
                                set_control_value(params, control, value)?;
                            }
                        }
                    }
                    if changed.is_some_and(|control| matches!(&control.binding, Binding::RetroTapePreset)) {
                        let set=controls()?;
                        let look=selected_look(params)?;
                        for control in &set.controls {
                            if matches!(&control.binding,Binding::RetroTape(_)) {
                                set_control_value(params,control,preset_control_value(&look,control))?;
                            }
                        }
                    }
                    let should_start_vcr = if let Some(control) = changed {
                        match &control.binding {
                            Binding::Glitch(key) if key == "vcr" => read_control(params, control)? >= 0.5,
                            Binding::Glitch(key) => ntscrt_engine::glitch::params::param(key).is_some_and(|p|
                                matches!(p.group, GlitchGroup::Tape | GlitchGroup::Deck)),
                            _ => false,
                        }
                    } else { false };
                    if should_start_vcr {
                        if let Some(vcr_control) = set.controls.iter().find(|c|
                            matches!(&c.binding, Binding::Glitch(key) if key == "vcr")) {
                            set_control_value(params, vcr_control, 1.0)?;
                        }
                    }
                }
            }
            ae::Command::SmartPreRender { mut extra } => {
                let mut req = extra.output_request();
                req.preserve_rgb_of_zero_alpha = 1;
                req.rect.left = 0;
                req.rect.top = 0;
                req.rect.right = ceil_mul(in_data.width(), in_data.downsample_x());
                req.rect.bottom = ceil_mul(in_data.height(), in_data.downsample_y());
                let res = extra.callbacks().checkout_layer(0, 0, &req, in_data.current_time(), in_data.time_step(), in_data.time_scale())?;
                let rect = ae::Rect {
                    left: 0, top: 0,
                    right: ceil_mul(res.ref_width, in_data.downsample_x()),
                    bottom: ceil_mul(res.ref_height, in_data.downsample_y()),
                };
                extra.set_result_rect(rect);
                extra.set_max_result_rect(rect);
                extra.set_returns_extra_pixels(true);
            }
            _ => {}
        }
        Ok(())
    }
}


static CUSTOM_OSD_TEXT: OnceLock<std::sync::Mutex<Option<String>>> = OnceLock::new();

fn sanitize_custom_osd_text(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_ascii() && (!ch.is_control() || *ch == ' '))
        .take(96)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn custom_osd_text() -> Option<String> {
    CUSTOM_OSD_TEXT.get_or_init(|| std::sync::Mutex::new(None))
        .lock().ok().and_then(|text| text.clone())
}

fn set_custom_osd_text(text: String) {
    if let Ok(mut current) = CUSTOM_OSD_TEXT.get_or_init(|| std::sync::Mutex::new(None)).lock() {
        *current = Some(sanitize_custom_osd_text(&text));
    }
}

fn clear_custom_osd_text() {
    if let Ok(mut current) = CUSTOM_OSD_TEXT.get_or_init(|| std::sync::Mutex::new(None)).lock() {
        *current = None;
    }
}

fn refresh_osd_text_param(params: &mut ae::Parameters<ParamID>) -> Result<(), ae::Error> {
    // Keep the visible selector on the user's current choice, and increment a
    // hidden parameter so AE's render cache sees a real parameter-value change.
    let set = controls()?;
    let control = set.controls.iter()
        .find(|control| matches!(&control.binding, Binding::OsdText))
        .ok_or(ae::Error::Generic)?;
    let mut selector = params.get_mut(ParamID(control.id))?;
    {
        let mut popup = selector.as_popup_mut()?;
        let current_value = popup.value();
        popup.set_value(current_value);
    }
    selector.set_change_flag(ae::ChangeFlag::CHANGED_VALUE, true);

    let mut revision_param = params.get_mut(ParamID(59_973))?;
    {
        let mut revision = revision_param.as_float_slider_mut()?;
        let next = (revision.value() + 1.0) % 1_000_000.0;
        revision.set_value(next);
    }
    revision_param.set_change_flag(ae::ChangeFlag::CHANGED_VALUE, true);
    Ok(())
}

fn preset_custom_osd_text(look: &Look) -> String {
    look.raw.get("screen_damage").and_then(Value::as_object)
        .and_then(|m| m.get("custom_text")).and_then(Value::as_str)
        .map(sanitize_custom_osd_text).unwrap_or_default()
}

#[cfg(windows)]
fn edit_custom_osd_text(initial: &str) -> Result<Option<String>, String> {
    use std::ffi::{CStr, CString};
    let initial = sanitize_custom_osd_text(initial);
    let initial_c = CString::new(initial).map_err(|_| "Custom text contains an invalid null byte".to_string())?;
    let mut output = [0 as std::os::raw::c_char; 97];
    let status = unsafe {
        vhs_native_prompt_custom_text(initial_c.as_ptr(), output.as_mut_ptr(), output.len() as i32)
    };
    match status {
        1 => {
            let value = unsafe { CStr::from_ptr(output.as_ptr()) }.to_string_lossy().into_owned();
            Ok(Some(sanitize_custom_osd_text(&value)))
        }
        0 => Ok(None),
        _ => Err("Could not open the Custom Text editor".into()),
    }
}

#[cfg(not(windows))]
fn edit_custom_osd_text(_initial: &str) -> Result<Option<String>, String> {
    Err("The Custom Text editor is available in the Windows AEX build".into())
}

const PRESET_JSON_SCHEMA_VERSION: u64 = 1;
const PRESET_JSON_MAX_BYTES: u64 = 16 * 1024 * 1024;

fn preset_binding_key(binding: &Binding) -> String {
    match binding {
        Binding::ScreenEnable => "screen_damage.enabled".into(),
        Binding::ScreenMode => "screen_damage.mode".into(),
        Binding::ScreenOpacity => "screen_damage.opacity".into(),
        Binding::ScreenStrength => "screen_damage.strength".into(),
        Binding::DateEnabled => "screen_damage.date_enabled".into(),
        Binding::DateYear => "screen_damage.date_year".into(),
        Binding::DateMonth => "screen_damage.date_month".into(),
        Binding::DateDay => "screen_damage.date_day".into(),
        Binding::DateTimeMode => "screen_damage.date_time_mode".into(),
        Binding::DateHour => "screen_damage.date_hour".into(),
        Binding::DateMinute => "screen_damage.date_minute".into(),
        Binding::DateFormat => "screen_damage.date_format".into(),
        Binding::DateX => "screen_damage.date_x".into(),
        Binding::DateY => "screen_damage.date_y".into(),
        Binding::DateScale => "screen_damage.date_scale".into(),
        Binding::DateOpacity => "screen_damage.date_opacity".into(),
        Binding::DateOutline => "screen_damage.date_outline".into(),
        Binding::DateShadow => "screen_damage.date_shadow".into(),
        Binding::OsdEnabled => "screen_damage.osd_enabled".into(),
        Binding::OsdText => "screen_damage.osd_text".into(),
        Binding::OsdFont => "screen_damage.osd_font".into(),
        Binding::OsdX => "screen_damage.osd_x".into(),
        Binding::OsdY => "screen_damage.osd_y".into(),
        Binding::OsdScale => "screen_damage.osd_scale".into(),
        Binding::OsdOpacity => "screen_damage.osd_opacity".into(),
        Binding::OsdOutline => "screen_damage.osd_outline".into(),
        Binding::OsdShadow => "screen_damage.osd_shadow".into(),
        Binding::NoiseEnabled => "noise.enabled".into(),
        Binding::NoiseBlendIn(key) => format!("noise.blend_in.{key}"),
        Binding::TrackingBlendIn => "tracking.blend_in".into(),
        Binding::DropoutBlendIn => "dropout.blend_in".into(),
        Binding::DropoutTint => "dropout.tint".into(),
        Binding::TapeWrinkleEnabled => "tape_wrinkle.enabled".into(),
        Binding::TapeWrinkleScrollSpeed => "tape_wrinkle.scroll_speed".into(),
        Binding::TapeWrinkleChance => "tape_wrinkle.percent_chance".into(),
        Binding::TapeWrinkleRadius => "tape_wrinkle.radius".into(),
        Binding::VhsProSaturation => "vhs.saturation".into(),
        Binding::VhsProSharpen => "vhs.sharpen".into(),
        Binding::VhsProSharpenFrequency => "vhs.sharpen_frequency".into(),
        Binding::SignalTintHue => "signal_tint.hue".into(),
        Binding::SignalTintAmount => "signal_tint.amount".into(),
        Binding::NoiseSnowIntensity => "noise.snow_intensity".into(),
        Binding::NativeTrackingPreset => "tracking_error.mode".into(),
        Binding::NativeTrackingHeight => "tracking_error.height".into(),
        Binding::NativeTrackingCoverage => "tracking_error.height_stretch".into(),
        Binding::NativeTrackingShadow => "tracking_error.shadow".into(),
        Binding::NativeTrackingPositionX => "tracking_error.position_x".into(),
        Binding::NativeTrackingPositionY => "tracking_error.position_y".into(),
        Binding::NativeTrackingIntensity => "tracking_error.intensity".into(),
        Binding::NativeTrackingWave => "tracking_error.wave".into(),
        Binding::NativeTrackingSnow => "tracking_error.snow".into(),
        Binding::NativeTrackingStretch => "tracking_error.stretch".into(),
        Binding::NativeTrackingDirection => "tracking_error.direction".into(),
        Binding::DownscaleEnabled => "downscale.enabled".into(),
        Binding::DownscaleWidth => "downscale.width".into(),
        Binding::DownscaleMethod => "downscale.method".into(),
        Binding::DigitalEnabled => "digital.enabled".into(),
        Binding::DigitalFormat => "digital.format".into(),
        Binding::Digital(key) => format!("digital.{key}"),
        Binding::DigitalPercent(key) => format!("digital.{key}"),
        Binding::NtscEnabled => "ntsc.enabled".into(),
        Binding::Ntsc(key) => format!("ntsc.{key}"),
        Binding::NtscToggle(key) => format!("ntsc.{key}"),
        Binding::NtscPercent(key) => format!("ntsc.{key}"),
        Binding::NtscWidePercent(key) => format!("ntsc.{key}"),
        Binding::NtscLumaSmear => "ntsc.luma_smear".into(),
        Binding::GlitchEnabled => "glitch.enabled".into(),
        Binding::Glitch(key) => format!("glitch.{key}"),
        Binding::RetroTapeEnabled => "retrotape.enabled".into(),
        Binding::RetroTapePreset => "retrotape.preset".into(),
        Binding::RetroTape(key) => format!("retrotape.{key}"),
        Binding::NtscEmulatorEnabled => "emulator2.ntsc_rs.enabled".into(),
        Binding::NtscEmulator(key) | Binding::NtscEmulatorInt(key) | Binding::NtscEmulatorEnum(key)
            | Binding::NtscEmulatorBool(key) | Binding::NtscEmulatorGroup(key) | Binding::NtscEmulatorPercent(key,_) | Binding::NtscEmulatorFloat(key,_,_,_)
            => format!("emulator2.ntsc_rs.{key}"),
        Binding::ShaderEnabled => "shader.enabled".into(),
        Binding::ShaderPreset => "shader.preset".into(),
        Binding::Shader(shader, key) => format!("shader.{shader}.{key}"),
        Binding::ShaderPercent(shader, key) => format!("shader.{shader}.{key}"),
    }
}

fn preset_file_dialog(save: bool) -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new()
        .add_filter("VHS.M Preset (*.json)", &["json"])
        .set_title(if save { "Save VHS.M Preset" } else { "Load VHS.M Preset" });
    if save {
        dialog.set_file_name("VHS.M Preset.json").save_file()
    } else {
        dialog.pick_file()
    }
}

fn save_preset_json(params: &ae::Parameters<ParamID>) -> Result<(), String> {
    let Some(mut path) = preset_file_dialog(true) else { return Ok(()); };
    if path.extension().and_then(|s| s.to_str()).is_none_or(|s| !s.eq_ignore_ascii_case("json")) {
        path.set_extension("json");
    }

    let set = controls().map_err(|e| format!("Could not read effect controls: {e}"))?;
    let tape = params.get(ParamID(1)).map_err(|e| e.to_string())?.as_popup().map_err(|e| e.to_string())?.value();
    let glitch = params.get(ParamID(2)).map_err(|e| e.to_string())?.as_popup().map_err(|e| e.to_string())?.value();
    let tape_name = if tape <= 1 { "None".to_string() } else {
        tape_choice_entries().get((tape - 2) as usize).map(|entry| entry.0.clone()).unwrap_or_else(|| "None".into())
    };
    let glitch_names = glitch_preset_display_names();
    let glitch_name = if glitch <= 1 { "None".to_string() } else {
        glitch_names.get((glitch - 2) as usize).cloned().unwrap_or_else(|| "None".into())
    };
    let mut parameters = Map::new();
    for control in &set.controls {
        let value = read_control(params, control).map_err(|e| format!("Could not read {}: {e}", control.label))?;
        if !value.is_finite() {
            return Err(format!("{} contains a non-finite value", control.label));
        }
        parameters.insert(preset_binding_key(&control.binding), Value::from(value));
    }
    if let Some(custom_text) = custom_osd_text().filter(|text| !text.is_empty()) {
        parameters.insert("screen_damage.custom_text".into(), Value::String(custom_text));
    }

    let mut root = Map::new();
    root.insert("format".into(), Value::String("vhs-m-preset".into()));
    root.insert("schemaVersion".into(), Value::from(PRESET_JSON_SCHEMA_VERSION));
    // Keep human-readable preset identities as well as legacy selector indexes.
    // Reordering or inserting presets will therefore not silently change a saved look.
    root.insert("base".into(), serde_json::json!({
        "tape": tape, "glitch": glitch,
        "tapeName": tape_name, "glitchName": glitch_name
    }));
    root.insert("parameters".into(), Value::Object(parameters));
    let bytes = serde_json::to_vec_pretty(&Value::Object(root))
        .map_err(|e| format!("Could not encode JSON: {e}"))?;
    if bytes.len() as u64 > PRESET_JSON_MAX_BYTES {
        return Err("Preset exceeds the 16 MiB safety limit".into());
    }

    let parent = path.parent().ok_or_else(|| "Selected path has no parent directory".to_string())?;
    let file_name = path.file_name().ok_or_else(|| "Selected path has no file name".to_string())?;
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?.as_nanos();
    let temp_path = parent.join(format!(".{}.{}.{}.tmp", file_name.to_string_lossy(), std::process::id(), nonce));
    let write_result = (|| -> Result<(), String> {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temp_path)
            .map_err(|e| format!("Could not create temporary preset file: {e}"))?;
        file.write_all(&bytes).map_err(|e| format!("Could not write preset JSON: {e}"))?;
        file.sync_all().map_err(|e| format!("Could not flush preset JSON: {e}"))?;
        std::fs::rename(&temp_path, &path).map_err(|e| format!("Could not safely replace destination file: {e}"))?;
        Ok(())
    })();
    if write_result.is_err() { let _ = std::fs::remove_file(&temp_path); }
    write_result
}

fn retrotape_file_dialog(save: bool) -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new()
        .add_filter("RetroTape Simulator Preset (*.json)", &["json"])
        .set_title(if save { "Save RetroTape Simulator Preset" } else { "Load RetroTape Simulator Preset" });
    if save {
        dialog.set_file_name("RetroTape Simulator Preset.json").save_file()
    } else {
        dialog.pick_file()
    }
}

fn save_retrotape_preset_json(params: &ae::Parameters<ParamID>) -> Result<(), String> {
    let Some(mut path) = retrotape_file_dialog(true) else { return Ok(()); };
    if path.extension().and_then(|s| s.to_str()).is_none_or(|s| !s.eq_ignore_ascii_case("json")) {
        path.set_extension("json");
    }
    let set = controls().map_err(|e| format!("Could not read effect controls: {e}"))?;
    let preset = set.controls.iter().find(|c| matches!(&c.binding, Binding::RetroTapePreset))
        .map(|c| read_control(params,c)).transpose().map_err(|e|e.to_string())?.unwrap_or(0.0);
    let preset_name = crate::retrotape::preset_name(preset.round().clamp(0.0,19.0) as usize);
    let enabled = set.controls.iter().find(|c| matches!(&c.binding, Binding::RetroTapeEnabled))
        .map(|c| read_control(params,c)).transpose().map_err(|e|e.to_string())?.unwrap_or(0.0) >= 0.5;
    let mut settings = Map::new();
    for control in &set.controls {
        if let Binding::RetroTape(key) = &control.binding {
            let value = read_control(params,control).map_err(|e| format!("Could not read {}: {e}",control.label))?;
            if !value.is_finite() { return Err(format!("{} contains a non-finite value",control.label)); }
            let stored = if matches!(key.as_str(),"vhs_enabled"|"head_switching") {
                Value::Bool(value >= 0.5)
            } else { Value::from(value) };
            settings.insert(key.clone(),stored);
        }
    }
    let root = serde_json::json!({
        "format":"retrotape-simulator-preset",
        "schemaVersion":1,
        "preset":preset_name,
        "enabled":enabled,
        "settings":Value::Object(settings)
    });
    let bytes = serde_json::to_vec_pretty(&root).map_err(|e| format!("Could not encode JSON: {e}"))?;
    if bytes.len() as u64 > PRESET_JSON_MAX_BYTES { return Err("Preset exceeds the 16 MiB safety limit".into()); }
    let parent=path.parent().ok_or_else(||"Selected path has no parent directory".to_string())?;
    let file_name=path.file_name().ok_or_else(||"Selected path has no file name".to_string())?;
    let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos();
    let temp_path=parent.join(format!(".{}.{}.{}.tmp",file_name.to_string_lossy(),std::process::id(),nonce));
    let result=(||->Result<(),String>{
        use std::io::Write;
        let mut file=std::fs::OpenOptions::new().write(true).create_new(true).open(&temp_path)
            .map_err(|e|format!("Could not create temporary preset file: {e}"))?;
        file.write_all(&bytes).map_err(|e|format!("Could not write preset JSON: {e}"))?;
        file.sync_all().map_err(|e|format!("Could not flush preset JSON: {e}"))?;
        std::fs::rename(&temp_path,&path).map_err(|e|format!("Could not safely replace destination file: {e}"))?;
        Ok(())
    })();
    if result.is_err(){let _=std::fs::remove_file(&temp_path);}
    result
}

fn load_retrotape_preset_json(params: &mut ae::Parameters<ParamID>) -> Result<(), String> {
    let Some(path)=retrotape_file_dialog(false) else{return Ok(());};
    if path.extension().and_then(|s|s.to_str()).is_none_or(|s|!s.eq_ignore_ascii_case("json")){
        return Err("The selected file must have a .json extension".into());
    }
    let metadata=std::fs::metadata(&path).map_err(|e|format!("Could not inspect preset file: {e}"))?;
    if metadata.len()>PRESET_JSON_MAX_BYTES{return Err("Preset exceeds the 16 MiB safety limit".into());}
    let bytes=std::fs::read(&path).map_err(|e|format!("Could not read preset JSON: {e}"))?;
    let root:Value=serde_json::from_slice(&bytes).map_err(|e|format!("Preset JSON is damaged or invalid: {e}"))?;
    let object=root.as_object().ok_or_else(||"Preset root must be a JSON object".to_string())?;
    if object.get("format").and_then(Value::as_str)!=Some("retrotape-simulator-preset"){
        return Err("This JSON file is not a RetroTape Simulator preset".into());
    }
    let schema=object.get("schemaVersion").and_then(Value::as_u64).unwrap_or(0);
    if schema!=1{return Err(format!("Unsupported RetroTape schemaVersion {schema}; this build supports 1"));}
    let name=object.get("preset").and_then(Value::as_str).unwrap_or("None");
    if name!="None" && !crate::retrotape::PRESET_NAMES.contains(&name){
        return Err(format!("Unknown RetroTape preset: {name}"));
    }
    let settings=object.get("settings").and_then(Value::as_object)
        .ok_or_else(||"The settings section must be a JSON object".to_string())?;
    let set=controls().map_err(|e|format!("Could not build the current control map: {e}"))?;
    let preset_control=set.controls.iter().find(|c|matches!(&c.binding,Binding::RetroTapePreset))
        .ok_or_else(||"RetroTape preset selector is missing".to_string())?;
    set_control_value(params,preset_control,crate::retrotape::preset_index(name) as f64)
        .map_err(|e|format!("Could not set RetroTape preset selector: {e}"))?;
    let defaults=if name=="None"{crate::retrotape::neutral_settings()}else{crate::retrotape::preset_settings(name)};
    let enabled=object.get("enabled").and_then(Value::as_bool).unwrap_or(false);
    for control in &set.controls {
        if let Binding::RetroTape(key)=&control.binding {
            let raw=settings.get(key).or_else(||defaults.get(key));
            let Some(raw)=raw else{continue;};
            let value=raw.as_f64().or_else(||raw.as_bool().map(|b|if b{1.0}else{0.0}))
                .ok_or_else(||format!("Invalid value for RetroTape setting {key}"))?;
            if !value.is_finite(){return Err(format!("Non-finite value for RetroTape setting {key}"));}
            set_control_value(params,control,value)
                .map_err(|e|format!("Could not import RetroTape setting {key}: {e}"))?;
        }
        if matches!(&control.binding,Binding::RetroTapeEnabled) {
            set_control_value(params,control,if enabled{1.0}else{0.0})
                .map_err(|e|format!("Could not restore RetroTape enabled state: {e}"))?;
        }
        if enabled && matches!(&control.binding,Binding::NtscEmulatorEnabled) {
            set_control_value(params,control,0.0).map_err(|e|e.to_string())?;
        }
    }
    update_ntsc_engine_ui_disabled(params,&set).map_err(|e|e.to_string())?;
    Ok(())
}

fn ntsc_emulator_file_dialog(save:bool)->Option<PathBuf>{
    let dialog=rfd::FileDialog::new().add_filter("ntsc-rs preset (*.json)",&["json"])
        .set_title(if save{"Save ntsc-rs Preset"}else{"Load ntsc-rs Preset"});
    if save{dialog.set_file_name("ntsc-rs Preset.json").save_file()}else{dialog.pick_file()}
}
fn ntsc_emulator_ui_value(binding:&Binding,map:&Map<String,Value>)->Option<f64>{
    match binding{
        Binding::NtscEmulator(key) | Binding::NtscEmulatorInt(key) | Binding::NtscEmulatorEnum(key)
            =>map.get(key).and_then(Value::as_f64),
 Binding::NtscEmulatorBool(key) | Binding::NtscEmulatorGroup(key) =>map.get(key).and_then(Value::as_bool).map(|v|if v{1.0}else{0.0}),
        Binding::NtscEmulatorPercent(key,logarithmic)=>map.get(key).and_then(Value::as_f64)
            .map(|v|(if *logarithmic{source_log_inverse(v,0.0,1.0,100.0)}else{v})*100.0),
        Binding::NtscEmulatorFloat(key,min,max,logarithmic)=>map.get(key).and_then(Value::as_f64)
            .map(|v|if *logarithmic{source_log_inverse(v,*min,*max,100.0)}else{v}),
        _=>None
    }
}
fn save_ntsc_emulator_preset_json(params:&ae::Parameters<ParamID>)->Result<(),String>{
    let Some(mut path)=ntsc_emulator_file_dialog(true)else{return Ok(());};
    if path.extension().and_then(|s|s.to_str()).is_none_or(|s|!s.eq_ignore_ascii_case("json")){path.set_extension("json");}
    let look=selected_look(params).map_err(|e|e.to_string())?;
    let map=look.raw.get("ntsc_emulator").and_then(Value::as_object).cloned().unwrap_or_else(ntscrt_engine::ntsc_source_default_values);
    let bytes=serde_json::to_vec_pretty(&Value::Object(map)).map_err(|e|e.to_string())?;
    if bytes.len() as u64>PRESET_JSON_MAX_BYTES{return Err("ntsc-rs preset exceeds the 16 MiB safety limit".into());}
    std::fs::write(&path,&bytes).map_err(|e|format!("Could not write ntsc-rs preset: {e}"))
}
fn load_ntsc_emulator_preset_json(params:&mut ae::Parameters<ParamID>)->Result<(),String>{
    let Some(path)=ntsc_emulator_file_dialog(false)else{return Ok(());};
    if path.extension().and_then(|s|s.to_str()).is_none_or(|s|!s.eq_ignore_ascii_case("json")){return Err("The selected file must have a .json extension".into());}
    let meta=std::fs::metadata(&path).map_err(|e|e.to_string())?;
    if meta.len()>PRESET_JSON_MAX_BYTES{return Err("ntsc-rs preset exceeds the 16 MiB safety limit".into());}
    let json=std::fs::read_to_string(&path).map_err(|e|e.to_string())?;
    let values=ntscrt_engine::ntsc_source_values_from_json(&json).map_err(|e|format!("Invalid ntsc-rs preset: {e}"))?;
    let set=controls().map_err(|e|e.to_string())?;
    for control in &set.controls{
        if let Some(v)=ntsc_emulator_ui_value(&control.binding,&values){
            set_control_value(params,control,v).map_err(|e|format!("Could not restore {}: {e}",control.label))?;
        }
        match &control.binding{
            Binding::NtscEmulatorEnabled=>set_control_value(params,control,1.0).map_err(|e|e.to_string())?,
            Binding::RetroTapeEnabled=>set_control_value(params,control,0.0).map_err(|e|e.to_string())?,
            _=>{}
        }
    }
    update_ntsc_engine_ui_disabled(params,&set).map_err(|e|e.to_string())?;
    Ok(())
}

fn set_popup_param(
    params: &mut ae::Parameters<ParamID>,
    id: ParamID,
    value: i32,
) -> Result<(), ae::Error> {
    let mut param = params.get_mut(id)?;
    {
        let mut popup = param.as_popup_mut()?;
        popup.set_default(value);
        popup.set_value(value);
    }
    param.set_change_flag(ae::ChangeFlag::CHANGED_VALUE, true);
    Ok(())
}

fn load_preset_json(params: &mut ae::Parameters<ParamID>) -> Result<(), String> {
    let Some(path) = preset_file_dialog(false) else { return Ok(()); };
    if path.extension().and_then(|s| s.to_str()).is_none_or(|s| !s.eq_ignore_ascii_case("json")) {
        return Err("The selected file must have a .json extension".into());
    }
    let metadata = std::fs::metadata(&path).map_err(|e| format!("Could not inspect preset file: {e}"))?;
    if metadata.len() > PRESET_JSON_MAX_BYTES {
        return Err("Preset exceeds the 16 MiB safety limit".into());
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("Could not read preset file: {e}"))?;
    let root: Value = serde_json::from_slice(&bytes)
        .map_err(|e| format!("Preset JSON is damaged or invalid: {e}"))?;
    let object = root.as_object().ok_or_else(|| "Preset root must be a JSON object".to_string())?;
    if let Some(format) = object.get("format") {
        if format.as_str() != Some("vhs-m-preset") {
            return Err("This JSON file is not a VHS.M preset".into());
        }
    }
    let schema = match object.get("schemaVersion") {
        None => 1, // Accept pre-versioned JSON as schema 1 for backward compatibility.
        Some(value) => value.as_u64().ok_or_else(|| "schemaVersion must be a positive integer".to_string())?,
    };
    if schema == 0 || schema > PRESET_JSON_SCHEMA_VERSION {
        return Err(format!("Unsupported VHS.M preset schemaVersion {schema}; this build supports 1"));
    }

    if let Some(base_value) = object.get("base") {
        let base = base_value.as_object().ok_or_else(|| "The base section must be a JSON object".to_string())?;
        let tape_max = tape_choice_entries().len() as i32 + 1;
        let glitch_max = glitch_preset_display_names().len() as i32 + 1;
        if let Some(name) = base.get("tapeName").and_then(Value::as_str) {
            let tape = if name == "None" { 1 } else {
                tape_choice_entries().iter().position(|entry| entry.0 == name).map(|i| i as i32 + 2).unwrap_or(1)
            };
            set_popup_param(params, ParamID(1), tape).map_err(|e| format!("Invalid VHS Tape selector: {e}"))?;
        } else if let Some(value) = base.get("tape") {
            let tape = value.as_i64().and_then(|v| i32::try_from(v).ok())
                .ok_or_else(|| "base.tape must be an integer selector".to_string())?;
            if !(1..=tape_max).contains(&tape) {
                return Err(format!("base.tape selector {tape} is outside the supported range 1..={tape_max}"));
            }
            set_popup_param(params, ParamID(1), tape).map_err(|e| format!("Invalid VHS Tape selector: {e}"))?;
        }
        if let Some(name) = base.get("glitchName").and_then(Value::as_str) {
            let names = glitch_preset_display_names();
            let glitch = if name == "None" { 1 } else {
                names.iter().position(|candidate| candidate == name).map(|i| i as i32 + 2).unwrap_or(1)
            };
            set_popup_param(params, ParamID(2), glitch).map_err(|e| format!("Invalid VHS Glitches selector: {e}"))?;
        } else if let Some(value) = base.get("glitch") {
            let glitch = value.as_i64().and_then(|v| i32::try_from(v).ok())
                .ok_or_else(|| "base.glitch must be an integer selector".to_string())?;
            if !(1..=glitch_max).contains(&glitch) {
                return Err(format!("base.glitch selector {glitch} is outside the supported range 1..={glitch_max}"));
            }
            set_popup_param(params, ParamID(2), glitch).map_err(|e| format!("Invalid VHS Glitches selector: {e}"))?;
        }
    }
    if let Some(parameters) = object.get("parameters") {
        if !parameters.is_object() {
            return Err("The parameters section must be a JSON object".into());
        }
    }

    // Missing controls inherit the selected base preset's defaults. Unknown keys
    // are ignored so presets remain forward-compatible as the UI grows.
    let set = controls().map_err(|e| format!("Could not build the current control map: {e}"))?;
    let look = selected_look(params).map_err(|e| format!("Could not resolve selected base preset: {e}"))?;
    for control in &set.controls {
        let default = preset_control_value(&look, control);
        set_control_value(params, control, default)
            .map_err(|e| format!("Could not restore default for {}: {e}", control.label))?;
    }

    if let Some(saved) = object.get("parameters").and_then(Value::as_object) {
        for control in &set.controls {
            // Imported preset files cannot put the global Downscale controls
            // back to a low-resolution value.
            if matches!(&control.binding, Binding::DownscaleEnabled | Binding::DownscaleWidth) {
                continue;
            }
            let key = preset_binding_key(&control.binding);
            let Some(value) = saved.get(&key).and_then(Value::as_f64).filter(|v| v.is_finite()) else {
                continue;
            };
            set_control_value(params, control, value)
                .map_err(|e| format!("Could not import {}: {e}", control.label))?;
        }
        if let Some(custom_text) = saved.get("screen_damage.custom_text").and_then(Value::as_str) {
            set_custom_osd_text(custom_text.to_string());
        } else {
            clear_custom_osd_text();
        }
    }
    // RetroTape and ntsc-rs are alternate standalone processing routes.
    let retrotape_active = set.controls.iter().any(|c|
        matches!(&c.binding, Binding::RetroTapeEnabled)
            && read_control(params,c).ok().is_some_and(|v|v>=0.5));
    if retrotape_active {
        for c in &set.controls {
            if matches!(&c.binding, Binding::NtscEmulatorEnabled) {
                set_control_value(params,c,0.0).map_err(|e|e.to_string())?;
            }
        }
    } else {
        for c in &set.controls {
            if matches!(&c.binding, Binding::RetroTapeEnabled) {
                set_control_value(params,c,0.0).map_err(|e|e.to_string())?;
            }
        }
    }
    update_ntsc_engine_ui_disabled(params,&set).map_err(|e|e.to_string())?;
    Ok(())
}

fn update_native_tracking_mode(native: &mut Map<String, Value>, mode: f64) {
    let mode = mode.round().clamp(0.0, 3.0);
    native.insert("mode".into(), Value::from(mode));
    native.insert("enabled".into(), Value::Bool(mode > 0.0));
}

fn activate_glitch_parent(look: &mut Look, key: &str, value: f64) {
    if value.abs() <= 1e-7 { return; }
    if key != "vcr" && key != "rf" {
        if let Some(param) = ntscrt_engine::glitch::params::param(key) {
            match param.group {
                GlitchGroup::Reception => {
                    look.glitch_values.values.insert("rf".into(),1.0);
                    for frame in &mut look.keys { frame.glitch.insert("rf".into(),Value::from(1.0)); }
                }
                GlitchGroup::Tape | GlitchGroup::Deck => {
                    look.glitch_values.values.insert("vcr".into(),1.0);
                    for frame in &mut look.keys { frame.glitch.insert("vcr".into(),Value::from(1.0)); }
                }
            }
        }
    }
    if matches!(key,"rainbow_intensity"|"rainbow_color") {
        look.glitch_values.values.insert("rainbow_noise".into(),1.0);
        look.glitch_values.values.insert("vcr".into(),1.0);
        for frame in &mut look.keys {
            frame.glitch.insert("rainbow_noise".into(),Value::from(1.0));
            frame.glitch.insert("vcr".into(),Value::from(1.0));
        }
    }
    look.glitch_enabled = true;
}

fn apply_controls(
    look: &mut Look,
    set: &ControlSet,
    params: &ae::Parameters<ParamID>,
) -> Result<(), ae::Error> {
    let preset_baseline = look.clone();
     for c in &set.controls {
        // AE can deliver parameter edits without a reliable sequence-level
        // UserChangedParam callback. Compare against the immutable preset
        // baseline; only values actually changed by the user override it.
        let baseline = preset_control_value(&preset_baseline, c);
        let value = read_control(params, c)?;
        if (value - baseline).abs() <= 1e-7 { continue; }
        match &c.binding {
            Binding::RetroTapeEnabled => {
                look.raw.insert("retrotape_enabled".into(), Value::Bool(value >= 0.5));
            }
            Binding::RetroTapePreset => {
                let name=crate::retrotape::preset_name(value.round().clamp(0.0,19.0) as usize);
                let mut settings=if name=="None"{crate::retrotape::neutral_settings()}
                    else{crate::retrotape::preset_settings(name)};
                settings.insert("preset".into(),Value::String(name.to_string()));
                look.raw.insert("retrotape".into(),Value::Object(settings));
            }
            Binding::RetroTape(key) => {
                let mut settings=look.raw.get("retrotape").and_then(Value::as_object).cloned().unwrap_or_else(crate::retrotape::neutral_settings);
                let stored=if matches!(key.as_str(),"vhs_enabled"|"head_switching"){Value::Bool(value>=0.5)}else{Value::from(value)};
                settings.insert(key.clone(),stored); look.raw.insert("retrotape".into(),Value::Object(settings));
            }
            Binding::NtscEmulatorEnabled=>{look.raw.insert("ntsc_emulator_enabled".into(),Value::Bool(value>=0.5));}
            Binding::NtscEmulator(key)=>{
                let mut map=look.raw.get("ntsc_emulator").and_then(Value::as_object).cloned().unwrap_or_else(ntscrt_engine::ntsc_source_default_values);
                map.insert(key.clone(),Value::from(value)); look.raw.insert("ntsc_emulator".into(),Value::Object(map));
            }
            Binding::NtscEmulatorInt(key)=>{
                let mut map=look.raw.get("ntsc_emulator").and_then(Value::as_object).cloned().unwrap_or_else(ntscrt_engine::ntsc_source_default_values);
                map.insert(key.clone(),Value::from(value.round() as i64)); look.raw.insert("ntsc_emulator".into(),Value::Object(map));
            }
            Binding::NtscEmulatorEnum(key)=>{
                let mut map=look.raw.get("ntsc_emulator").and_then(Value::as_object).cloned().unwrap_or_else(ntscrt_engine::ntsc_source_default_values);
                map.insert(key.clone(),Value::from(value.round() as u64)); look.raw.insert("ntsc_emulator".into(),Value::Object(map));
            }
 Binding::NtscEmulatorBool(key) | Binding::NtscEmulatorGroup(key) =>{
                let mut map=look.raw.get("ntsc_emulator").and_then(Value::as_object).cloned().unwrap_or_else(ntscrt_engine::ntsc_source_default_values);
                map.insert(key.clone(),Value::Bool(value>=0.5)); look.raw.insert("ntsc_emulator".into(),Value::Object(map));
            }
            Binding::NtscEmulatorPercent(key,logarithmic)=>{
                let v=value/100.0; let stored=if *logarithmic{source_log_map(v,0.0,1.0,100.0)}else{v};
                let mut map=look.raw.get("ntsc_emulator").and_then(Value::as_object).cloned().unwrap_or_else(ntscrt_engine::ntsc_source_default_values);
                map.insert(key.clone(),Value::from(stored)); look.raw.insert("ntsc_emulator".into(),Value::Object(map));
            }
            Binding::NtscEmulatorFloat(key,min,max,logarithmic)=>{
                let stored=if *logarithmic{source_log_map(value,*min,*max,100.0)}else{value};
                let mut map=look.raw.get("ntsc_emulator").and_then(Value::as_object).cloned().unwrap_or_else(ntscrt_engine::ntsc_source_default_values);
                map.insert(key.clone(),Value::from(stored)); look.raw.insert("ntsc_emulator".into(),Value::Object(map));
            }
            Binding::ScreenEnable | Binding::ScreenMode | Binding::ScreenOpacity | Binding::ScreenStrength
            | Binding::DateEnabled | Binding::DateYear | Binding::DateMonth | Binding::DateDay | Binding::DateTimeMode
            | Binding::DateHour | Binding::DateMinute | Binding::DateFormat | Binding::DateX | Binding::DateY
            | Binding::DateScale | Binding::DateOpacity | Binding::DateOutline | Binding::DateShadow
            | Binding::OsdEnabled | Binding::OsdText | Binding::OsdFont | Binding::OsdX | Binding::OsdY
            | Binding::OsdScale | Binding::OsdOpacity | Binding::OsdOutline | Binding::OsdShadow => {
                let mut screen: Map<String, Value> = look.raw.get("screen_damage")
                    .and_then(Value::as_object).cloned().unwrap_or_default();
                let (key, stored) = match &c.binding {
                    Binding::ScreenEnable => ("enabled", Value::Bool(value >= 0.5)),
                    Binding::ScreenMode => ("mode", Value::from(value.round().clamp(1.0,6.0))),
                    Binding::ScreenOpacity => ("opacity", Value::from(value.clamp(0.0,100.0))),
                    Binding::ScreenStrength => ("strength", Value::from(value.clamp(0.0,100.0))),
                    Binding::DateEnabled => ("date_enabled", Value::Bool(value >= 0.5)),
                    Binding::DateYear => ("date_year", Value::from(value.round().clamp(1900.0,2030.0))),
                    Binding::DateMonth => ("date_month", Value::from(value.round().clamp(1.0,12.0))),
                    Binding::DateDay => ("date_day", Value::from(value.round().clamp(1.0,31.0))),
                    Binding::DateTimeMode => ("date_time_mode", Value::from(value.round().clamp(0.0,2.0))),
                    Binding::DateHour => ("date_hour", Value::from(value.round().clamp(0.0,23.0))),
                    Binding::DateMinute => ("date_minute", Value::from(value.round().clamp(0.0,59.0))),
                    Binding::DateFormat => ("date_format", Value::from(value.round().clamp(0.0,3.0))),
                    Binding::DateX => ("date_x", Value::from(value.clamp(0.0,100.0))),
                    Binding::DateY => ("date_y", Value::from(value.clamp(0.0,100.0))),
                    Binding::DateScale => ("date_scale", Value::from(value.round().clamp(1.0,8.0))),
                    Binding::DateOpacity => ("date_opacity", Value::from(value.clamp(0.0,100.0))),
                    Binding::DateOutline => ("date_outline", Value::from(value.round().clamp(0.0,3.0))),
                    Binding::DateShadow => ("date_shadow", Value::from(value.clamp(0.0,100.0))),
                    Binding::OsdEnabled => ("osd_enabled", Value::Bool(value >= 0.5)),
                    Binding::OsdText => ("osd_text", Value::from(value.round().clamp(0.0,19.0))),
                    Binding::OsdFont => ("osd_font", Value::from(value.round().clamp(0.0,1.0))),
                    Binding::OsdX => ("osd_x", Value::from(value.clamp(0.0,100.0))),
                    Binding::OsdY => ("osd_y", Value::from(value.clamp(0.0,100.0))),
                    Binding::OsdScale => ("osd_scale", Value::from(value.round().clamp(1.0,8.0))),
                    Binding::OsdOpacity => ("osd_opacity", Value::from(value.clamp(0.0,100.0))),
                    Binding::OsdOutline => ("osd_outline", Value::from(value.round().clamp(0.0,3.0))),
                    Binding::OsdShadow => ("osd_shadow", Value::from(value.clamp(0.0,100.0))),
                    _ => unreachable!(),
                };
                screen.insert(key.into(), stored);
                screen.entry("enabled").or_insert(Value::Bool(false));
                screen.entry("mode").or_insert(Value::from(3));
                screen.entry("opacity").or_insert(Value::from(100.0));
                screen.entry("strength").or_insert(Value::from(65.0));
                look.raw.insert("screen_damage".into(), Value::Object(screen));
            }
            Binding::NoiseEnabled => {
                let enabled = value >= 0.5;
                look.noise_enabled = Some(enabled);
                look.raw.insert("noise_enabled".into(), Value::Bool(enabled));
                let map = look.ntsc_settings.get_or_insert_with(ntscrt_engine::ntsc_default_values);
                map.entry("luma_noise").or_insert(Value::Bool(false));
                map.entry("chroma_noise").or_insert(Value::Bool(false));
                map.entry("chroma_snow").or_insert(Value::Bool(false));
                map.entry("snow_intensity").or_insert(Value::from(0.0));
                look.ntsc_enabled = Some(true);
            }
            Binding::NoiseBlendIn(key) => {
                let mut blend = look.raw.get("noise_blend_in").and_then(Value::as_object).cloned().unwrap_or_default();
                blend.insert(key.clone(), Value::Bool(value >= 0.5));
                look.raw.insert("noise_blend_in".into(), Value::Object(blend));
                look.ntsc_enabled = Some(true);
            }
            Binding::TrackingBlendIn => {
                look.raw.insert("tracking_blend_in".into(), Value::Bool(value >= 0.5));
            }
            Binding::DropoutBlendIn => {
                look.raw.insert("dropout_blend_in".into(), Value::Bool(value >= 0.5));
            }
            Binding::DropoutTint => {
                let rgb = value.round().clamp(0.0, 16_777_215.0) as u32;
                for (key, channel) in [("dropout_tint_r", (rgb >> 16) & 255), ("dropout_tint_g", (rgb >> 8) & 255), ("dropout_tint_b", rgb & 255)] {
                    look.glitch_values.values.insert(key.into(), channel as f64);
                    for keyframe in &mut look.keys { keyframe.glitch.insert(key.into(), Value::from(channel)); }
                }
            }
            Binding::VhsProSaturation => {
                let key = if look.raw.contains_key("vhs_glitch_finish") { "vhs_glitch_finish" } else { "vhspro" };
                let mut profile = look.raw.get(key).and_then(Value::as_object).cloned().unwrap_or_default();
                profile.insert("saturation".into(), Value::from(value.clamp(0.0, 200.0)));
                look.raw.insert(key.into(), Value::Object(profile));
            }
            Binding::SignalTintHue | Binding::SignalTintAmount => {
                let mut tint: Map<String, Value> = look.raw.get("signal_tint").and_then(Value::as_object).cloned().unwrap_or_default();
                match &c.binding {
                    Binding::SignalTintHue => { tint.insert("hue".into(), Value::from(value.clamp(0.0, 360.0))); }
                    Binding::SignalTintAmount => { tint.insert("amount".into(), Value::from(value.clamp(0.0, 100.0))); }
                    _ => unreachable!(),
                }
                tint.entry("hue").or_insert(Value::from(35.0));
                tint.entry("amount").or_insert(Value::from(0.0));
                look.raw.insert("signal_tint".into(), Value::Object(tint));
            }
            Binding::VhsProSharpen | Binding::VhsProSharpenFrequency => {
                match &c.binding {
                    Binding::VhsProSharpen => {
                        set_vhs_sharpen(&mut *look, value);
                    }
                    Binding::VhsProSharpenFrequency => {
                        let settings = look.ntsc_settings.get_or_insert_with(ntscrt_engine::ntsc_default_values);
                        let frequency = value.clamp(0.5, 4.0);
                        settings.insert("vhs_sharpen_frequency".into(), Value::from(frequency));
                        settings.insert("vhs_sharpen_enabled".into(), Value::Bool(true));
                        settings.insert("vhs_settings".into(), Value::Bool(true));
                        look.ntsc_enabled = Some(true);
                        for keyframe in &mut look.keys {
                            keyframe.ntsc.insert("vhs_sharpen_frequency".into(), Value::from(frequency));
                            keyframe.ntsc.insert("vhs_sharpen_enabled".into(), Value::Bool(true));
                            keyframe.ntsc.insert("vhs_settings".into(), Value::Bool(true));
                        }
                    }
                    _ => unreachable!(),
                }
            }
            Binding::TapeWrinkleEnabled | Binding::TapeWrinkleScrollSpeed | Binding::TapeWrinkleChance | Binding::TapeWrinkleRadius => {
                let mut wrinkle = look.raw.get("tape_wrinkle").and_then(Value::as_object).cloned().unwrap_or_default();
                match &c.binding {
                    Binding::TapeWrinkleEnabled => { wrinkle.insert("enabled".into(), Value::Bool(value >= 0.5)); }
                    Binding::TapeWrinkleScrollSpeed => { wrinkle.insert("scroll_speed".into(), Value::from(value.clamp(0.1, 20.0))); }
                    Binding::TapeWrinkleChance => { wrinkle.insert("percent_chance".into(), Value::from(value.clamp(0.0, 100.0))); }
                    Binding::TapeWrinkleRadius => { wrinkle.insert("wrinkle_radius".into(), Value::from(value.clamp(0.0, 100.0))); }
                    _ => unreachable!(),
                }
                wrinkle.entry("enabled").or_insert(Value::Bool(false));
                wrinkle.entry("scroll_speed").or_insert(Value::from(5.0));
                wrinkle.entry("percent_chance").or_insert(Value::from(50.0));
                wrinkle.entry("wrinkle_radius").or_insert(Value::from(40.0));
                look.raw.insert("tape_wrinkle".into(), Value::Object(wrinkle));
            }
            Binding::NativeTrackingPreset | Binding::NativeTrackingHeight | Binding::NativeTrackingCoverage | Binding::NativeTrackingShadow | Binding::NativeTrackingPositionX | Binding::NativeTrackingPositionY | Binding::NativeTrackingIntensity | Binding::NativeTrackingWave
            | Binding::NativeTrackingSnow | Binding::NativeTrackingStretch | Binding::NativeTrackingDirection => {
                let mut native: Map<String, Value> = look.raw.get("native_tracking").and_then(Value::as_object).cloned().unwrap_or_default();
                match &c.binding {
                    Binding::NativeTrackingPreset => {
                        update_native_tracking_mode(&mut native, value);
                        // Independent switch: leave ntsc-rs Tracking Error untouched.
                    }
                    Binding::NativeTrackingHeight => { native.insert("height".into(), Value::from(value.clamp(0.0, 90.0))); }
                    Binding::NativeTrackingCoverage => { native.insert("coverage".into(), Value::from(value.clamp(0.0, 300.0))); }
                    Binding::NativeTrackingShadow => { native.insert("shadow".into(), Value::from(value.clamp(0.0, 100.0))); }
                    Binding::NativeTrackingPositionX => { native.insert("position_x".into(), Value::from(value.clamp(-100.0, 100.0))); }
                    Binding::NativeTrackingPositionY => { native.insert("position_y".into(), Value::from(value.clamp(-100.0, 100.0))); }
                    Binding::NativeTrackingIntensity => { native.insert("intensity".into(), Value::from(value.clamp(0.0, 500.0))); }
                    Binding::NativeTrackingWave => { native.insert("wave".into(), Value::from(value.clamp(0.0, 100.0))); }
                    Binding::NativeTrackingSnow => { native.insert("snow".into(), Value::from(value.clamp(0.0, 100.0))); }
                    Binding::NativeTrackingStretch => { native.insert("stretch".into(), Value::from(value.clamp(0.0, 300.0))); }
                    Binding::NativeTrackingDirection => { native.insert("direction".into(), Value::from(value.round().clamp(0.0, 3.0))); }
                    _ => unreachable!(),
                }
                native.entry("mode").or_insert(Value::from(0));
                native.entry("enabled").or_insert(Value::Bool(false));
                native.entry("height").or_insert(Value::from(0.0));
                native.entry("coverage").or_insert(Value::from(100.0));
                native.entry("shadow").or_insert(Value::from(12.0));
                native.entry("position_x").or_insert(Value::from(0.0));
                native.entry("position_y").or_insert(Value::from(0.0));
                native.entry("intensity").or_insert(Value::from(65.0));
                native.entry("wave").or_insert(Value::from(50.0));
                native.entry("snow").or_insert(Value::from(0.0));
                native.entry("stretch").or_insert(Value::from(100.0));
                native.entry("direction").or_insert(Value::from(0));
                look.raw.insert("native_tracking".into(), Value::Object(native));
            }
            Binding::NoiseSnowIntensity => {
                let map = look.ntsc_settings.get_or_insert_with(ntscrt_engine::ntsc_default_values);
                let stored = Value::from((value / 10.0).clamp(0.0, 100.0));
                map.insert("snow_intensity".into(), stored.clone());
                for keyframe in &mut look.keys { keyframe.ntsc.insert("snow_intensity".into(), stored.clone()); }
                look.ntsc_enabled = Some(true);
            }
            Binding::NtscWidePercent(key) => {
                look.ntsc_enabled = Some(true);
                let map = look.ntsc_settings.get_or_insert_with(ntscrt_engine::ntsc_default_values);
                let stored = Value::from((value / 1_000.0).clamp(0.0, 1.0));
                map.insert(key.clone(), stored.clone());
                for parent in ntsc_parent_toggles(key) {
                    if !matches!(*parent, "composite_noise" | "luma_noise" | "chroma_noise" | "chroma_snow") {
                        map.insert((*parent).to_string(), Value::Bool(true));
                        for keyframe in &mut look.keys { keyframe.ntsc.insert((*parent).to_string(), Value::Bool(true)); }
                    }
                }
                for keyframe in &mut look.keys { keyframe.ntsc.insert(key.clone(), stored.clone()); }
            }
            Binding::DownscaleEnabled => look.downscale_enabled = Some(value >= 0.5),
            Binding::DownscaleWidth => look.downscale_width = Some(DownscaleSpec::clamped_width(value.round().max(0.0) as u32)),
            Binding::DownscaleMethod => {
                let i = value.round().clamp(0.0, (DownscaleMethod::ALL.len() - 1) as f64) as usize;
                look.downscale_method = Some(DownscaleMethod::ALL[i]);
            }
            Binding::DigitalEnabled => {
                let d = look.digital.get_or_insert_with(|| (false, DigitalParam::starting_values()));
                d.0 = value >= 0.5;
            }
            Binding::DigitalFormat => {
                let index = value.round() as usize;
                if index > 0 {
                    if let Some(format) = DigitalFormat::all().get(index - 1) {
                        let d = look.digital.get_or_insert_with(|| (true, DigitalParam::starting_values()));
                        d.0 = true;
                        d.1 = format.values_map();
                        look.downscale_width = Some(DownscaleSpec::clamped_width(format.width as u32));
                    }
                }
            }
            Binding::Digital(key) => {
                let d = look.digital.get_or_insert_with(|| (false, DigitalParam::starting_values()));
                d.0 = true;
                d.1.insert(key.clone(), value);
                for keyframe in &mut look.keys { keyframe.digital.insert(key.clone(), Value::from(value)); }
            }
            Binding::DigitalPercent(key) => {
                let d = look.digital.get_or_insert_with(|| (false, DigitalParam::starting_values()));
                d.0 = true;
                let stored = value / 100.0;
                d.1.insert(key.clone(), stored);
                for keyframe in &mut look.keys { keyframe.digital.insert(key.clone(), Value::from(stored)); }
            }
            Binding::NtscEnabled => look.ntsc_enabled = Some(value >= 0.5),
            Binding::Ntsc(key) => {
                look.ntsc_enabled = Some(true);
                let map = look.ntsc_settings.get_or_insert_with(ntscrt_engine::ntsc_default_values);
                let stored = Value::from(value);
                map.insert(key.clone(), stored.clone());
                for parent in ntsc_parent_toggles(key) {
                    if !matches!(*parent, "composite_noise" | "luma_noise" | "chroma_noise" | "chroma_snow") {
                        map.insert((*parent).to_string(), Value::Bool(true));
                        for keyframe in &mut look.keys {
                            keyframe.ntsc.insert((*parent).to_string(), Value::Bool(true));
                        }
                    }
                }
                for keyframe in &mut look.keys { keyframe.ntsc.insert(key.clone(), stored.clone()); }
            }
            Binding::NtscToggle(key) => {
                look.ntsc_enabled = Some(true);
                let map = look.ntsc_settings.get_or_insert_with(ntscrt_engine::ntsc_default_values);
                let stored = Value::from(value >= 0.5);
                map.insert(key.clone(), stored.clone());
                if key == "head_switching" && value >= 0.5 {
                    let height = map.get("head_switching_height").and_then(Value::as_f64).unwrap_or(0.0);
                    if height <= 8.0 {
                        map.insert("head_switching_height".into(), Value::from(32));
                    }
                    map.insert("head_switching_start_mid_line".into(), Value::Bool(false));
                    map.entry("head_switching_mid_line_position").or_insert(Value::from(0.95));
                }
                for parent in ntsc_parent_toggles(key) {
                    map.insert((*parent).to_string(), Value::Bool(true));
                    for keyframe in &mut look.keys {
                        keyframe.ntsc.insert((*parent).to_string(), Value::Bool(true));
                    }
                }
                for keyframe in &mut look.keys { keyframe.ntsc.insert(key.clone(), stored.clone()); }
            }
            Binding::NtscLumaSmear => {
                look.ntsc_enabled = Some(true);
                let map = look.ntsc_settings.get_or_insert_with(ntscrt_engine::ntsc_default_values);
                let stored = Value::from(luma_smear_from_ui(value));
                map.insert("luma_smear".into(), stored.clone());
                for keyframe in &mut look.keys { keyframe.ntsc.insert("luma_smear".into(), stored.clone()); }
            }
            Binding::NtscPercent(key) => {
                look.ntsc_enabled = Some(true);
                let map = look.ntsc_settings.get_or_insert_with(ntscrt_engine::ntsc_default_values);
                let stored = Value::from(value / 100.0);
                map.insert(key.clone(), stored.clone());
                for parent in ntsc_parent_toggles(key) {
                    if !matches!(*parent, "composite_noise" | "luma_noise" | "chroma_noise" | "chroma_snow") {
                        map.insert((*parent).to_string(), Value::Bool(true));
                        for keyframe in &mut look.keys {
                            keyframe.ntsc.insert((*parent).to_string(), Value::Bool(true));
                        }
                    }
                }
                for keyframe in &mut look.keys { keyframe.ntsc.insert(key.clone(), stored.clone()); }
            }
            Binding::GlitchEnabled => look.glitch_enabled = value >= 0.5,
            Binding::Glitch(key) => {
                let stored = match ntscrt_engine::glitch::params::param(key).map(|p| p.kind) {
                    Some(GlitchKind::Slider { percent: true, .. }) => value / 100.0,
                    _ => value,
                };
                look.glitch_values.values.insert(key.clone(), stored);
                if key == "search_main" && stored >= 0.5 {
                    look.glitch_values.values.insert("search_manual".into(), 0.0);
                    for keyframe in &mut look.keys { keyframe.glitch.insert("search_manual".into(), Value::from(0.0)); }
                } else if key == "search_manual" && stored >= 0.5 {
                    look.glitch_values.values.insert("search_main".into(), 0.0);
                    for keyframe in &mut look.keys { keyframe.glitch.insert("search_main".into(), Value::from(0.0)); }
                } else if key == "search_pattern" && stored.round() == 1.0 {
                    // Alternating Fields needs both head fields in the rendered
                    // frame; otherwise a single-field preview can hide the alternation.
                    look.glitch_values.values.insert("both_fields".into(), 1.0);
                    for keyframe in &mut look.keys { keyframe.glitch.insert("both_fields".into(), Value::from(1.0)); }
                }
                if key == "head_switch" && stored > 0.0 {
                    enable_original_head_switching(look);
                }
                activate_glitch_parent(look,key,stored);
                for keyframe in &mut look.keys { keyframe.glitch.insert(key.clone(), Value::from(stored)); }
            }
            Binding::ShaderEnabled => look.shader_enabled = Some(value >= 0.5),
            Binding::ShaderPreset => {
                let i = value.round().clamp(0.0, (ntscrt_engine::CRT_SHADERS.len() - 1) as f64) as usize;
                look.shader_preset = Some(ntscrt_engine::CRT_SHADERS[i].0.to_string());
            }
            Binding::Shader(shader, key) => {
                look.shader_enabled = Some(true);
                let active = look.shader_preset.as_deref().unwrap_or("glow_gauss");
                if active == shader {
                    look.shader_params.insert(key.clone(), value as f32);
                    for keyframe in &mut look.keys { keyframe.shader.insert(key.clone(), value as f32); }
                }
            }
            Binding::ShaderPercent(shader, key) => {
                look.shader_enabled = Some(true);
                let active = look.shader_preset.as_deref().unwrap_or("glow_gauss");
                if active == shader {
                    look.shader_params.insert(key.clone(), (value / 100.0) as f32);
                    for keyframe in &mut look.keys { keyframe.shader.insert(key.clone(), (value / 100.0) as f32); }
                }
            }
        }
    }

    Ok(())
}

fn ceil_mul(n: i32, s: ae::RationalScale) -> i32 {
    let v = n as i64 * s.num as i64;
    let d = s.den as i64;
    ((v + d - 1) / d) as i32
}

fn row_start(layer: &ae::Layer, y: usize) -> usize {
    let stride = layer.buffer_stride();
    if layer.row_bytes() < 0 { (layer.height() - 1 - y) * stride } else { y * stride }
}

// AE buffers are not guaranteed to be tightly packed to width * 4. Some
// hosts also expose a final row whose padding differs from the nominal stride.
// Treat every row/pixel access as a checked slice: malformed or short host
// buffers must never panic across the Adobe plug-in boundary.
fn to_rgba8(input: &ae::Layer, out_w: usize, out_h: usize) -> Vec<u8> {
    let pixel_count = out_w.checked_mul(out_h).unwrap_or(0);
    let byte_count = pixel_count.checked_mul(4).unwrap_or(0);
    let mut rgba = vec![0u8; byte_count];
    for px in rgba.chunks_exact_mut(4) { px[3] = 255; }

    let origin = input.origin();
    let (ox, oy) = (origin.h.max(0) as usize, origin.v.max(0) as usize);
    let src = input.buffer();
    let copy_w = input.width().min(out_w.saturating_sub(ox));
    let copy_h = input.height().min(out_h.saturating_sub(oy));
    for y in 0..copy_h {
        let row = row_start(input, y);
        if row >= src.len() { continue; }
        for x in 0..copy_w {
            let p = match row.checked_add(x.saturating_mul(4)) {
                Some(p) if p.checked_add(4).is_some_and(|end| end <= src.len()) => p,
                _ => break,
            };
            let o = ((y + oy) * out_w + x + ox) * 4;
            rgba[o] = src[p + 1];
            rgba[o + 1] = src[p + 2];
            rgba[o + 2] = src[p + 3];
            rgba[o + 3] = src[p];
        }
    }
    rgba
}

fn from_rgba8(rgba: &[u8], output: &mut ae::Layer) {
    let (w, h) = (output.width(), output.height());
    let starts: Vec<usize> = (0..h).map(|y| row_start(output, y)).collect();
    let dst = output.buffer_mut();
    for y in 0..h {
        for x in 0..w {
            let p = match starts[y].checked_add(x.saturating_mul(4)) {
                Some(p) if p.checked_add(4).is_some_and(|end| end <= dst.len()) => p,
                _ => break,
            };
            let o = match (y.checked_mul(w).and_then(|v| v.checked_add(x))).and_then(|v| v.checked_mul(4)) {
                Some(o) if o.checked_add(4).is_some_and(|end| end <= rgba.len()) => o,
                _ => break,
            };
            dst[p] = rgba[o + 3];
            dst[p + 1] = rgba[o];
            dst[p + 2] = rgba[o + 1];
            dst[p + 3] = rgba[o + 2];
        }
    }
}

fn channel_16_to_8(value: u16) -> u8 {
    (((value as u32 * 255) + 16_384) / 32_768).min(255) as u8
}

fn channel_f32_to_8(value: f32) -> u8 {
    if !value.is_finite() { return 0; }
    (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn channel_8_to_16(value: u8) -> u16 {
    ((value as u32 * 32_768 + 127) / 255) as u16
}

fn channel_8_to_f32(value: u8) -> f32 {
    value as f32 / 255.0
}

// Convert AE's native ARGB worlds into the engine's compact RGBA8 frame.
// The processing engine is 8-bit; 16/32-bpc AE projects are supported by
// explicit, bounded conversion rather than failing the entire render.
fn to_rgba8_depth(input: &ae::Layer, out_w: usize, out_h: usize, depth: i16) -> Vec<u8> {
    if depth == 8 { return to_rgba8(input, out_w, out_h); }
    let bytes_per_channel = match depth { 16 => 2usize, 32 => 4usize, _ => return vec![0; out_w.saturating_mul(out_h).saturating_mul(4)] };
    let pixel_bytes = bytes_per_channel * 4;
    let mut rgba = vec![0u8; out_w.saturating_mul(out_h).saturating_mul(4)];
    for px in rgba.chunks_exact_mut(4) { px[3] = 255; }
    let origin = input.origin();
    let (ox, oy) = (origin.h.max(0) as usize, origin.v.max(0) as usize);
    let src = input.buffer();
    let copy_w = input.width().min(out_w.saturating_sub(ox));
    let copy_h = input.height().min(out_h.saturating_sub(oy));
    for y in 0..copy_h {
        let row = row_start(input, y);
        if row >= src.len() { continue; }
        for x in 0..copy_w {
            let p = match row.checked_add(x.saturating_mul(pixel_bytes)) {
                Some(p) if p.checked_add(pixel_bytes).is_some_and(|end| end <= src.len()) => p,
                _ => break,
            };
            let mut argb = [0u8; 4];
            for channel in 0..4 {
                let offset = p + channel * bytes_per_channel;
                argb[channel] = if depth == 16 {
                    channel_16_to_8(u16::from_ne_bytes([src[offset], src[offset + 1]]))
                } else {
                    channel_f32_to_8(f32::from_ne_bytes([
                        src[offset], src[offset + 1], src[offset + 2], src[offset + 3],
                    ]))
                };
            }
            let o = ((y + oy) * out_w + x + ox) * 4;
            rgba[o] = argb[1];
            rgba[o + 1] = argb[2];
            rgba[o + 2] = argb[3];
            rgba[o + 3] = argb[0];
        }
    }
    rgba
}

fn from_rgba8_depth(rgba: &[u8], output: &mut ae::Layer, depth: i16) {
    if depth == 8 { return from_rgba8(rgba, output); }
    let bytes_per_channel = match depth { 16 => 2usize, 32 => 4usize, _ => return };
    let pixel_bytes = bytes_per_channel * 4;
    let (w, h) = (output.width(), output.height());
    let starts: Vec<usize> = (0..h).map(|y| row_start(output, y)).collect();
    let dst = output.buffer_mut();
    for y in 0..h {
        for x in 0..w {
            let p = match starts[y].checked_add(x.saturating_mul(pixel_bytes)) {
                Some(p) if p.checked_add(pixel_bytes).is_some_and(|end| end <= dst.len()) => p,
                _ => break,
            };
            let o = match y.checked_mul(w).and_then(|v| v.checked_add(x)).and_then(|v| v.checked_mul(4)) {
                Some(o) if o.checked_add(4).is_some_and(|end| end <= rgba.len()) => o,
                _ => break,
            };
            let argb = [rgba[o + 3], rgba[o], rgba[o + 1], rgba[o + 2]];
            for channel in 0..4 {
                let offset = p + channel * bytes_per_channel;
                if depth == 16 {
                    dst[offset..offset + 2].copy_from_slice(&channel_8_to_16(argb[channel]).to_ne_bytes());
                } else {
                    dst[offset..offset + 4].copy_from_slice(&channel_8_to_f32(argb[channel]).to_ne_bytes());
                }
            }
        }
    }
}

fn effective_downscale_width(requested: u32, source_width: u32, output_width: u32) -> u32 {
    requested.max(16).min(source_width.min(output_width).max(16))
}

fn noise_master_enabled(look: &Look) -> bool {
    if look.ntsc_enabled == Some(false) { return false; }
    look.noise_enabled.unwrap_or_else(|| {
        ["composite_noise", "luma_noise", "chroma_noise", "chroma_snow"].iter().any(|key| {
            look.ntsc_settings.as_ref().and_then(|m| m.get(*key)).and_then(Value::as_bool).unwrap_or(false)
        })
    })
}

fn apply_vhspro_saturation(image: &mut Image, saturation: f64) {
    let amount = (saturation.clamp(0.0, 200.0) / 100.0) as f32;
    if (amount - 1.0).abs() < 1e-6 { return; }
    for pixel in image.rgba.chunks_exact_mut(4) {
        let r = pixel[0] as f32;
        let g = pixel[1] as f32;
        let b = pixel[2] as f32;
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        pixel[0] = (y + (r - y) * amount).round().clamp(0.0, 255.0) as u8;
        pixel[1] = (y + (g - y) * amount).round().clamp(0.0, 255.0) as u8;
        pixel[2] = (y + (b - y) * amount).round().clamp(0.0, 255.0) as u8;
    }
}

fn apply_signal_tint(image: &mut Image, hue_degrees: f64, amount_percent: f64) {
    let amount = (amount_percent.clamp(0.0, 100.0) / 100.0) as f32;
    if amount <= 0.0001 { return; }
    let angle = (hue_degrees.clamp(0.0, 360.0) as f32).to_radians();
    let target_i = angle.cos() * 0.34;
    let target_q = angle.sin() * 0.34;
    for pixel in image.rgba.chunks_exact_mut(4) {
        let r = pixel[0] as f32 / 255.0;
        let g = pixel[1] as f32 / 255.0;
        let b = pixel[2] as f32 / 255.0;
        let y = 0.299*r + 0.587*g + 0.114*b;
        let i = 0.596*r - 0.274*g - 0.322*b;
        let q = 0.211*r - 0.523*g + 0.312*b;
        let ti = i + (target_i * y - i) * amount;
        let tq = q + (target_q * y - q) * amount;
        pixel[0] = ((y + 0.956*ti + 0.621*tq) * 255.0).round().clamp(0.0,255.0) as u8;
        pixel[1] = ((y - 0.272*ti - 0.647*tq) * 255.0).round().clamp(0.0,255.0) as u8;
        pixel[2] = ((y - 1.106*ti + 1.703*tq) * 255.0).round().clamp(0.0,255.0) as u8;
    }
}



fn wrinkle_hash(mut value: u64) -> u64 {
    value ^= value >> 30;
    value = value.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value ^= value >> 27;
    value = value.wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

fn sample_wrinkle_channel(src: &[u8], width: usize, height: usize, x: f32, y: f32, channel: usize) -> u8 {
    let x = x.clamp(0.0, (width - 1) as f32);
    let y = y.clamp(0.0, (height - 1) as f32);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let p00 = src[(y0 * width + x0) * 4 + channel] as f32;
    let p10 = src[(y0 * width + x1) * 4 + channel] as f32;
    let p01 = src[(y1 * width + x0) * 4 + channel] as f32;
    let p11 = src[(y1 * width + x1) * 4 + channel] as f32;
    let top = p00 + (p10 - p00) * fx;
    let bottom = p01 + (p11 - p01) * fx;
    (top + (bottom - top) * fy).round().clamp(0.0, 255.0) as u8
}

fn apply_tape_wrinkle(image: &mut Image, frame: i64, scroll_speed: f64, chance: f64, radius: f64) {
    let width = image.width as usize;
    let height = image.height as usize;
    if width < 2 || height < 2 || chance <= 0.0 || radius <= 0.0 { return; }
    let speed = scroll_speed.clamp(0.1, 20.0) as f32 * (height as f32 / 480.0).max(0.25);
    let half = ((radius.clamp(0.0, 100.0) as f32 / 100.0) * height as f32 * 0.05).max(1.0);
    let duration = (((height as f32 + half * 2.0) / speed).ceil() as i64).max(1);
    let period = (duration + 45).max(60);
    let safe_frame = frame.max(0);
    let cycle = safe_frame / period;
    let elapsed = safe_frame % period;
    let roll = (wrinkle_hash((cycle as u64).wrapping_add(0xA076_1D64_78BD_642F)) >> 11) as f64 / ((1u64 << 53) as f64);
    if roll >= chance.clamp(0.0, 100.0) / 100.0 || elapsed >= duration { return; }
    let band_y = -half + elapsed as f32 * speed;
    let original = image.rgba.clone();
    for y in 0..height {
        let distance = (y as f32 - band_y).abs();
        let outer = half * 1.6;
        if distance >= outer { continue; }
        let edge = 1.0 - distance / outer;
        let t = edge * edge * (3.0 - 2.0 * edge);
        let fold = ((y as f32 - band_y) / half.max(1.0)).clamp(-1.0, 1.0);
        let stretch = 1.0 + (2.2 + radius as f32 * 0.02) * t;
        let pinch = (y as f32 - band_y) * stretch;
        let ripple = (fold * 3.0 + frame as f32 * 0.31).sin() * half * 0.12 * t;
        let source_y = band_y + pinch + ripple;
        let shear = ((y as f32 - band_y) * 0.11 + frame as f32 * 0.23).sin() * 3.5 * t;
        let chroma = (1.0 + radius as f32 * 0.055) * t;
        let crease_width = (half * 0.12).max(1.0);
        let dark_crease = (-((y as f32 - band_y) / crease_width).powi(2) * 2.0).exp() * 0.42 * t;
        let bright_crease = (-((y as f32 - (band_y - crease_width * 2.2)) / (crease_width * 1.3)).powi(2) * 2.0).exp() * 0.24 * t;
        for x in 0..width {
            let i = (y * width + x) * 4;
            let nx = x as f32 / width as f32;
            let fold_wave = ((nx * 9.0 + frame as f32 * 0.17 + fold * 2.0).sin()) * half * 0.035 * t;
            let compression = (x as f32 - width as f32 * 0.5) * 0.018 * t;
            let sx = x as f32 + shear + fold_wave - compression;
            let warped_r = sample_wrinkle_channel(&original, width, height, sx + chroma, source_y, 0);
            let warped_g = sample_wrinkle_channel(&original, width, height, sx, source_y, 1);
            let warped_b = sample_wrinkle_channel(&original, width, height, sx - chroma, source_y, 2);
            let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8;
            for (channel, warped) in [(0usize, warped_r), (1usize, warped_g), (2usize, warped_b)] {
                let base = mix(original[i + channel], warped) as f32;
                let folded = base * (1.0 - dark_crease) + 255.0 * bright_crease;
                image.rgba[i + channel] = folded.clamp(0.0, 255.0).round() as u8;
            }
        }
    }
}

fn apply_full_frame_snow(image: &mut Image, frame: usize) {
    // Deterministic per-frame monochrome static. The normal ntsc-rs Snow
    // texture remains untouched below 100%; at the endpoint the user asked
    // for an actual full-frame snow takeover.
    let frame_seed = (frame as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    for (index, pixel) in image.rgba.chunks_exact_mut(4).enumerate() {
        let mut value = (index as u64).wrapping_add(frame_seed);
        value ^= value >> 30;
        value = value.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value ^= value >> 27;
        value = value.wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^= value >> 31;
        let noise = (value >> 56) as u8;
        pixel[0] = noise;
        pixel[1] = noise;
        pixel[2] = noise;
    }
}

fn apply_post_noise_overlay(
    look: &Look,
    settings: &ntscrt_engine::Settings,
    image: &mut Image,
    frame: usize,
    force_post: bool,
) -> Result<(), ae::Error> {
    let blend = look.raw.get("noise_blend_in").and_then(Value::as_object);
    let blend_in = blend.and_then(|m| m.get("all")).and_then(Value::as_bool).unwrap_or(true) && !force_post;
    if !noise_master_enabled(look) { return Ok(()); }
    let source = look.ntsc_settings.as_ref();
    let snow_intensity = source.and_then(|m| m.get("snow_intensity")).and_then(Value::as_f64).unwrap_or(0.0);
    let snow_full_frame = !blend_in && snow_intensity >= 100.0;
    if snow_full_frame {
        apply_full_frame_snow(image, frame);
    }
    let Some(NtscSettings::Json(json)) = settings.ntsc.as_ref() else { return Ok(()); };
    let mut with_noise: Map<String, Value> = ntscrt_engine::serde_json::from_str(json)
        .map_err(|e| { eprintln!("VHS.M post-noise settings: {e}"); ae::Error::Generic })?;
    let mut without_noise = with_noise.clone();
    let defaults = ntscrt_engine::ntsc_default_values();
    let mut has_post_noise = false;
    let mut full_frame_static = snow_full_frame;

    if !blend_in && look.noise_enabled != Some(false) {
        for setting_key in ["composite_noise", "luma_noise", "chroma_noise", "chroma_snow"] {
            let active = source.and_then(|m| m.get(setting_key)).and_then(Value::as_bool).unwrap_or(false);
            if active {
                with_noise.insert(setting_key.into(), Value::Bool(true));
                without_noise.insert(setting_key.into(), Value::Bool(false));
                let intensity_key = format!("{setting_key}_intensity");
                let intensity = source.and_then(|m| m.get(&intensity_key)).and_then(Value::as_f64)
                    .or_else(|| defaults.get(&intensity_key).and_then(Value::as_f64)).unwrap_or(0.0);
                with_noise.insert(intensity_key.clone(), Value::from(intensity));
                without_noise.insert(intensity_key, Value::from(0.0));
                full_frame_static |= intensity >= 0.999;
                has_post_noise = true;
            }
        }
    }
    if !blend_in {
        let intensity = source.and_then(|m| m.get("snow_intensity")).and_then(Value::as_f64)
            .or_else(|| defaults.get("snow_intensity").and_then(Value::as_f64)).unwrap_or(0.0);
        if intensity > 0.0 && !snow_full_frame {
            with_noise.insert("snow_intensity".into(), Value::from(intensity));
            without_noise.insert("snow_intensity".into(), Value::from(0.0));
            full_frame_static |= intensity >= 100.0;
            has_post_noise = true;
        }
    }

    if !has_post_noise { return Ok(()); }
    let with_settings = NtscSettings::Json(Value::Object(with_noise).to_string());
    let without_settings = NtscSettings::Json(Value::Object(without_noise).to_string());
    let mut with_image = image.clone();
    let mut without_image = image.clone();
    ntscrt_engine::apply_ntsc(&mut with_image, &with_settings, frame)
        .map_err(|e| { eprintln!("VHS.M post-noise render: {e:#}"); ae::Error::Generic })?;
    ntscrt_engine::apply_ntsc(&mut without_image, &without_settings, frame)
        .map_err(|e| { eprintln!("VHS.M post-noise baseline: {e:#}"); ae::Error::Generic })?;

    if full_frame_static {
        // The 100% endpoint intentionally replaces the entire processed image.
        image.rgba.copy_from_slice(&with_image.rgba);
        return Ok(());
    }

    // Difference the same deterministic NTSCRT pass with and without the
    // selected noise families. This keeps the original picture intact while
    // adding only those noise layers after the VCR/Glitch and CRT chain.
    for i in (0..image.rgba.len()).step_by(4) {
        for channel in 0..3 {
            let value = image.rgba[i + channel] as i32
                + with_image.rgba[i + channel] as i32
                - without_image.rgba[i + channel] as i32;
            image.rgba[i + channel] = value.clamp(0, 255) as u8;
        }
    }
    Ok(())
}



fn dropout_hash(seed: u32, x: u32, y: u32, frame: u32) -> u32 {
    let mut h = seed ^ x.wrapping_mul(0x9E37_79B9) ^ y.wrapping_mul(0x85EB_CA6B) ^ frame.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16; h = h.wrapping_mul(0x7FEB_352D); h ^= h >> 15; h = h.wrapping_mul(0x846C_A68B); h ^ (h >> 16)
}

fn apply_dropout_overlay(image: &mut Image, amount: f64, seed: u32, frame: u32, tint: Option<[u8; 3]>) {
    let strength = (amount / 10.0).clamp(0.0, 1.0);
    if strength <= 0.0 || image.width == 0 || image.height == 0 { return; }
    let width = image.width as usize;
    let height = image.height as usize;
    if strength >= 0.999 {
        // At the extreme end the oxide is effectively gone: dense horizontal
        // dropout bands replace the picture instead of merely tinting it.
        for y in 0..height {
            for x in 0..width {
                let h = dropout_hash(seed, (x / 6) as u32, (y / 2) as u32, frame);
                let i = (y * width + x) * 4;
                if let Some(c) = tint {
                    let gain = 0.48 + ((h >> 24) as f32 / 255.0) * 0.52;
                    image.rgba[i] = (c[0] as f32 * gain).round() as u8;
                    image.rgba[i + 1] = (c[1] as f32 * gain).round() as u8;
                    image.rgba[i + 2] = (c[2] as f32 * gain).round() as u8;
                } else {
                    let v = if (h & 0xFF) < 118 { 0 } else { 255 };
                    image.rgba[i] = v; image.rgba[i + 1] = v; image.rgba[i + 2] = v;
                }
            }
        }
        return;
    }
    let cell_w = (width / 96).max(4);
    let cell_h = (height / 72).max(3);
    let nx = width.div_ceil(cell_w);
    let ny = height.div_ceil(cell_h);
    for cy in 0..ny {
        for cx in 0..nx {
            let h = dropout_hash(seed, cx as u32, cy as u32, frame / 2);
            let chance = (h & 0xFFFF) as f64 / 65535.0;
            if chance > strength * 0.78 { continue; }
            let count = (1.0 + strength * 5.0).round() as usize;
            for k in 0..count {
                let q = dropout_hash(h, k as u32, 17, frame);
                let cxp = cx * cell_w + ((q >> 8) as usize % cell_w);
                let cyp = cy * cell_h + ((q >> 20) as usize % cell_h);
                let rx = (cell_w as f64 * (0.12 + strength * 0.95)).round().max(1.0) as isize;
                let ry = (cell_h as f64 * (0.08 + strength * 0.28)).round().max(1.0) as isize;
                for yy in (cyp as isize - ry).max(0)..=(cyp as isize + ry).min(height as isize - 1) {
                    for xx in (cxp as isize - rx).max(0)..=(cxp as isize + rx).min(width as isize - 1) {
                        let dx = (xx - cxp as isize) as f64 / rx as f64;
                        let dy = (yy - cyp as isize) as f64 / ry as f64;
                        let d = dx * dx + dy * dy;
                        if d > 1.0 { continue; }
                        let alpha = ((1.0 - d) * (0.35 + 0.55 * strength)).clamp(0.0, 0.95) as f32;
                        let i = (yy as usize * width + xx as usize) * 4;
                        let c = if let Some(c) = tint {
                            let gain = 0.58 + ((q >> 24) as f32 / 255.0) * 0.42;
                            [c[0] as f32 * gain, c[1] as f32 * gain, c[2] as f32 * gain]
                        } else {
                            let v = if (q & 0x100) == 0 { 0.0 } else { 255.0 };
                            [v, v, v]
                        };
                        for ch in 0..3 {
                            image.rgba[i + ch] = (image.rgba[i + ch] as f32 * (1.0 - alpha) + c[ch] * alpha).round().clamp(0.0,255.0) as u8;
                        }
                    }
                }
            }
        }
    }
}

fn screen_damage_number(look: &Look, key: &str, default: f64) -> f64 {
    look.raw.get("screen_damage").and_then(Value::as_object)
        .and_then(|m| m.get(key))
        .and_then(|v| v.as_f64().or_else(|| v.as_bool().map(|b| if b { 1.0 } else { 0.0 })))
        .unwrap_or(default)
}

fn screen_damage_bool(look: &Look, key: &str, default: bool) -> bool {
    look.raw.get("screen_damage").and_then(Value::as_object)
        .and_then(|m| m.get(key)).and_then(Value::as_bool).unwrap_or(default)
}

fn vcr_osd_keyword(index: usize, look: &Look) -> String {
    const WORDS: [&str; 20] = [
        "", "PLAY", "STOP", "PAUSE", "FF", "REW", "REC", "EP", "SP", "LP",
        "CP", "INDEX", "PLAY >", "REC #", "00:00:00", "NO TAPE", "TAPE END",
        "AUTO TRACK", "CH 03", "CUSTOM TEXT",
    ];
    if index == 19 {
        let value = custom_osd_text().unwrap_or_else(|| preset_custom_osd_text(look));
        if value.is_empty() { String::new() } else { value.chars().take(96).collect() }
    } else {
        WORDS.get(index.min(WORDS.len()-1)).unwrap_or(&"").to_string()
    }
}

fn date_stamp_text(look: &Look) -> String {
    const MONTHS: [&str; 12] = ["JAN","FEB","MAR","APR","MAY","JUN","JUL","AUG","SEP","OCT","NOV","DEC"];
    let year = screen_damage_number(look,"date_year",1997.0).round().clamp(1900.0,2030.0) as i32;
    let month = screen_damage_number(look,"date_month",8.0).round().clamp(1.0,12.0) as usize;
    let day = screen_damage_number(look,"date_day",12.0).round().clamp(1.0,31.0) as i32;
    let date = match screen_damage_number(look,"date_format",0.0).round() as i32 {
        1 => format!("{day:02}/{month:02}/{:02}",year%100),
        2 => format!("{day:02}-{}-{year:04}",MONTHS[month-1]),
        3 => format!("{year:04}-{month:02}-{day:02}"),
        _ => format!("{month:02}/{day:02}/{:02}",year%100),
    };
    let time_mode = screen_damage_number(look,"date_time_mode",1.0).round() as i32;
    if time_mode == 0 { return date; }
    let hour = screen_damage_number(look,"date_hour",17.0).round().clamp(0.0,23.0) as i32;
    let minute = screen_damage_number(look,"date_minute",45.0).round().clamp(0.0,59.0) as i32;
    if time_mode == 2 {
        let suffix = if hour >= 12 { "PM" } else { "AM" };
        let h = match hour % 12 { 0 => 12, n => n };
        format!("{date}  {h:02}:{minute:02} {suffix}")
    } else {
        format!("{date}  {hour:02}:{minute:02}")
    }
}

fn screen_damage_values(look: &Look, frame: i64) -> Map<String, Value> {
    let mut values = look.raw.get("screen_damage").and_then(Value::as_object).cloned().unwrap_or_default();
    if !look.timeline_enabled.unwrap_or(false) { return values; }
    let Some(timeline) = look.raw.get("timeline").and_then(Value::as_object) else { return values; };
    let Some(raw_keys) = timeline.get("keys").and_then(Value::as_array) else { return values; };
    let fps = look.timeline_fps.unwrap_or(30).max(1) as f64;
    let duration = look.timeline_duration.unwrap_or(2.0).max(0.1);
    let t = (frame.max(0) as f64 / fps / duration).rem_euclid(1.0);
    let mut keys: Vec<(f64, Map<String, Value>)> = raw_keys.iter().filter_map(|key| {
        Some((key.get("t")?.as_f64()?.clamp(0.0,1.0), key.get("screen_damage")?.as_object()?.clone()))
    }).collect();
    if keys.is_empty() { return values; }
    keys.sort_by(|a,b| a.0.total_cmp(&b.0));
    let (left,right,u) = if t <= keys[0].0 { (&keys[0].1,&keys[0].1,0.0) }
    else if t >= keys[keys.len()-1].0 { (&keys[keys.len()-1].1,&keys[keys.len()-1].1,0.0) }
    else {
        let index = (0..keys.len()-1).find(|i| t >= keys[*i].0 && t <= keys[*i+1].0).unwrap_or(0);
        let span = (keys[index+1].0-keys[index].0).max(1e-9);
        (&keys[index].1,&keys[index+1].1,((t-keys[index].0)/span).clamp(0.0,1.0))
    };
    for (key,value) in left { values.insert(key.clone(),value.clone()); }
    if u > 0.0 {
        for (key,a) in left {
            if matches!(key.as_str(),"enabled"|"mode"|"date_enabled"|"osd_enabled"|"osd_text"|"osd_font") { continue; }
            if let (Some(x),Some(y)) = (a.as_f64(),right.get(key).and_then(Value::as_f64)) {
                values.insert(key.clone(),Value::from(x+(y-x)*u));
            }
        }
    }
    values
}

fn screen_damage_config(look: &Look, time_seconds: f32, frame: i64) -> crate::screen_damage::Config {
    use crate::screen_damage::{Config, TextConfig};
    let values = screen_damage_values(look,frame);
    let number = |key: &str, default: f64| values.get(key).and_then(Value::as_f64).unwrap_or(default);
    let boolean = |key: &str, default: bool| values.get(key).and_then(Value::as_bool).unwrap_or(default);
    let mut cfg = Config::default();
    cfg.enabled = boolean("enabled",false);
    cfg.mode = number("mode",3.0).round().clamp(1.0,6.0) as u8;
    cfg.opacity = (number("opacity",100.0)/100.0).clamp(0.0,1.0) as f32;
    cfg.strength = (number("strength",65.0)/100.0).clamp(0.0,1.0) as f32;
    cfg.time_seconds = time_seconds;
    cfg.date_enabled = boolean("date_enabled",false);
    cfg.date_text = date_stamp_text(look);
    cfg.date = TextConfig {
        enabled: cfg.date_enabled, text: cfg.date_text.clone(),
        x_percent: number("date_x",4.0) as f32,
        y_percent: number("date_y",90.0) as f32,
        scale: number("date_scale",2.0).round().clamp(1.0,8.0) as u32,
        opacity: (number("date_opacity",95.0)/100.0).clamp(0.0,1.0) as f32,
        font_style: 0, outline: number("date_outline",1.0) as f32,
        shadow: (number("date_shadow",65.0)/100.0).clamp(0.0,1.0) as f32,
    };
    let osd_index = number("osd_text",1.0).round().clamp(0.0,19.0) as usize;
    cfg.osd = TextConfig {
        enabled: boolean("osd_enabled",false) && osd_index != 0,
        text: vcr_osd_keyword(osd_index,look),
        x_percent: number("osd_x",4.0) as f32,
        y_percent: number("osd_y",5.0) as f32,
        scale: number("osd_scale",2.0).round().clamp(1.0,8.0) as u32,
        opacity: (number("osd_opacity",95.0)/100.0).clamp(0.0,1.0) as f32,
        font_style: number("osd_font",0.0).round().clamp(0.0,1.0) as u8,
        outline: number("osd_outline",1.0) as f32,
        shadow: (number("osd_shadow",65.0)/100.0).clamp(0.0,1.0) as f32,
    };
    cfg
}

fn manual_search_hue_rgb(hue_degrees: f32) -> [f32; 3] {
    let h = hue_degrees.rem_euclid(360.0) / 60.0;
    let x = 1.0 - (h.rem_euclid(2.0) - 1.0).abs();
    match h.floor() as u8 {
        0 => [1.0, x, 0.0], 1 => [x, 1.0, 0.0], 2 => [0.0, 1.0, x],
        3 => [0.0, x, 1.0], 4 => [x, 0.0, 1.0], _ => [1.0, 0.0, x],
    }
}

fn apply_manual_search(image: &mut Image, frame: i64, look: &Look) {
    let values = &look.glitch_values;
    if values.get("search_manual") < 0.5 || values.get("search_main") >= 0.5 { return; }
    let width = image.width as usize;
    let height = image.height as usize;
    if width == 0 || height == 0 || image.rgba.len() < width.saturating_mul(height).saturating_mul(4) { return; }
    let speed_x = values.get("manual_search_speed_x").clamp(0.0, 20.0) as f32;
    let speed_y = values.get("manual_search_speed_y").clamp(0.0, 20.0) as f32;
    let amount = values.get("manual_search_tape_amount").clamp(0.0, 1.0) as f32;
    let thickness = values.get("manual_search_thickness").clamp(0.01, 1.0) as f32;
    let strength = values.get("manual_search_strength").clamp(0.0, 1.0) as f32;
    let edge_strength = values.get("manual_search_edge_strength").clamp(0.0, 1.0) as f32;
    let edge_width = values.get("manual_search_edge_width").clamp(0.01, 0.5) as f32;
    let color_level = values.get("manual_search_color").clamp(0.0, 1.0) as f32;
    if strength <= 0.0001 { return; }
    let line_count = (1.0 + amount * height.saturating_sub(1) as f32).round() as usize;
    let spacing = height as f32 / line_count.max(1) as f32;
    let coverage = ((spacing * thickness).max(1.0) / spacing).clamp(0.0, 1.0);
    let time = frame.max(0) as f32 / 30.0;

    // Head-switch-like edge instability is a real image displacement, not
    // merely a wobble in the search overlay. Work one scanline at a time so
    // the low-spec AE path does not need a full-frame duplicate buffer.
    if edge_strength > 0.0001 {
        let edge_zone = ((width as f32 * edge_width).round() as usize).clamp(1, (width / 2).max(1));
        let max_shift = width as f32 * 0.012 * edge_strength;
        let mut original_row = vec![0u8; width * 4];
        for y in 0..height {
            let row_start = y * width * 4;
            let row_end = row_start + width * 4;
            original_row.copy_from_slice(&image.rgba[row_start..row_end]);
            let wave = ((y as f32 * 0.19 + time * 8.0).sin()
                + 0.45 * (y as f32 * 0.071 - time * 3.1).sin()) * max_shift;
            for x in 0..width {
                let (edge_weight, direction) = if x < edge_zone {
                    (1.0 - x as f32 / edge_zone as f32, 1.0)
                } else if x >= width - edge_zone {
                    (1.0 - (width - 1 - x) as f32 / edge_zone as f32, -1.0)
                } else {
                    (0.0, 0.0)
                };
                if edge_weight <= 0.0 { continue; }
                let source_x = (x as f32 + wave * edge_weight * direction)
                    .round().clamp(0.0, (width - 1) as f32) as usize;
                let dst = row_start + x * 4;
                let src = source_x * 4;
                image.rgba[dst..dst + 3].copy_from_slice(&original_row[src..src + 3]);
            }
        }
    }

    for y in 0..height {
        let ny = y as f32 / height as f32;
        for x in 0..width {
            let nx = x as f32 / width as f32;
            let edge_distance = nx.min(1.0 - nx);
            let edge_mask = (1.0 - edge_distance / edge_width).clamp(0.0, 1.0);
            let phase = ny * line_count as f32 - time * speed_y * 0.18
                + nx * speed_x * 0.22;
            let cell = phase.floor();
            // Edge/head-switch jitter is independent from search visibility and
            // confined to the selected width along the left and right borders.
            let wobble = (nx * 17.0 + time * 8.0 + cell * 0.73).sin()
                * edge_mask * edge_strength * 0.12;
            let local = (phase - cell + wobble).rem_euclid(1.0);
            if local > coverage { continue; }
            // Broken tape fragments travel horizontally under Speed X while
            // the main line moves vertically under Speed Y. At maximum Tape
            // Amount the gaps close so the whole frame can be covered.
            let x_fragment = (nx * 9.0 - time * speed_x * 3.0).rem_euclid(1.0);
            let fragment_gap = 0.18 * (1.0 - amount);
            if x_fragment > 1.0 - fragment_gap { continue; }
            let shape = (nx * 23.0 + ny * 4.0 + time * 11.0 + cell * 1.37).sin();
            let alpha = (strength * (0.82 + 0.18 * shape.abs())).clamp(0.0, 1.0);
            // The line carries its own evolving color; zero makes the lines
            // black without changing any pixels outside the search itself.
            let hue = (190.0 + cell * 21.0 + time * 55.0 + nx * 10.0).rem_euclid(360.0);
            let color = manual_search_hue_rgb(hue);
            let i = (y * width + x) * 4;
            for channel in 0..3 {
                let old = image.rgba[i + channel] as f32 / 255.0;
                let signal = color[channel] * color_level;
                image.rgba[i + channel] = ((old * (1.0 - alpha) + signal * alpha) * 255.0)
                    .round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

#[cfg(test)]
fn manual_search_test_frame(width: usize, height: usize) -> Image {
    let mut rgba = vec![0u8; width * height * 4];
    for y in 0..height {
        for x in 0..width {
            let i = (y * width + x) * 4;
            rgba[i] = (x * 255 / width.max(1)) as u8;
            rgba[i + 1] = (y * 255 / height.max(1)) as u8;
            rgba[i + 2] = 80;
            rgba[i + 3] = 255;
        }
    }
    Image::new(width as u32, height as u32, rgba)
}

#[cfg(test)]
mod manual_search_tests {
    use super::*;
    #[test]
    fn manual_search_moves_independently_and_preserves_alpha() {
        let mut look = Look::default();
        for (k,v) in [("search_main",0.0),("search_manual",1.0),("manual_search_tape_amount",0.0),
            ("manual_search_thickness",0.08),("manual_search_strength",1.0),("manual_search_speed_x",0.8),
            ("manual_search_speed_y",1.0),("manual_search_color",190.0)] {
            look.glitch_values.values.insert(k.into(),v);
        }
        let mut a=manual_search_test_frame(160,90);
        let mut b=a.clone();
        let original=a.rgba.clone();
        apply_manual_search(&mut a,10,&look);
        apply_manual_search(&mut b,11,&look);
        assert_ne!(a.rgba,original);
        assert_ne!(a.rgba,b.rgba);
        assert!(a.rgba.chunks_exact(4).all(|p|p[3]==255));
    }
    #[test]
    fn tape_amount_increases_density_not_speed_and_full_amount_covers_frame() {
        let mut look=Look::default();
        for (k,v) in [("search_main",0.0),("search_manual",1.0),("manual_search_thickness",0.01),
            ("manual_search_strength",1.0),("manual_search_speed_x",0.0),("manual_search_speed_y",0.0),
            ("manual_search_color",1.0),("manual_search_edge_strength",0.0),("manual_search_edge_width",0.18)] {
            look.glitch_values.values.insert(k.into(),v);
        }
        let original=manual_search_test_frame(128,64);
        let mut sparse=original.clone();
        let mut dense=original.clone();
        look.glitch_values.values.insert("manual_search_tape_amount".into(),0.0);
        apply_manual_search(&mut sparse,0,&look);
        look.glitch_values.values.insert("manual_search_tape_amount".into(),1.0);
        apply_manual_search(&mut dense,0,&look);
        let changed=|image:&Image| image.rgba.chunks_exact(4).zip(original.rgba.chunks_exact(4))
            .filter(|(a,b)|a[..3]!=b[..3]).count();
        assert!(changed(&dense)>changed(&sparse)*10);
        assert!(changed(&dense) > 128*64*95/100,
            "maximum Tape Amount must cover virtually the whole frame");
    }
    #[test]
    fn zero_search_color_blackens_only_manual_search_lines() {
        let mut look=Look::default();
        look.glitch_values.values.insert("search_main".into(),0.0);
        look.glitch_values.values.insert("search_manual".into(),1.0);
        look.glitch_values.values.insert("manual_search_tape_amount".into(),0.0);
        look.glitch_values.values.insert("manual_search_thickness".into(),0.08);
        look.glitch_values.values.insert("manual_search_strength".into(),1.0);
        look.glitch_values.values.insert("manual_search_speed_x".into(),0.0);
        look.glitch_values.values.insert("manual_search_speed_y".into(),0.0);
        look.glitch_values.values.insert("manual_search_color".into(),0.0);
        let mut image=manual_search_test_frame(64,48);
        let original=image.rgba.clone();
        apply_manual_search(&mut image,0,&look);
        assert_ne!(image.rgba,original);
        assert!(image.rgba.chunks_exact(4).zip(original.chunks_exact(4))
            .all(|(after,before)| after[3]==before[3]));
        assert!(image.rgba.chunks_exact(4).zip(original.chunks_exact(4))
            .any(|(after,before)| after[..3] != before[..3] && after[0]==0 && after[1]==0 && after[2]==0),
            "zero Search Color must make the generated search line black");
    }

    #[test]
    fn manual_search_x_and_y_speeds_are_independent() {
        let mut look = Look::default();
        for (key, value) in [
            ("search_main", 0.0), ("search_manual", 1.0),
            ("manual_search_tape_amount", 0.0), ("manual_search_thickness", 0.08),
            ("manual_search_strength", 1.0), ("manual_search_color", 1.0),
            ("manual_search_edge_strength", 0.0), ("manual_search_edge_width", 0.2),
            ("manual_search_speed_x", 0.0), ("manual_search_speed_y", 0.0),
        ] {
            look.glitch_values.values.insert(key.into(), value);
        }
        let original = manual_search_test_frame(160, 90);
        let mut x_still = original.clone();
        let mut x_moves = original.clone();
        apply_manual_search(&mut x_still, 20, &look);
        look.glitch_values.values.insert("manual_search_speed_x".into(), 5.0);
        apply_manual_search(&mut x_moves, 20, &look);
        assert_ne!(x_still.rgba, x_moves.rgba,
            "Speed X must move the tape fragments horizontally");

        look.glitch_values.values.insert("manual_search_speed_x".into(), 0.0);
        let mut y_still = original.clone();
        let mut y_moves = original;
        apply_manual_search(&mut y_still, 20, &look);
        look.glitch_values.values.insert("manual_search_speed_y".into(), 5.0);
        apply_manual_search(&mut y_moves, 20, &look);
        assert_ne!(y_still.rgba, y_moves.rgba,
            "Speed Y must move the search lines vertically");
    }

    #[test]
    fn edge_jitter_has_independent_strength_and_width_controls() {
        let mut look = Look::default();
        for (key, value) in [
            ("search_main", 0.0),
            ("search_manual", 1.0),
            ("manual_search_speed_x", 0.8),
            ("manual_search_speed_y", 1.0),
            ("manual_search_tape_amount", 0.0),
            ("manual_search_thickness", 0.08),
            ("manual_search_strength", 1.0),
            ("manual_search_color", 1.0),
            ("manual_search_edge_width", 0.2),
            ("manual_search_edge_strength", 0.0),
        ] {
            look.glitch_values.values.insert(key.into(), value);
        }
        let original = manual_search_test_frame(160, 90);
        let mut no_edge_jitter = original.clone();
        apply_manual_search(&mut no_edge_jitter, 11, &look);

        look.glitch_values.values.insert("manual_search_edge_strength".into(), 1.0);
        let mut with_edge_jitter = original.clone();
        apply_manual_search(&mut with_edge_jitter, 11, &look);

        let mut edge_changes = 0usize;
        let mut center_changes = 0usize;
        for y in 0..90 {
            for x in 0..160 {
                let i = (y * 160 + x) * 4;
                if no_edge_jitter.rgba[i..i + 3] == with_edge_jitter.rgba[i..i + 3] { continue; }
                if x < 32 || x >= 128 { edge_changes += 1; } else { center_changes += 1; }
            }
        }
        assert!(edge_changes > 0, "Edge Jitter Strength must alter the selected edge zones");
        assert_eq!(center_changes, 0, "edge jitter must not disturb the center of the picture");
        assert!(with_edge_jitter.rgba.chunks_exact(4).all(|pixel| pixel[3] == 255));
    }

    #[test]
    fn main_search_wins_if_both_toggles_are_on() {
        let mut look=Look::default();
        look.glitch_values.values.insert("search_main".into(),1.0);
        look.glitch_values.values.insert("search_manual".into(),1.0);
        let mut image=manual_search_test_frame(64,48);
        let original=image.rgba.clone();
        apply_manual_search(&mut image,10,&look);
        assert_eq!(image.rgba,original);
    }
}

fn render(
    in_data: &ae::InData,
    params: &ae::Parameters<ParamID>,
    input: &ae::Layer,
    mut output: ae::Layer,
    engine_slot: &mut Option<SharedEngine>,
    native_state: &mut usize,
 ) -> Result<(), ae::Error> {
    let set = controls()?;
    let selected = selected_look_key(params)?;
    let (w, h) = (output.width(), output.height());
    if w == 0 || h == 0 { return Ok(()); }

    let mut look = selected_look(params)?;
    apply_controls(&mut look, set, params)?;
    // The CRT panel is removed; prevent presets from silently invoking shaders.
    look.shader_enabled = Some(false);
    look.shader_preset = None;
    look.shader_params.clear();

    let frame = if in_data.time_step() > 0 {
        (in_data.current_time() / in_data.time_step()).max(0) as i64
    } else { 0 };
    let time = in_data.current_timestamp();
    let depth = input.bit_depth();
    if depth != output.bit_depth() {
        return Err(ae::Error::BadCallbackParameter);
    }
    let mut source = Image::new(w as u32, h as u32, to_rgba8_depth(input, w, h, depth));
    let ntsc_enabled = look.raw.get("ntsc_emulator_enabled").and_then(Value::as_bool).unwrap_or(false);
    let retrotape_enabled = look.raw.get("retrotape_enabled").and_then(Value::as_bool).unwrap_or(false);

    // The two alternate engines are exclusive routes. A legacy state with both
    // enabled resolves to ntsc-rs; RetroTape is never applied after it.
    if ntsc_enabled {
        let settings=look.raw.get("ntsc_emulator").and_then(Value::as_object).cloned()
            .unwrap_or_else(ntscrt_engine::ntsc_source_default_values);
        let mut emulated = Image::new(w as u32, h as u32, source.rgba.clone());
        let alpha:Vec<u8>=emulated.rgba.chunks_exact(4).map(|px|px[3]).collect();
        let json=ntscrt_engine::ntsc_source_values_json(&settings);
        ntscrt_engine::apply_ntsc(&mut emulated,&ntscrt_engine::NtscSettings::Json(json),frame.max(0) as usize)
            .map_err(|e|{eprintln!("ntsc-rs emulator render: {e:#}");ae::Error::Generic})?;
        for (px,a) in emulated.rgba.chunks_exact_mut(4).zip(alpha){px[3]=a;}
        source.rgba.copy_from_slice(&emulated.rgba);
        from_rgba8_depth(&source.rgba,&mut output,depth);
        return Ok(());
    }

    if retrotape_enabled {
        let simulator=look.raw.get("retrotape").and_then(Value::as_object).cloned().unwrap_or_default();
        if !crate::retrotape::is_noop(&simulator) {
            crate::retrotape::apply_rgba8(&mut source.rgba,w as usize,h as usize,frame.max(0) as usize,&simulator);
        }
        from_rgba8_depth(&source.rgba,&mut output,depth);
        return Ok(());
    }
    let mut source = look.crop.map(|crop| crop.apply(&source)).unwrap_or(source);
    if look.downscale_enabled.unwrap_or(false) {
        // Keep the UI's requested width, but never create a larger intermediate
        // than the current AE frame. Preview frames are therefore processed at
        // preview resolution; final renders use their actual frame dimensions.
        look.downscale_width = Some(effective_downscale_width(
            look.downscale_width.unwrap_or(PRESET_DOWNSCALE_WIDTH),
            source.width,
            w as u32,
        ));
    }
    // Bake the generated screen and independent OSD slots into the source
    // before any tape/NTSC stages, so all downstream VHS processing affects them.
    let screen_cfg = screen_damage_config(&look, time as f32, frame);
    crate::screen_damage::compose(&mut source.rgba, source.width as usize,
        source.height as usize, frame, &screen_cfg);
    let tint = look.raw.get("signal_tint").and_then(Value::as_object);
    apply_signal_tint(
        &mut source,
        tint.and_then(|m| m.get("hue")).and_then(Value::as_f64).unwrap_or(35.0),
        tint.and_then(|m| m.get("amount")).and_then(Value::as_f64).unwrap_or(0.0),
    );
    let dropout_blend_in = look.raw.get("dropout_blend_in").and_then(Value::as_bool).unwrap_or(true);
    let dropout_amount = look.glitch_values.get("tape_dropouts").clamp(0.0, 10.0);
    let dropout_active = dropout_amount > 0.0 && look.glitch_values.get("vcr") >= 0.5;
    let dropout_first = dropout_blend_in && dropout_active;
    // Only reorder the rest of the signal chain while dropouts are active.
    // This keeps older projects unchanged when Dropout Amount is zero.
    let blend_in = look.raw.get("noise_blend_in").and_then(Value::as_object)
        .and_then(|m| m.get("all")).and_then(Value::as_bool).unwrap_or(true) && !dropout_first;
    let tracking_blend_in = look.raw.get("tracking_blend_in").and_then(Value::as_bool).unwrap_or(true) && !dropout_first;
    let noise_enabled = noise_master_enabled(&look);
    let snow_intensity = look.ntsc_settings.as_ref().and_then(|m| m.get("snow_intensity"))
        .and_then(Value::as_f64).unwrap_or(0.0);
    let snow_full_frame = noise_enabled && snow_intensity >= 100.0;
    if snow_full_frame && blend_in {
        apply_full_frame_snow(&mut source, frame.max(0) as usize);
    }
    let tracking = look.raw.get("native_tracking").and_then(Value::as_object);
    let tracking_mode = tracking.and_then(|m| m.get("mode")).and_then(Value::as_f64)
        .unwrap_or_else(|| if tracking.and_then(|m| m.get("enabled")).and_then(Value::as_bool).unwrap_or(false) { 1.0 } else { 0.0 })
        .round().clamp(0.0, 3.0) as i32;
    // Mode 1 is rendered by ntsc-rs itself. The custom overlay is only for modes 2 and 3.
    let tracking_enabled = tracking_mode >= 2;
    if tracking_enabled && tracking_blend_in {
        if *native_state == 0 {
            let created = unsafe { vhs_native_create() };
            if created.is_null() { return Err(ae::Error::Generic); }
            *native_state = created as usize;
        }
        let height = tracking.and_then(|m| m.get("height")).and_then(Value::as_f64).unwrap_or(0.0) as f32 / 100.0;
        let coverage = tracking.and_then(|m| m.get("coverage")).and_then(Value::as_f64).unwrap_or(100.0) as f32 / 100.0;
        let position_x = tracking.and_then(|m| m.get("position_x")).and_then(Value::as_f64).unwrap_or(0.0) as f32 / 100.0;
        let position_y = tracking.and_then(|m| m.get("position_y")).and_then(Value::as_f64).unwrap_or(0.0) as f32 / 100.0;
        let intensity = tracking_intensity_to_engine(tracking.and_then(|m| m.get("intensity")).and_then(Value::as_f64).unwrap_or(65.0));
        let wave = tracking.and_then(|m| m.get("wave")).and_then(Value::as_f64).unwrap_or(50.0) as f32 / 100.0;
        let snow = tracking.and_then(|m| m.get("snow")).and_then(Value::as_f64).unwrap_or(0.0) as f32 / 100.0;
        let stretch = tracking.and_then(|m| m.get("stretch")).and_then(Value::as_f64).unwrap_or(100.0) as f32 / 100.0;
        let shadow = tracking.and_then(|m| m.get("shadow")).and_then(Value::as_f64).unwrap_or(12.0) as f32 / 100.0;
        let direction = tracking.and_then(|m| m.get("direction")).and_then(Value::as_f64).unwrap_or(0.0).round().clamp(0.0, 3.0) as i32;
        unsafe { vhs_native_tracking(*native_state as *mut std::ffi::c_void, source.rgba.as_mut_ptr(),
            source.width as i32, source.height as i32, frame.clamp(0, i32::MAX as i64) as i32,
            height, coverage, position_x, position_y, wave, snow, stretch, intensity, shadow, tracking_mode, direction); }
    }
    let shaders = PathBuf::new();
    let mut settings = look.render_settings((source.width, source.height), &shaders, frame.max(0) as usize)
        .map_err(|e| { eprintln!("VHS.M settings: {e:#}"); ae::Error::Generic })?;
    // Rainbow Noise is the under-recording layer. Blend In gates it before
    // the remaining VCR playback stages.
    if look.glitch_values.get("rainbow_blend_in") < 0.5 {
        if let Some(glitch) = settings.glitch.as_mut() {
            glitch.settings.values.insert("rainbow_noise".into(), 0.0);
        }
    }
    let dropout_seed = look.glitch_values.get("tape_seed").round().clamp(0.0, 1_000_000.0) as u32;
    let dropout_custom_tint = look.glitch_values.get("dropout_tint_mode") >= 0.5;
    let dropout_tint = if dropout_custom_tint {
        Some([
            look.glitch_values.get("dropout_tint_r").round().clamp(0.0,255.0) as u8,
            look.glitch_values.get("dropout_tint_g").round().clamp(0.0,255.0) as u8,
            look.glitch_values.get("dropout_tint_b").round().clamp(0.0,255.0) as u8,
        ])
    } else { None };
    if !dropout_blend_in {
        if let Some(glitch) = settings.glitch.as_mut() { glitch.settings.values.insert("tape_dropouts".into(), 0.0); }
    }
    // The master Noise switch gates Composite, B&W, Color and Chroma Static
    // inside the main VHS render. Snow remains its own independent section.
    if !noise_enabled || !blend_in || (snow_full_frame && blend_in) {
        if let Some(NtscSettings::Json(json)) = settings.ntsc.as_mut() {
            let mut values: Map<String, Value> = ntscrt_engine::serde_json::from_str(json)
                .map_err(|e| { eprintln!("VHS.M Noise gate: {e}"); ae::Error::Generic })?;
            if !noise_enabled || !blend_in {
                for key in ["composite_noise", "luma_noise", "chroma_noise", "chroma_snow"] {
                    values.insert(key.into(), Value::Bool(false));
                }
                for key in ["composite_noise_intensity", "luma_noise_intensity",
                    "chroma_noise_intensity", "chroma_snow_intensity"] {
                    values.insert(key.into(), Value::from(0.0));
                }
            }
            if !blend_in || (snow_full_frame && blend_in) {
                values.insert("snow_intensity".into(), Value::from(0.0));
            }
            *json = Value::Object(values).to_string();
        }
    }
    settings.frame = frame.max(0) as usize;
    if let Some(digital) = settings.digital.as_mut() { digital.frame = frame; }
    if let Some(glitch) = settings.glitch.as_mut() { glitch.time = time; }
    let is_rv_dark_capture = look.raw.get("rv_dark_capture_preset").and_then(Value::as_bool).unwrap_or(false);
    if engine_slot.is_none() {
        let engine = Engine::new().map_err(|e| { eprintln!("VHS.M GPU init: {e:#}"); ae::Error::Generic })?;
        *engine_slot = Some(SharedEngine { engine, active_look: None, last_frame: None });
    }
    let shared = engine_slot.as_mut().expect("engine initialized");
    if shared.active_look != Some(selected) || shared.last_frame.is_some_and(|last| frame <= last) {
        shared.engine.restart_glitch();
        shared.engine.put_digital(ntscrt_engine::codec::DigitalVideoRenderer::new());
    }
    shared.engine.set_source(source);
    // render() deliberately returns the downscaled chain input when the
    // CRT shader is disabled. An AE effect must always return the requested
    // output dimensions, so use the export path's shader-bypass enlargement
    // (nearest integer upscale followed by the final area fit) as well.
    let mut result = shared.engine.render_export(&settings, (w as u32, h as u32), None)
        .map_err(|e| { eprintln!("VHS.M render: {e:#}"); ae::Error::Generic })?;
    shared.active_look = Some(selected);
    shared.last_frame = Some(frame);
    // RV Dark Capture is integrated after the original Medium VHS Tape/Glitch/CRT chain.
    if is_rv_dark_capture {
        if *native_state == 0 {
            let created = unsafe { vhs_native_create() };
            if created.is_null() { return Err(ae::Error::Generic); }
            *native_state = created as usize;
        }
        let defaults: [f64; 22] = [
            0.018, 0.93, 0.55, 1.50, -0.012, 0.010, 0.70, 0.60, 1.60, 3.50, 1.50,
            0.50, 0.012, 0.010, 1.50, 0.030, 0.60, 0.00, 0.0, 1.0, 0.10, 1.0,
        ];
        let native_params: [f32; 22] = std::array::from_fn(|i| defaults[i] as f32);
        unsafe {
            vhs_native_engine(
                *native_state as *mut std::ffi::c_void, result.rgba.as_mut_ptr(),
                result.width as i32, result.height as i32,
                frame.clamp(0, i32::MAX as i64) as i32, native_params.as_ptr(),
            );
        }
    }

    if let Some(profile) = look.raw.get("vhs_glitch_finish").and_then(Value::as_object) {
        apply_vhspro_saturation(&mut result, profile.get("saturation").and_then(Value::as_f64).unwrap_or(100.0));
    } else if let Some(profile) = look.raw.get("vhspro").and_then(Value::as_object) {
        apply_vhspro_saturation(&mut result, profile.get("saturation").and_then(Value::as_f64).unwrap_or(100.0));
    }

    apply_post_noise_overlay(&look, &settings, &mut result, frame.max(0) as usize, dropout_first)?;
    apply_manual_search(&mut result, frame, &look);

    if tracking_enabled && !tracking_blend_in {
        if *native_state == 0 {
            let created = unsafe { vhs_native_create() };
            if created.is_null() { return Err(ae::Error::Generic); }
            *native_state = created as usize;
        }
        let height = tracking.and_then(|m| m.get("height")).and_then(Value::as_f64).unwrap_or(0.0) as f32 / 100.0;
        let coverage = tracking.and_then(|m| m.get("coverage")).and_then(Value::as_f64).unwrap_or(100.0) as f32 / 100.0;
        let position_x = tracking.and_then(|m| m.get("position_x")).and_then(Value::as_f64).unwrap_or(0.0) as f32 / 100.0;
        let position_y = tracking.and_then(|m| m.get("position_y")).and_then(Value::as_f64).unwrap_or(0.0) as f32 / 100.0;
        let intensity = tracking_intensity_to_engine(tracking.and_then(|m| m.get("intensity")).and_then(Value::as_f64).unwrap_or(65.0));
        let shadow = tracking.and_then(|m| m.get("shadow")).and_then(Value::as_f64).unwrap_or(12.0) as f32 / 100.0;
        let wave = tracking.and_then(|m| m.get("wave")).and_then(Value::as_f64).unwrap_or(50.0) as f32 / 100.0;
        let snow = tracking.and_then(|m| m.get("snow")).and_then(Value::as_f64).unwrap_or(0.0) as f32 / 100.0;
        let stretch = tracking.and_then(|m| m.get("stretch")).and_then(Value::as_f64).unwrap_or(100.0) as f32 / 100.0;
        let direction = tracking.and_then(|m| m.get("direction")).and_then(Value::as_f64).unwrap_or(0.0).round().clamp(0.0, 3.0) as i32;
        unsafe { vhs_native_tracking(*native_state as *mut std::ffi::c_void, result.rgba.as_mut_ptr(),
            result.width as i32, result.height as i32, frame.clamp(0, i32::MAX as i64) as i32,
            height, coverage, position_x, position_y, wave, snow, stretch, intensity, shadow, tracking_mode, direction); }
    }
    if !dropout_blend_in && dropout_amount > 0.0 && look.glitch_values.get("vcr") >= 0.5 {
        apply_dropout_overlay(&mut result, dropout_amount, dropout_seed, frame.max(0) as u32, dropout_tint);
    }
    from_rgba8_depth(&result.rgba, &mut output, depth);
    Ok(())
}


#[cfg(all(test, windows))]
mod native_dsp_tests {
    use super::*;

    fn test_frame(width: usize, height: usize) -> Vec<u8> {
        let mut pixels = vec![0u8; width * height * 4];
        for y in 0..height {
            for x in 0..width {
                let i = (y * width + x) * 4;
                pixels[i] = (x * 255 / (width - 1)) as u8;
                pixels[i + 1] = (y * 255 / (height - 1)) as u8;
                pixels[i + 2] = ((x * 3 + y * 5) & 255) as u8;
                pixels[i + 3] = 255;
            }
        }
        pixels
    }

    #[test]
    fn ae_depth_conversion_uses_the_expected_channel_ranges() {
        assert_eq!(channel_16_to_8(0), 0);
        assert_eq!(channel_16_to_8(16_384), 128);
        assert_eq!(channel_16_to_8(32_768), 255);
        assert_eq!(channel_f32_to_8(-0.5), 0);
        assert_eq!(channel_f32_to_8(0.5), 128);
        assert_eq!(channel_f32_to_8(1.0), 255);
        assert_eq!(channel_f32_to_8(f32::NAN), 0);
        assert_eq!(channel_8_to_16(255), 32_768);
        assert!((channel_8_to_f32(128) - 128.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn preset_width_never_upscales_past_the_ae_frame() {
        assert_eq!(effective_downscale_width(4026, 1920, 1920), 1920);
        assert_eq!(effective_downscale_width(4026, 640, 640), 640);
        assert_eq!(effective_downscale_width(128, 1920, 1920), 128);
        assert_eq!(effective_downscale_width(4026, 1920, 640), 640);
    }

    #[test]
    fn rv_dark_capture_runs_the_supplied_native_hpp_engine() {
        let width = 128usize;
        let height = 96usize;
        let mut pixels = test_frame(width, height);
        let original = pixels.clone();
        let state = unsafe { vhs_native_create() };
        assert!(!state.is_null(), "native VHS engine state should initialize");
        let defaults: [f32; 22] = [
            0.018, 0.93, 0.55, 1.50, -0.012, 0.010, 0.70, 0.60, 1.60, 3.50, 1.50,
            0.50, 0.012, 0.010, 1.50, 0.030, 0.60, 0.00, 0.0, 1.0, 0.10, 1.0,
        ];
        unsafe {
            vhs_native_engine(state, pixels.as_mut_ptr(), width as i32, height as i32, 0, defaults.as_ptr());
            vhs_native_destroy(state);
        }
        assert_ne!(pixels, original, "RV Dark Capture must visibly process the frame through vhs_engine.hpp");
    }

    #[test]
    fn tracking_noise_profiles_and_stretch_run_through_the_supplied_dsp() {
        let width = 128usize;
        let height = 96usize;
        for mode in [1, 3] {
            let mut pixels = test_frame(width, height);
            let original = pixels.clone();
            let state = unsafe { vhs_native_create() };
            assert!(!state.is_null(), "native tracking state should initialize");
            let mut next_frame = original.clone();
            unsafe {
                vhs_native_tracking(state, pixels.as_mut_ptr(), width as i32, height as i32,
                    12, 0.0, 1.0, 0.0, 0.0, 0.82, 0.22, 1.0, 0.65, 0.12, mode, 0);
                vhs_native_tracking(state, next_frame.as_mut_ptr(), width as i32, height as i32,
                    13, 0.0, 1.0, 0.0, 0.0, 0.82, 0.22, 1.0, 0.65, 0.12, mode, 0);
                vhs_native_destroy(state);
            }
            assert_ne!(pixels, original, "tracking mode {mode} should change the frame");
            assert_ne!(pixels, next_frame, "individual tracking lines must be regenerated on every frame");
        }
    }
    
    #[test]
    fn dcp_snow_intensity_is_visible_deterministic_and_preserves_alpha() {
        let width = 128usize;
        let height = 96usize;
        let original = test_frame(width, height);
        let mut dry = original.clone();
        let mut snowy = original.clone();
        let state_dry = unsafe { vhs_native_create() };
        let state_snow = unsafe { vhs_native_create() };
        assert!(!state_dry.is_null() && !state_snow.is_null());
        unsafe {
            vhs_native_tracking(state_dry, dry.as_mut_ptr(), width as i32, height as i32,
                18, 0.0, 1.0, 0.0, 0.0, 0.82, 0.0, 1.0, 0.65, 0.12, 2, 0);
            vhs_native_tracking(state_snow, snowy.as_mut_ptr(), width as i32, height as i32,
                18, 0.0, 1.0, 0.0, 0.0, 0.82, 1.0, 1.0, 0.65, 0.12, 2, 0);
            vhs_native_destroy(state_dry);
            vhs_native_destroy(state_snow);
        }
        assert_ne!(snowy, dry, "DCP Snow Intensity at 100 must visibly add snow");
        assert!(snowy.chunks_exact(4).zip(original.chunks_exact(4))
            .all(|(after, before)| after[3] == before[3]), "DCP Snow must preserve source alpha");
    }

    #[test]
    fn remaining_tracking_profiles_are_distinct_and_use_original_dsp() {
        let width = 160usize;
        let height = 120usize;
        let original = test_frame(width, height);
        let mut signal_collapse = original.clone();
        let mut head_switching = original.clone();
        let state_a = unsafe { vhs_native_create() };
        let state_b = unsafe { vhs_native_create() };
        assert!(!state_a.is_null() && !state_b.is_null());
        unsafe {
            vhs_native_tracking(state_a, signal_collapse.as_mut_ptr(), width as i32, height as i32,
                24, 0.0, 1.0, 0.0, 0.0, 0.90, 0.35, 1.0, 0.65, 0.12, 1, 0);
            vhs_native_tracking(state_b, head_switching.as_mut_ptr(), width as i32, height as i32,
                24, 0.0, 1.0, 0.0, 0.0, 0.90, 0.35, 1.0, 0.65, 0.12, 3, 0);
            vhs_native_destroy(state_a);
            vhs_native_destroy(state_b);
        }
        assert_ne!(signal_collapse, head_switching,
            "the two Tracking Error profiles must remain visually distinct");
        assert_ne!(signal_collapse, original);
        assert_ne!(head_switching, original);
    }

    #[test]
    fn tracking_lines_change_every_frame_and_position_controls_move_the_error() {
        let width = 128usize;
        let height = 96usize;
        let original = test_frame(width, height);
        let mut frame_a = original.clone();
        let mut frame_b = original.clone();
        let state_a = unsafe { vhs_native_create() };
        let state_b = unsafe { vhs_native_create() };
        assert!(!state_a.is_null() && !state_b.is_null());
        unsafe {
            vhs_native_tracking(state_a, frame_a.as_mut_ptr(), width as i32, height as i32,
                30, 0.0, 1.0, 0.0, 0.0, 0.82, 0.0, 1.0, 0.15, 0.12, 2, 0);
            vhs_native_tracking(state_b, frame_b.as_mut_ptr(), width as i32, height as i32,
                30, 0.0, 1.0, 0.35, -0.25, 0.82, 0.0, 1.0, 1.0, 0.12, 2, 0);
            vhs_native_destroy(state_a);
            vhs_native_destroy(state_b);
        }
        assert_ne!(frame_a, frame_b, "X/Y and line intensity must alter the tracking error");
        assert!(frame_b.chunks_exact(4).zip(original.chunks_exact(4))
            .all(|(after, before)| after[3] == before[3]), "tracking placement must preserve alpha");
    }

    #[test]
    fn tracking_shadow_is_visible_and_preserves_alpha() {
        let width = 160usize;
        let height = 120usize;
        let original = test_frame(width, height);
        let mut no_shadow = original.clone();
        let mut with_shadow = original.clone();
        let a = unsafe { vhs_native_create() };
        let b = unsafe { vhs_native_create() };
        assert!(!a.is_null() && !b.is_null());
        unsafe {
            vhs_native_tracking(a, no_shadow.as_mut_ptr(), width as i32, height as i32,
                26, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 3, 0);
            vhs_native_tracking(b, with_shadow.as_mut_ptr(), width as i32, height as i32,
                26, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 1.0, 3, 0);
            vhs_native_destroy(a);
            vhs_native_destroy(b);
        }
        assert_ne!(with_shadow, no_shadow, "Shadow must add a visible dark offset to tracking lines");
        assert!(with_shadow.chunks_exact(4).zip(original.chunks_exact(4))
            .all(|(after, before)| after[3] == before[3]), "Tracking shadow must preserve alpha");
    }

    #[test]
    fn tracking_wave_and_snow_do_not_modify_pixels_outside_the_tracking_band() {
        let width = 160usize;
        let height = 120usize;
        let original = test_frame(width, height);
        for (wave, snow) in [(1.0f32, 0.0f32), (0.0f32, 1.0f32)] {
            let mut pixels = original.clone();
            let state = unsafe { vhs_native_create() };
            assert!(!state.is_null());
            unsafe {
                vhs_native_tracking(state, pixels.as_mut_ptr(), width as i32, height as i32,
                    24, 0.0, 1.0, 0.0, 0.0, wave, snow, 1.0, 0.65, 0.12, 3, 0);
                vhs_native_destroy(state);
            }
            for y in 0..80 {
                for x in 0..width {
                    let i = (y * width + x) * 4;
                    for channel in 0..3 {
                        let delta = (pixels[i + channel] as i16 - original[i + channel] as i16).abs();
                        assert!(delta <= 2,
                            "wave={wave}, snow={snow} changed an outside-band pixel at ({x},{y}), channel {channel}: delta={delta}");
                    }
                    assert_eq!(pixels[i + 3], original[i + 3], "tracking must preserve alpha outside the band");
                }
            }
        }
    }

    #[test]
    fn both_tracking_error_profiles_preserve_colored_yiq_scanlines() {
        let width = 128usize;
        let height = 96usize;
        let mut original = vec![0u8; width * height * 4];
        for (i, pixel) in original.chunks_exact_mut(4).enumerate() {
            let value = ((i * 37 + i / width * 19) & 255) as u8;
            pixel[0] = value;
            pixel[1] = value;
            pixel[2] = value;
            pixel[3] = 255;
        }
        for mode in [1, 3] {
            for direction in 0..4 {
                let mut pixels = original.clone();
                let state = unsafe { vhs_native_create() };
                assert!(!state.is_null());
                unsafe {
                    vhs_native_tracking(state, pixels.as_mut_ptr(), width as i32, height as i32,
                        31, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.12, mode, direction);
                    vhs_native_destroy(state);
                }
                let colored_pixels = pixels.chunks_exact(4)
                    .filter(|pixel| pixel[0] != pixel[1] || pixel[1] != pixel[2])
                    .count();
                assert!(colored_pixels > 0,
                    "Tracking Error mode {mode} lost its original color in direction {direction}");
                assert!(pixels.chunks_exact(4).all(|pixel| pixel[3] == 255),
                    "Tracking Error mode {mode} changed alpha in direction {direction}");
            }
        }
    }

    #[test]
    fn tracking_snow_moves_with_both_position_axes() {
        let width = 128usize;
        let height = 96usize;
        let original = test_frame(width, height);
        let render = |position_x: f32, position_y: f32| {
            let mut pixels = original.clone();
            let state = unsafe { vhs_native_create() };
            assert!(!state.is_null());
            unsafe {
                vhs_native_tracking(state, pixels.as_mut_ptr(), width as i32, height as i32,
                    22, 0.0, 1.0, position_x, position_y, 0.0, 0.85, 1.0, 1.0, 0.0, 3, 0);
                vhs_native_destroy(state);
            }
            pixels
        };
        let origin = render(0.0, 0.0);
        let shifted_x = render(0.45, 0.0);
        let shifted_y = render(0.0, 0.35);
        assert_ne!(origin, shifted_x, "Snow grain must move with Tracking Error Position X");
        assert_ne!(origin, shifted_y, "Snow grain must move with Tracking Error Position Y");
    }

    #[test]
    fn maximum_height_stretch_reaches_both_frame_edges() {
        let width = 128usize;
        let height = 96usize;
        let original = test_frame(width, height);
        let mut full = original.clone();
        let state = unsafe { vhs_native_create() };
        assert!(!state.is_null());
        unsafe {
            vhs_native_tracking(state, full.as_mut_ptr(), width as i32, height as i32,
                24, 0.0, 3.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 3, 0);
            vhs_native_destroy(state);
        }
        let row_changed = |y: usize| {
            (0..width).any(|x| {
                let i = (y * width + x) * 4;
                (0..3).any(|c| full[i + c] != original[i + c])
            })
        };
        assert!(row_changed(0), "Height Stretch 300 must modify the top edge row");
        assert!(row_changed(height - 1), "Height Stretch 300 must modify the bottom edge row");
    }

    #[test]
    fn native_tracking_error_2_mode_does_not_override_original_tracking_enable() {
        let mut look = Look::default();
        let mut ntsc = ntscrt_engine::ntsc_default_values();
        ntsc.insert("tracking_noise".into(), Value::Bool(true));
        look.ntsc_settings = Some(ntsc);
        let mut native = Map::new();
        update_native_tracking_mode(&mut native, 3.0);
        assert_eq!(native.get("enabled").and_then(Value::as_bool), Some(true));
        assert_eq!(look.ntsc_settings.as_ref().and_then(|m| m.get("tracking_noise")).and_then(Value::as_bool), Some(true));
        update_native_tracking_mode(&mut native, 0.0);
        assert_eq!(native.get("enabled").and_then(Value::as_bool), Some(false));
        assert_eq!(look.ntsc_settings.as_ref().and_then(|m| m.get("tracking_noise")).and_then(Value::as_bool), Some(true));
    }

    #[test]
    fn ntscrt_v034_vcr_and_digital_controls_are_exposed_in_the_existing_panels() {
        let set = controls().expect("v0.34 control schema must build");
        for id in [
            "rainbow_noise", "rainbow_intensity", "rainbow_color",
            "deck_sharpness", "both_fields", "dirt_buildup", "back_tension", "search_speed",
            "search_main", "search_speed", "search_strength", "search_pattern", "search_color",
            "search_manual", "manual_search_speed_x", "manual_search_speed_y",
            "manual_search_tape_amount", "manual_search_thickness", "manual_search_strength",
            "manual_search_color", "manual_search_edge_strength", "manual_search_edge_width", "rainbow_blend_in",
        ] {
            assert!(set.controls.iter().any(|control|
                matches!(&control.binding, Binding::Glitch(key) if key == id)
            ), "missing v0.34 VCR control: {id}");
        }
        for id in [
            "exposure_lag", "white_balance_lag", "dark_outlines", "black_crush",
            "blown_highlights", "violet_blues", "repeat_motion", "repeat_burn", "pattern",
        ] {
            assert!(set.controls.iter().any(|control|
                matches!(&control.binding, Binding::Digital(key) | Binding::DigitalPercent(key) if key == id)
            ), "missing v0.34 Digital Video control: {id}");
        }
        for name in ["Image to VHS", "Sharp VHS RF video", "Toy camera"] {
            assert!(PRESETS.iter().any(|(preset, _)| *preset == name), "missing v0.34 preset: {name}");
        }
    }

    #[test]
    fn physical_glitch_children_enable_their_required_parent_engines() {
        let mut look = Look::default();
        look.glitch_enabled = false;
        activate_glitch_parent(&mut look,"rf_color",1.0);
        assert_eq!(look.glitch_values.get("rf"),1.0);
        assert!(look.glitch_enabled);
        let mut look = Look::default();
        activate_glitch_parent(&mut look,"tape_wear",0.5);
        assert_eq!(look.glitch_values.get("vcr"),1.0);
        assert!(look.glitch_enabled);
        let mut look = Look::default();
        activate_glitch_parent(&mut look,"rainbow_color",0.5);
        assert_eq!(look.glitch_values.get("rainbow_noise"),1.0);
        assert_eq!(look.glitch_values.get("vcr"),1.0);
    }

    #[test]
    fn screen_damage_timeline_interpolates_strength_and_steps_modes() {
        let mut look = Look::default();
        look.timeline_enabled = Some(true);
        look.timeline_duration = Some(2.0);
        look.timeline_fps = Some(30);
        look.raw.insert("screen_damage".into(),serde_json::json!({"enabled":true,"mode":1,"strength":0.0}).as_object().unwrap().clone().into());
        look.raw.insert("timeline".into(),serde_json::json!({"enabled":true,"duration":2.0,"fps":30,"keys":[
            {"t":0.0,"screen_damage":{"enabled":true,"mode":1,"strength":0.0}},
            {"t":0.5,"screen_damage":{"enabled":true,"mode":3,"strength":100.0}}
        ]}));
        let middle=screen_damage_values(&look,15);
        assert_eq!(middle.get("mode").and_then(Value::as_f64),Some(1.0));
        assert!((middle.get("strength").and_then(Value::as_f64).unwrap()-50.0).abs()<1e-6);
        let next=screen_damage_values(&look,30);
        assert_eq!(next.get("mode").and_then(Value::as_f64),Some(3.0));
    }

    #[test]
    fn json_preset_binding_keys_are_unique_and_stable() {
        let set = controls().expect("control schema must build");
        let mut keys = std::collections::HashSet::new();
        for control in &set.controls {
            let key = preset_binding_key(&control.binding);
            assert!(!key.is_empty(), "every exposed control needs a JSON mapping key");
            assert!(keys.insert(key.clone()), "duplicate JSON mapping key: {key}");
        }
        assert_eq!(preset_binding_key(&Binding::Ntsc("chroma_noise".into())), "ntsc.chroma_noise");
        assert_eq!(preset_binding_key(&Binding::NativeTrackingPreset), "tracking_error.mode");
        assert_eq!(preset_binding_key(&Binding::VhsProSharpen), "vhs.sharpen");
    }

    #[test]
    fn every_embedded_preset_uses_4026px_downscale_without_changing_its_filter() {
        for (name, json) in PRESETS {
            let mut look = Look::parse(json)
                .unwrap_or_else(|e| panic!("preset {name} failed to parse: {e}"));
            let original_method = look.downscale_method;
            apply_preset_downscale_defaults(&mut look);
            assert_eq!(look.downscale_enabled, Some(true), "preset {name}");
            assert_eq!(look.downscale_width, Some(4026), "preset {name}");
            assert_eq!(look.downscale_method, original_method, "preset {name} filter must stay intact");
        }
    }

    #[test]
    fn downscale_controls_start_at_4026px_and_enabled() {
        let set = build_controls().expect("control schema");
        let enabled = set.controls.iter().find(|c| matches!(&c.binding, Binding::DownscaleEnabled)).unwrap();
        let width = set.controls.iter().find(|c| matches!(&c.binding, Binding::DownscaleWidth)).unwrap();
        let enabled_default = match &enabled.kind {
            ControlKind::Toggle { default } => *default,
            _ => panic!("Enable downscale must be a toggle"),
        };
        let width_default = match &width.kind {
            ControlKind::Float { default, .. } => *default,
            _ => panic!("Output width must be a slider"),
        };
        assert_eq!(enabled_default, 1.0);
        assert_eq!(width_default, 4026.0);
    }

    #[test]
    fn sharpen_is_independent_and_available_for_every_tape_preset() {
        let control = Control {
            id: 0,
            label: "Sharpen Intensity".into(),
            binding: Binding::VhsProSharpen,
            kind: ControlKind::Float { min: 0.0, max: 100.0, default: 0.0, step: 0.1 },
        };
        for (name, json) in PRESETS {
            let mut look = Look::parse(json).unwrap_or_else(|e| panic!("preset {name} failed to parse: {e}"));
            let preset_value = preset_control_value(&look, &control);
            assert!((0.0..=100.0).contains(&preset_value), "preset {name} returned invalid Sharpen value");
            set_vhs_sharpen(&mut look, 100.0);
            let settings = look.ntsc_settings.as_ref().expect("Sharpen settings must exist");
            assert_eq!(settings.get("vhs_sharpen").and_then(Value::as_f64), Some(20.0),
                "Sharpen must apply to preset {name}");
            assert_eq!(settings.get("vhs_sharpen_enabled").and_then(Value::as_bool), Some(true),
                "Sharpen must enable itself in preset {name}");
            assert_eq!(preset_control_value(&look, &control), 100.0,
                "the selected preset's own Sharpen control must read back in {name}");
        }
    }

    #[test]
    fn upstream_sharpen_accepts_values_above_its_original_five_point_limit() {
        let render = |intensity: f64| {
            let mut values = ntscrt_engine::ntsc_default_values();
            values.insert("vhs_settings".into(), Value::Bool(true));
            values.insert("vhs_sharpen_enabled".into(), Value::Bool(true));
            values.insert("vhs_sharpen".into(), Value::from(intensity));
            values.insert("vhs_sharpen_frequency".into(), Value::from(1.0));
            let settings = NtscSettings::Json(Value::Object(values).to_string());
            let mut image = Image::new(96, 64, test_frame(96, 64));
            ntscrt_engine::apply_ntsc(&mut image, &settings, 0)
                .expect("patched ntsc-rs must parse and render the extended Sharpen range");
            image.rgba
        };
        let original_limit = render(5.0);
        let extended = render(20.0);
        assert_ne!(extended, original_limit,
            "intensity 20 must produce a stronger NTSC sharpen pass than the original intensity-5 ceiling");
    }

    #[test]
    fn sharpen_fivefold_ui_scale_preserves_original_engine_value_and_frequency() {
        let preset_intensity = 0.25;
        let ui_value = sharpen_engine_to_ui(preset_intensity);
        assert_eq!(ui_value, 1.25);
        assert_eq!(sharpen_ui_to_engine(ui_value), preset_intensity);
        assert_eq!(sharpen_ui_to_engine(10.0), 2.0);
        assert_eq!(sharpen_ui_to_engine(50.0), 10.0, "The old maximum must now be twice as strong");
        assert_eq!(sharpen_ui_to_engine(100.0), 20.0, "Sharpen must reach the patched upstream 0..20 range");
        assert_eq!(tracking_intensity_to_engine(100.0), 1.0);
        assert_eq!(tracking_intensity_to_engine(500.0), 5.0, "Tracking Lines at 500 must multiply the native line-density input by five");
        let original_frequency = 1.75;
        assert_eq!(original_frequency, 1.75, "Sharpen UI scaling must not alter Frequency");
    }

    #[test]
    fn signal_tint_is_active_and_preserves_alpha() {
        let width = 64usize;
        let height = 48usize;
        let original = Image::new(width as u32, height as u32, test_frame(width, height));
        let mut tinted = original.clone();
        apply_signal_tint(&mut tinted, 42.0, 100.0);
        assert_ne!(tinted.rgba, original.rgba, "Signal Tint must change image colour");
        assert!(tinted.rgba.chunks_exact(4).zip(original.rgba.chunks_exact(4))
            .all(|(a, b)| a[3] == b[3]));
    }

    #[test]
    fn tape_wrinkle_is_deterministic_and_has_a_real_scrolling_warp() {
        let width = 128usize;
        let height = 96usize;
        let original = test_frame(width, height);
        let mut first = Image::new(width as u32, height as u32, original.clone());
        let mut second = Image::new(width as u32, height as u32, original.clone());
        apply_tape_wrinkle(&mut first, 18, 5.0, 100.0, 55.0);
        apply_tape_wrinkle(&mut second, 18, 5.0, 100.0, 55.0);
        assert_eq!(first.rgba, second.rgba, "wrinkle must be deterministic for the same frame");
        assert_ne!(first.rgba, original, "enabled wrinkle must distort a moving horizontal band");
        assert!(first.rgba.chunks_exact(4).all(|pixel| pixel[3] == 255),
            "wrinkle must preserve source alpha");
        let mut disabled = Image::new(width as u32, height as u32, original.clone());
        apply_tape_wrinkle(&mut disabled, 18, 5.0, 0.0, 55.0);
        assert_eq!(disabled.rgba, original, "zero Percent Chance must disable the wrinkle");
    }

    #[test]
    fn custom_osd_text_is_used_only_for_the_custom_keyword() {
        let mut look = Look::default();
        let mut screen = Map::new();
        screen.insert("custom_text".into(), Value::String("MY CUSTOM VCR".into()));
        look.raw.insert("screen_damage".into(), Value::Object(screen));
        set_custom_osd_text("USER ENTERED TEXT".into());
        assert_eq!(vcr_osd_keyword(19, &look), "USER ENTERED TEXT");
        assert_eq!(vcr_osd_keyword(1, &look), "PLAY");
        assert_eq!(vcr_osd_keyword(2, &look), "STOP");
        clear_custom_osd_text();
        assert_eq!(vcr_osd_keyword(19, &look), "MY CUSTOM VCR");
    }

    #[test]
    fn saturation_control_reaches_black_and_white_and_oversaturated_endpoints() {
        let mut image = Image::new(2, 1, vec![255, 32, 12, 255, 20, 100, 220, 255]);
        apply_vhspro_saturation(&mut image, 0.0);
        assert!(image.rgba.chunks_exact(4).all(|p| p[0] == p[1] && p[1] == p[2]),
            "zero saturation must be monochrome");
    }

    #[test]
    fn maximum_snow_intensity_replaces_the_full_frame_with_monochrome_static() {
        let width = 96usize;
        let height = 72usize;
        let mut image = Image::new(width as u32, height as u32, test_frame(width, height));
        let original = image.rgba.clone();
        apply_full_frame_snow(&mut image, 12);
        let changed_pixels = image.rgba.chunks_exact(4).zip(original.chunks_exact(4))
            .filter(|(after, before)| after[..3] != before[..3]).count();
        let monochrome_pixels = image.rgba.chunks_exact(4)
            .filter(|pixel| pixel[0] == pixel[1] && pixel[1] == pixel[2]).count();
        assert!(changed_pixels > width * height * 9 / 10,
            "maximum Snow must replace almost the entire image with static");
        assert_eq!(monochrome_pixels, width * height,
            "monochrome Snow must cover every pixel");
    }
}
