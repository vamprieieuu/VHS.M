//! After Effects boundary adapter. All image processing is delegated to
//! the original NTSCRT Windows engine; this file only maps AE pixels, time,
//! preset selection and render callbacks.
use std::path::PathBuf;

use after_effects as ae;
use ntscrt_engine::{Engine, Image, Look};
use ntscrt_engine::glitch::{GlitchFrame, GlitchSettings};

use crate::presets::{default_index, PRESETS, PRESET_NAMES};

#[derive(Default)]
struct Plugin {}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
enum ParamID { Look, ColorBleed, ColorBleedAmount }

ae::define_effect!(Plugin, Sequence, ParamID);

struct SharedEngine {
    engine: Engine,
    active_look: Option<usize>,
    last_frame: Option<i64>,
}

/// Per-effect-instance state. AE owns and serializes this sequence handle,
/// so separate layers/effect instances never share a temporal codec stream.
#[derive(Default)]
struct Sequence {
    engine: Option<SharedEngine>,
}

impl AdobePluginInstance for Sequence {
    fn flatten(&self) -> Result<(u16, Vec<u8>), ae::Error> {
        // GPU and codec state are runtime-only; a restored project starts clean.
        Ok((0, Vec::new()))
    }

    fn unflatten(_: u16, _: &[u8]) -> Result<Self, ae::Error> {
        Ok(Self::default())
    }

    fn render(
        &self,
        _: &mut PluginState<'_, '_, '_, '_>,
        _: &ae::Layer,
        _: &mut ae::Layer,
    ) -> Result<(), ae::Error> {
        Ok(())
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
                            if input.pixel_format()? != ae::PixelFormat::Argb32 || output.pixel_format()? != ae::PixelFormat::Argb32 {
                                eprintln!("VHS.M currently accepts the 8-bpc ARGB32 render path.");
                                Err(ae::Error::BadCallbackParameter)
                            } else {
                                render(&plugin.in_data, plugin.params, &input, output, &mut self.engine)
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

/// Extract the upstream shader files once into the per-user cache. This keeps
/// the distributed AEX self-contained and never writes beside the plugin DLL.
fn shader_directory() -> Result<PathBuf, ae::Error> {
    use std::sync::OnceLock;
    static SHADER_DIR: OnceLock<Result<PathBuf, String>> = OnceLock::new();

    let result = SHADER_DIR.get_or_init(|| {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("VHS.M")
            .join("ShaderCache");
        let final_dir = base.join(crate::SHADER_ASSET_REVISION);
        let marker = final_dir.join(".complete");
        if marker.is_file() {
            return Ok(final_dir);
        }

        std::fs::create_dir_all(&base).map_err(|e| format!("Cannot create shader cache: {e}"))?;
        let staging = base.join(format!("{}.tmp-{}", crate::SHADER_ASSET_REVISION, std::process::id()));
        if staging.exists() {
            std::fs::remove_dir_all(&staging).map_err(|e| format!("Cannot clear incomplete shader cache: {e}"))?;
        }
        std::fs::create_dir_all(&staging).map_err(|e| format!("Cannot create shader staging directory: {e}"))?;

        for (relative, bytes) in crate::SHADER_ASSETS {
            let relative_path = std::path::Path::new(relative);
            if relative_path.components().any(|part| !matches!(part, std::path::Component::Normal(_))) {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(format!("Unsafe embedded shader path: {relative}"));
            }
            let destination = staging.join(relative_path);
            if let Some(parent) = destination.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create shader folder: {e}"))?;
            }
            std::fs::write(&destination, bytes).map_err(|e| format!("Cannot extract shader {relative}: {e}"))?;
        }

        std::fs::write(staging.join(".complete"), crate::SHADER_ASSET_REVISION)
            .map_err(|e| format!("Cannot finalize shader cache: {e}"))?;

        if final_dir.exists() {
            if marker.is_file() {
                let _ = std::fs::remove_dir_all(&staging);
                return Ok(final_dir);
            }
            std::fs::remove_dir_all(&final_dir).map_err(|e| format!("Cannot replace incomplete shader cache: {e}"))?;
        }

        match std::fs::rename(&staging, &final_dir) {
            Ok(()) => Ok(final_dir),
            Err(error) if marker.is_file() => {
                let _ = std::fs::remove_dir_all(&staging);
                Ok(final_dir)
            }
            Err(error) => {
                let _ = std::fs::remove_dir_all(&staging);
                Err(format!("Cannot publish embedded shader cache: {error}"))
            }
        }
    });

    result.clone().map_err(|error| {
        eprintln!("VHS.M shader assets: {error}");
        ae::Error::Generic
    })
}

impl AdobePluginGlobal for Plugin {
    fn params_setup(&self, params: &mut ae::Parameters<ParamID>, _: ae::InData, _: ae::OutData) -> Result<(), ae::Error> {
        let default = default_index() as i32 + 1;
        params.add_customized(
            ParamID::Look,
            "NTSCRT Look",
            ae::PopupDef::setup(|d| {
                d.set_options(PRESET_NAMES);
                d.set_default(default);
                d.set_value(default);
            }),
            |d: &mut ae::ParamDef| { d.set_id(1); -1 },
        )?;
        params.add_customized(
            ParamID::ColorBleed,
            "Color Bleed",
            ae::CheckBoxDef::setup(|d| {
                d.set_default(false);
                d.set_label("Enable VHS tape color bleed");
                d.set_value(d.default());
            }),
            |d: &mut ae::ParamDef| { d.set_id(2); -1 },
        )?;
        params.add_customized(
            ParamID::ColorBleedAmount,
            "Bleed Amount",
            ae::FloatSliderDef::setup(|d| {
                d.set_valid_min(0.0);
                d.set_valid_max(1.0);
                d.set_slider_min(0.0);
                d.set_slider_max(1.0);
                d.set_default(0.5);
                d.set_precision(ae::Precision::Hundredths);
                d.set_value(d.default());
            }),
            |d: &mut ae::ParamDef| { d.set_id(3); -1 },
        )?;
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
            ae::Command::About => {
                out_data.set_return_msg("VHS.M — NTSCRT native processing engine");
            }
            ae::Command::SmartPreRender { mut extra } => {
                let mut req = extra.output_request();
                req.preserve_rgb_of_zero_alpha = 1;
                req.rect.left = 0;
                req.rect.top = 0;
                req.rect.right = ceil_mul(in_data.width(), in_data.downsample_x());
                req.rect.bottom = ceil_mul(in_data.height(), in_data.downsample_y());
                let res = extra.callbacks().checkout_layer(
                    0, 0, &req, in_data.current_time(), in_data.time_step(), in_data.time_scale()
                )?;
                let rect = ae::Rect {
                    left: 0,
                    top: 0,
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


/// Apply the independent Color Bleed control through NTSCRT's existing
/// VCR color-under playback filter: narrow chroma bandwidth while keeping
/// the luminance path unchanged. This reuses the native Rust tape model.
fn apply_color_bleed(glitch: &mut Option<GlitchFrame>, enabled: bool, amount: f64, time: f64) {
    if !enabled {
        return;
    }
    let frame = glitch.get_or_insert_with(|| GlitchFrame {
        settings: GlitchSettings::default(),
        time,
        history: None,
    });
    frame.settings.values.insert("vcr".to_string(), 1.0);
    frame.settings.values.insert("tape_chroma_bleed".to_string(), amount.clamp(0.0, 1.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_bleed_is_off_by_default_and_uses_the_native_chroma_path() {
        let mut glitch = None;
        apply_color_bleed(&mut glitch, false, 0.75, 2.0);
        assert!(glitch.is_none());

        apply_color_bleed(&mut glitch, true, 0.75, 2.0);
        let frame = glitch.expect("enabled Color Bleed creates the receiver stage");
        assert!(frame.settings.vcr());
        assert!((frame.settings.get("tape_chroma_bleed") - 0.75).abs() < 1e-9);
        assert_eq!(frame.time, 2.0);
    }

    #[test]
    fn color_bleed_amount_is_clamped_to_the_native_control_range() {
        let mut glitch = None;
        apply_color_bleed(&mut glitch, true, 5.0, 0.0);
        assert_eq!(glitch.unwrap().settings.get("tape_chroma_bleed"), 1.0);
    }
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

fn to_rgba8(input: &ae::Layer, out_w: usize, out_h: usize) -> Vec<u8> {
    let mut rgba = vec![0u8; out_w * out_h * 4];
    for px in rgba.chunks_mut(4) { px[3] = 255; }
    let origin = input.origin();
    let (ox, oy) = (origin.h.max(0) as usize, origin.v.max(0) as usize);
    let src = input.buffer();
    for y in 0..input.height().min(out_h.saturating_sub(oy)) {
        let row = row_start(input, y);
        for x in 0..input.width().min(out_w.saturating_sub(ox)) {
            let p = row + x * 4;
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
            let p = starts[y] + x * 4;
            let o = (y * w + x) * 4;
            dst[p] = rgba[o + 3];
            dst[p + 1] = rgba[o];
            dst[p + 2] = rgba[o + 1];
            dst[p + 3] = rgba[o + 2];
        }
    }
}

fn render(
    in_data: &ae::InData,
    params: &ae::Parameters<ParamID>,
    input: &ae::Layer,
    mut output: ae::Layer,
    engine_slot: &mut Option<SharedEngine>,
) -> Result<(), ae::Error> {
    let color_bleed_enabled = params.get(ParamID::ColorBleed)?.as_checkbox()?.value();
    let color_bleed_amount = params.get(ParamID::ColorBleedAmount)?.as_float_slider()?.value().clamp(0.0, 1.0);
    let selected = (params.get(ParamID::Look)?.as_popup()?.value() - 1)
        .clamp(0, PRESETS.len() as i32 - 1) as usize;
    let (preset_name, preset_json) = PRESETS[selected];
    let (w, h) = (output.width(), output.height());
    if w == 0 || h == 0 { return Ok(()); }

    let mut look = Look::parse(preset_json).map_err(|e| {
        eprintln!("VHS.M preset {preset_name}: {e:#}");
        ae::Error::Generic
    })?;
    let frame = if in_data.time_step() > 0 {
        (in_data.current_time() / in_data.time_step()).max(0) as i64
    } else { 0 };
    let time = in_data.current_timestamp();
    let shaders = shader_directory()?;
    let mut settings = look.render_settings((input.width() as u32, input.height() as u32), &shaders, frame.max(0) as usize)
        .map_err(|e| { eprintln!("VHS.M settings: {e:#}"); ae::Error::Generic })?;
    settings.frame = frame.max(0) as usize;
    apply_color_bleed(&mut settings.glitch, color_bleed_enabled, color_bleed_amount, time);
    if let Some(digital) = settings.digital.as_mut() { digital.frame = frame; }
    if let Some(glitch) = settings.glitch.as_mut() { glitch.time = time; }

    let source = Image::new(w as u32, h as u32, to_rgba8(input, w, h));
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
    let result = shared.engine.render(&settings, (w as u32, h as u32))
        .map_err(|e| { eprintln!("VHS.M render: {e:#}"); ae::Error::Generic })?;
    shared.active_look = Some(selected);
    shared.last_frame = Some(frame);
    from_rgba8(&result.rgba, &mut output);
    Ok(())
}
