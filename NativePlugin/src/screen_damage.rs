//! Mathematical TV-screen generation and VCR OSD compositing.
//! This stage runs on the source image before the NTSCRT/VHS pipeline.

#[cfg(windows)]
extern "C" {
    fn vhs_native_static_noise(
        rgba: *mut u8, width: i32, height: i32, frame: i32,
        time_seconds: f32, mode: i32, opacity: f32, strength: f32,
    );
    fn vhs_native_vhsm_engine(
        rgba: *mut u8, width: i32, height: i32, frame: i32,
        time_seconds: f32, opacity: f32, intensity: f32, mode: i32,
        seed: f32, scale: f32, drift: f32, distortion: f32,
    );
}
#[derive(Clone, Debug)]
pub struct TextConfig {
    pub enabled: bool,
    pub text: String,
    pub x_percent: f32,
    pub y_percent: f32,
    pub scale: u32,
    pub opacity: f32,
    pub font_style: u8,
    pub outline: f32,
    pub shadow: f32,
}

impl Default for TextConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            text: String::new(),
            x_percent: 4.0,
            y_percent: 90.0,
            scale: 2,
            opacity: 0.95,
            font_style: 0,
            outline: 1.0,
            shadow: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub enabled: bool,
    /// 0=input, 1=blue, 2=green, 3=TV color bars/error, 4=damaged signal,
    /// 5-6=the two static shader ports; 7=legacy VHSM; 8-11=the four VHSM reference looks.
    pub mode: u8,
    pub opacity: f32,
    pub strength: f32,
    pub engine_seed: f32,
    pub engine_scale: f32,
    pub engine_drift: f32,
    pub engine_distortion: f32,
    /// Composition timestamp in seconds, used by the animated static shaders.
    pub time_seconds: f32,
    pub date_enabled: bool,
    pub date_text: String,
    pub date: TextConfig,
    pub osd: TextConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: 3,
            opacity: 1.0,
            strength: 0.65,
            engine_seed: 0.0,
            engine_scale: 400.0,
            engine_drift: 0.20,
            engine_distortion: 0.35,
            time_seconds: 0.0,
            date_enabled: false,
            date_text: String::new(),
            date: TextConfig::default(),
            osd: TextConfig { x_percent: 4.0, y_percent: 5.0, ..TextConfig::default() },
        }
    }
}

#[inline]
fn clamp01(v: f32) -> f32 { v.clamp(0.0, 1.0) }

#[inline]
fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    x ^ (x >> 16)
}

#[inline]
fn noise(x: usize, y: usize, frame: i64) -> f32 {
    let seed = (x as u32).wrapping_mul(374761393)
        ^ (y as u32).wrapping_mul(668265263)
        ^ (frame as u32).wrapping_mul(1442695041);
    (hash(seed) & 0x00ff_ffff) as f32 / 16_777_215.0
}

#[inline]
fn blend_pixel(rgba: &mut [u8], width: usize, height: usize, x: i32, y: i32,
    color: [f32; 3], opacity: f32) {
    if x < 0 || y < 0 || x as usize >= width || y as usize >= height || opacity <= 0.0001 {
        return;
    }
    let i = (y as usize * width + x as usize) * 4;
    let a = clamp01(opacity);
    for c in 0..3 {
        let old = rgba[i + c] as f32 / 255.0;
        rgba[i + c] = ((old * (1.0 - a) + clamp01(color[c]) * a) * 255.0).round() as u8;
    }
}

fn screen_color(mode: u8, x: usize, y: usize, width: usize, height: usize,
    frame: i64, strength: f32, scan: f32) -> [f32; 3] {
    let nx = x as f32 / width.max(1) as f32;
    let ny = y as f32 / height.max(1) as f32;
    match mode {
        1 => {
            let pulse = 0.94 + 0.06 * (ny * 8.0 + frame as f32 * 0.035).sin();
            [0.018 * scan, (0.055 + 0.025 * pulse) * scan,
                (0.43 + 0.18 * strength) * pulse * scan]
        }
        2 => {
            let pulse = 0.97 + 0.03 * (ny * 6.0 + frame as f32 * 0.025).sin();
            [0.015 * scan, (0.42 + 0.12 * strength) * pulse * scan, 0.025 * scan]
        }
        3 => {
            // Clean broadcast test/error pattern: no random white snow in this mode.
            // then darker reference blocks and a lower grayscale/chroma strip.
            const BARS: [[f32; 3]; 7] = [
                [0.92,0.92,0.92], [0.92,0.84,0.05], [0.05,0.78,0.86],
                [0.05,0.72,0.08], [0.82,0.08,0.78], [0.84,0.06,0.05], [0.06,0.08,0.78],
            ];
            let roll = ((frame.max(0) as usize / 18) % height.max(1)) as f32;
            let shifted_y = (y as f32 + roll) % height.max(1) as f32;
            let sy = shifted_y / height.max(1) as f32;
            let mut color = if sy < 0.68 {
                BARS[((nx * 7.0).floor() as usize).min(6)]
            } else if sy < 0.76 {
                if nx < 0.14 { [0.02,0.02,0.02] }
                else if nx < 0.285 { [0.04,0.04,0.04] }
                else if nx < 0.43 { [0.08,0.08,0.08] }
                else if nx < 0.57 { [0.12,0.12,0.12] }
                else if nx < 0.715 { [0.18,0.18,0.18] }
                else if nx < 0.86 { [0.24,0.24,0.24] }
                else { [0.30,0.30,0.30] }
            } else if sy < 0.88 {
                if nx < 0.20 { [0.02,0.02,0.02] }
                else if nx < 0.40 { [0.02,0.02,0.46] }
                else if nx < 0.60 { [0.46,0.02,0.44] }
                else if nx < 0.80 { [0.02,0.42,0.44] }
                else { [0.78,0.78,0.78] }
            } else {
                let g = ((nx * 5.0).floor() / 4.0).clamp(0.0, 1.0);
                [g,g,g]
            };
            // A narrow horizontal sync tear and chroma displacement make the
            // bars feel like an old receiver losing lock rather than a static PNG.
            let tear_line = ((frame.max(0) as usize * 7) % height.max(1)) as usize;
            if y.abs_diff(tear_line) < (1.0 + 5.0 * strength) as usize {
                color = if (x / 24 + frame.max(0) as usize / 2) % 2 == 0 {
                    [color[2], color[0], color[1]]
                } else { [color[1], color[2], color[0]] };
            }
            [color[0] * scan, color[1] * scan, color[2] * scan]
        }
        4 => {
            let n = noise(x, y, frame);
            // Damaged receiver: dark raster, unstable RGB carrier columns,
            // random snow and short horizontal sync breaks.
            let column = ((x / (2 + (strength * 7.0) as usize) + frame.max(0) as usize / 3) % 9) as f32;
            let carrier = (column / 8.0).clamp(0.0, 1.0);
            let tear = ((y as i64 + frame * 3) % 47).abs() < (1 + (strength * 5.0) as i64);
            let base = if tear {
                [0.75 * n, 0.72 * n, 0.78 * n]
            } else {
                [0.015 + carrier * 0.20, 0.015 + (1.0-carrier) * 0.12, 0.025 + ((carrier+0.33)%1.0)*0.20]
            };
            if n > 0.965 - strength * 0.12 { [n,n,n] } else { [base[0]*scan,base[1]*scan,base[2]*scan] }
        }
        _ => [0.0, 0.0, 0.0],
    }
}

// Compact 5x7 monospaced glyphs for the VCR command/date alphabet.
fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        'A'=>[14,17,17,31,17,17,17], 'B'=>[30,17,17,30,17,17,30],
        'C'=>[14,17,16,16,16,17,14], 'D'=>[30,17,17,17,17,17,30],
        'E'=>[31,16,16,30,16,16,31], 'F'=>[31,16,16,30,16,16,16],
        'G'=>[14,17,16,23,17,17,15], 'H'=>[17,17,17,31,17,17,17],
        'I'=>[14,4,4,4,4,4,14], 'J'=>[7,2,2,2,18,18,12],
        'K'=>[17,18,20,24,20,18,17], 'L'=>[16,16,16,16,16,16,31],
        'M'=>[17,27,21,21,17,17,17], 'N'=>[17,25,21,19,17,17,17],
        'O'=>[14,17,17,17,17,17,14], 'P'=>[30,17,17,30,16,16,16],
        'Q'=>[14,17,17,17,21,18,13], 'R'=>[30,17,17,30,20,18,17],
        'S'=>[15,16,16,14,1,1,30], 'T'=>[31,4,4,4,4,4,4],
        'U'=>[17,17,17,17,17,17,14], 'V'=>[17,17,17,17,17,10,4],
        'W'=>[17,17,17,21,21,21,10], 'X'=>[17,17,10,4,10,17,17],
        'Y'=>[17,17,10,4,4,4,4], 'Z'=>[31,1,2,4,8,16,31],
        '0'=>[14,17,19,21,25,17,14], '1'=>[4,12,4,4,4,4,14],
        '2'=>[14,17,1,2,4,8,31], '3'=>[30,1,1,14,1,1,30],
        '4'=>[2,6,10,18,31,2,2], '5'=>[31,16,16,30,1,1,30],
        '6'=>[14,16,16,30,17,17,14], '7'=>[31,1,2,4,8,8,8],
        '8'=>[14,17,17,14,17,17,14], '9'=>[14,17,17,15,1,1,14],
        ':'=>[0,4,4,0,4,4,0], '/'=>[1,1,2,4,8,16,16],
        '-'=>[0,0,0,31,0,0,0], '.'=>[0,0,0,0,0,12,12],
        '>'=>[16,8,4,2,4,8,16], '<'=>[1,2,4,8,4,2,1],
        '#'=>[10,31,10,10,31,10,0], '_'=>[0,0,0,0,0,0,31],
        ' '=>[0;7], _=>[0;7],
    }
}

fn draw_vcr_font_pass(
    rgba: &mut [u8], width: usize, height: usize, font: &ab_glyph::FontArc,
    text: &str, size: f32, start_x: f32, baseline: f32, offset_x: i32, offset_y: i32,
    color: [f32; 3], opacity: f32,
) {
    use ab_glyph::{point, Font, PxScale, ScaleFont};
    let px = PxScale::from(size);
    let scaled = font.as_scaled(px);
    let mut caret = start_x;
    for ch in text.chars().take(96) {
        let id = font.glyph_id(ch);
        let glyph = id.with_scale_and_position(px, point(caret + offset_x as f32, baseline + offset_y as f32));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, coverage| {
                let x = bounds.min.x.floor() as i32 + gx as i32;
                let y = bounds.min.y.floor() as i32 + gy as i32;
                blend_pixel(rgba, width, height, x, y, color, opacity * coverage);
            });
        }
        caret += scaled.h_advance(id);
    }
}

fn draw_vcr_font(rgba: &mut [u8], width: usize, height: usize, cfg: &TextConfig, text: &str) -> bool {
    use ab_glyph::{Font, FontArc, ScaleFont};
    static FONT: std::sync::OnceLock<Option<FontArc>> = std::sync::OnceLock::new();
    let font = FONT.get_or_init(|| {
        FontArc::try_from_slice(include_bytes!("../assets/VCR_OSD_MONO_1.001.ttf")).ok()
    });
    let Some(font) = font.as_ref() else { return false; };
    let size = (cfg.scale.clamp(1, 8) as f32) * 7.0;
    let scaled = font.as_scaled(ab_glyph::PxScale::from(size));
    let start_x = cfg.x_percent.clamp(0.0,100.0) * width as f32 / 100.0;
    let start_y = cfg.y_percent.clamp(0.0,100.0) * height as f32 / 100.0;
    let baseline = start_y + scaled.ascent();
    let white = [0.91,0.92,0.88];
    let shadow = clamp01(cfg.shadow);
    if shadow > 0.001 {
        let off = ((cfg.scale.clamp(1,8) as i32) / 3).max(1);
        draw_vcr_font_pass(rgba,width,height,font,text,size,start_x,baseline,off,off,
            [0.0,0.0,0.0],shadow*0.55);
    }
    let outline = cfg.outline.round().clamp(0.0,3.0) as i32;
    if outline > 0 {
        let radius = outline.max(1);
        for (dx,dy) in [(-radius,0),(radius,0),(0,-radius),(0,radius),
            (-radius,-radius),(radius,-radius),(-radius,radius),(radius,radius)] {
            draw_vcr_font_pass(rgba,width,height,font,text,size,start_x,baseline,dx,dy,
                [0.0,0.0,0.0],clamp01(cfg.opacity)*0.88);
        }
    }
    draw_vcr_font_pass(rgba,width,height,font,text,size,start_x,baseline,0,0,white,clamp01(cfg.opacity));
    true
}

fn draw_bitmap_text(
    rgba: &mut [u8], width: usize, height: usize, cfg: &TextConfig, text: &str,
) {
    let chars: Vec<char> = text.chars().take(96).collect();
    if chars.is_empty() { return; }
    let scale = cfg.scale.clamp(1, 8) as usize;
    const GLYPH_WIDTH: usize = 5;
    const ADVANCE: usize = 7;
    const GLYPH_HEIGHT: usize = 7;
    let mask_width = chars.len() * ADVANCE * scale;
    let mask_height = GLYPH_HEIGHT * scale;
    let mut mask = vec![0u8; mask_width * mask_height];
    for (index, ch) in chars.iter().enumerate() {
        let rows = glyph(*ch);
        let gx0 = index * ADVANCE * scale;
        for gy in 0..GLYPH_HEIGHT {
            for gx in 0..GLYPH_WIDTH {
                if rows[gy] & (1 << (4 - gx)) == 0 { continue; }
                for sy in 0..scale {
                    let row = (gy * scale + sy) * mask_width;
                    for sx in 0..scale {
                        mask[row + gx0 + gx * scale + sx] = 1;
                    }
                }
            }
        }
    }

    let origin_x = (cfg.x_percent.clamp(0.0,100.0) * width as f32 / 100.0).round() as i32;
    let origin_y = (cfg.y_percent.clamp(0.0,100.0) * height as f32 / 100.0).round() as i32;
    let opacity = clamp01(cfg.opacity);
    let shadow = clamp01(cfg.shadow);

    // Draw a single shadow silhouette. It is not accumulated separately for
    // every glyph pixel, so the slider controls one consistent shadow layer.
    if shadow > 0.001 {
        let offset = (scale / 2).max(1) as i32;
        for my in 0..mask_height {
            for mx in 0..mask_width {
                if mask[my * mask_width + mx] == 0 { continue; }
                blend_pixel(
                    rgba, width, height,
                    origin_x + mx as i32 + offset,
                    origin_y + my as i32 + offset,
                    [0.0,0.0,0.0], shadow * 0.72,
                );
            }
        }
    }

    // Build a separate outline mask. This prevents later glyph pixels from
    // painting black over already-rendered white parts of adjacent glyphs.
    let outline_radius = cfg.outline.round().clamp(0.0,2.0) as usize;
    if outline_radius > 0 {
        let pad = outline_radius;
        let out_width = mask_width + pad * 2;
        let out_height = mask_height + pad * 2;
        let mut outline_mask = vec![0u8; out_width * out_height];
        for my in 0..mask_height {
            for mx in 0..mask_width {
                if mask[my * mask_width + mx] == 0 { continue; }
                for dy in 0..=pad * 2 {
                    for dx in 0..=pad * 2 {
                        let tx = mx + dx;
                        let ty = my + dy;
                        if mask[my * mask_width + mx] != 0 {
                            outline_mask[ty * out_width + tx] = 1;
                        }
                    }
                }
            }
        }
        for oy in 0..out_height {
            for ox in 0..out_width {
                if outline_mask[oy * out_width + ox] == 0 { continue; }
                let mx = ox as i32 - pad as i32;
                let my = oy as i32 - pad as i32;
                if mx >= 0 && my >= 0 && (mx as usize) < mask_width
                    && (my as usize) < mask_height
                    && mask[my as usize * mask_width + mx as usize] != 0 {
                    continue;
                }
                blend_pixel(
                    rgba, width, height,
                    origin_x + mx, origin_y + my,
                    [0.0,0.0,0.0], opacity * 0.72,
                );
            }
        }
    }

    // Always paint the light glyph body last, keeping Bitmap Mono readable.
    let color = [0.94,0.95,0.92];
    for my in 0..mask_height {
        for mx in 0..mask_width {
            if mask[my * mask_width + mx] == 0 { continue; }
            blend_pixel(
                rgba, width, height, origin_x + mx as i32, origin_y + my as i32,
                color, opacity,
            );
        }
    }
}

fn draw_text(rgba: &mut [u8], width: usize, height: usize, cfg: &TextConfig, frame_text: &str) {
    if !cfg.enabled || frame_text.is_empty() || width == 0 || height == 0 { return; }
    // VCR OSD Mono is rendered from its bundled original TTF. Bitmap Mono
    // uses a separate mask-based pass so its light glyph fill remains clear.
    if cfg.font_style == 0 && draw_vcr_font(rgba,width,height,cfg,frame_text) { return; }
    draw_bitmap_text(rgba,width,height,cfg,frame_text);
}
pub fn compose(rgba: &mut [u8], width: usize, height: usize, frame: i64, cfg: &Config) {
    if width == 0 || height == 0 || rgba.len() < width.saturating_mul(height).saturating_mul(4) {
        return;
    }
    if cfg.enabled && cfg.opacity > 0.0001 && cfg.mode != 0 {
        let opacity = clamp01(cfg.opacity);
        let strength = clamp01(cfg.strength);
        if (7..=11).contains(&cfg.mode) {
            // All VHSM source equations run natively; 7 preserves the legacy look,
            // 8-11 select the four distinct reference-screen variants.
            #[cfg(windows)]
            unsafe {
                vhs_native_vhsm_engine(
                    rgba.as_mut_ptr(), width as i32, height as i32,
                    frame.clamp(0, i32::MAX as i64) as i32,
                    cfg.time_seconds, opacity, strength, cfg.mode as i32,
                    cfg.engine_seed, cfg.engine_scale, cfg.engine_drift, cfg.engine_distortion,
                );
            }
        } else if cfg.mode >= 5 {
            // Existing Static Noise 1/2 implementations remain unchanged.
            #[cfg(windows)]
            unsafe {
                vhs_native_static_noise(
                    rgba.as_mut_ptr(), width as i32, height as i32,
                    frame.clamp(0, i32::MAX as i64) as i32,
                    cfg.time_seconds, cfg.mode as i32, opacity, strength,
                );
            }
        } else {
            for y in 0..height {
                // One scanline modulation value per row, not one sine evaluation per pixel.
                let scan = 0.965 + 0.035 * ((y as f32 * 1.7 + frame as f32 * 0.11).sin());
                for x in 0..width {
                    let color = screen_color(cfg.mode, x, y, width, height, frame, strength, scan);
                    blend_pixel(rgba,width,height,x as i32,y as i32,color,opacity);
                }
            }
        }
    }
    if cfg.date_enabled {
        draw_text(rgba,width,height,&cfg.date,&cfg.date_text);
    }
    draw_text(rgba,width,height,&cfg.osd,&cfg.osd.text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn every_vhsm_screen_type_renders_a_distinct_deterministic_frame_and_preserves_alpha() {
        let width = 96usize;
        let height = 64usize;
        let mut outputs = Vec::new();
        for mode in 7u8..=11u8 {
            let mut cfg = Config::default();
            cfg.enabled = true;
            cfg.mode = mode;
            cfg.opacity = 1.0;
            cfg.strength = 1.0;
            cfg.engine_seed = 17.0;
            cfg.engine_scale = 520.0;
            cfg.engine_drift = 0.32;
            cfg.engine_distortion = 0.72;
            cfg.time_seconds = 1.25;
            let mut frame = vec![48u8; width * height * 4];
            for px in frame.chunks_exact_mut(4) { px[3] = 173; }
            let original = frame.clone();
            let mut repeat = frame.clone();
            compose(&mut frame, width, height, 37, &cfg);
            compose(&mut repeat, width, height, 37, &cfg);
            assert_eq!(frame, repeat, "VHSM mode {mode} must be deterministic for the same frame");
            assert!(frame.chunks_exact(4).all(|px| px[3] == 173),
                "VHSM mode {mode} must preserve source alpha");
            assert_ne!(frame, original,
                "VHSM mode {mode} must change source RGB values");
            outputs.push(frame);
        }
        for i in 0..outputs.len() {
            for j in (i + 1)..outputs.len() {
                assert_ne!(outputs[i], outputs[j],
                    "VHSM screen modes {} and {} must not collapse to the same render",
                    i + 7, j + 7);
            }
        }
    }

    #[test]
    fn disabled_screen_is_pixel_exact_bypass() {
        let mut pixels = vec![80u8; 16*12*4];
        let original = pixels.clone();
        compose(&mut pixels,16,12,0,&Config::default());
        assert_eq!(pixels,original);
    }

    #[test]
    fn zero_screen_opacity_preserves_original() {
        let mut cfg = Config::default();
        cfg.enabled = true;
        cfg.opacity = 0.0;
        let mut pixels = vec![90u8; 20*10*4];
        let original = pixels.clone();
        compose(&mut pixels,20,10,4,&cfg);
        assert_eq!(pixels,original);
    }

    #[test]
    fn full_opacity_error_screen_replaces_rgb_but_preserves_alpha() {
        let mut cfg = Config::default();
        cfg.enabled = true;
        cfg.opacity = 1.0;
        cfg.mode = 3;
        let mut pixels = vec![20u8; 96*72*4];
        for p in pixels.chunks_exact_mut(4) { p[3] = 177; }
        compose(&mut pixels,96,72,0,&cfg);
        assert_ne!(&pixels[..96*72*3], &vec![20u8;96*72*3][..]);
        assert!(pixels.chunks_exact(4).all(|p| p[3] == 177));
    }

    #[test]
    fn partial_opacity_blends_over_source() {
        let mut cfg = Config::default();
        cfg.enabled = true;
        cfg.opacity = 0.5;
        cfg.mode = 1;
        let mut pixels = vec![128u8; 4*4*4];
        compose(&mut pixels,4,4,0,&cfg);
        assert_ne!(pixels,vec![128u8;4*4*4]);
        assert!(pixels.chunks_exact(4).all(|p| p[3] == 128));
    }


    #[test]
    fn tv_error_bars_do_not_add_random_white_snow() {
        let mut cfg = Config::default();
        cfg.enabled = true;
        cfg.mode = 3;
        cfg.opacity = 1.0;
        let mut pixels = vec![0u8; 96*72*4];
        for frame in 0..180 {
            pixels.fill(0);
            compose(&mut pixels,96,72,frame,&cfg);
            // Follow the lower-left black reference patch as the test bars roll.
            let roll = ((frame.max(0) as usize / 18) % 72) as usize;
            let y = (70 + 72 - roll) % 72;
            let i = ((y * 96) + 0) * 4;
            assert!(pixels[i] < 3 && pixels[i+1] < 3 && pixels[i+2] < 3);
        }
    }

    #[test]
    fn signal_damage_keeps_its_animated_noise() {
        let mut cfg = Config::default();
        cfg.enabled = true;
        cfg.mode = 4;
        cfg.opacity = 1.0;
        let mut a = vec![0u8; 64*48*4];
        let mut b = a.clone();
        compose(&mut a,64,48,0,&cfg);
        compose(&mut b,64,48,1,&cfg);
        assert_ne!(a,b);
        assert!(a.chunks_exact(4).any(|p| p[0] > 210 && p[1] > 210 && p[2] > 210));
    }

    #[test]
    fn bitmap_mono_keeps_a_light_glyph_body() {
        let mut cfg = Config::default();
        cfg.osd.enabled = true;
        cfg.osd.text = "PLAY".into();
        cfg.osd.font_style = 1;
        cfg.osd.x_percent = 0.0;
        cfg.osd.y_percent = 0.0;
        cfg.osd.opacity = 1.0;
        cfg.osd.outline = 1.0;
        cfg.osd.shadow = 0.0;
        let mut pixels = vec![24u8; 160*32*4];
        compose(&mut pixels,160,32,0,&cfg);
        let light = pixels.chunks_exact(4).filter(|p| p[0] > 210 && p[1] > 210 && p[2] > 200).count();
        assert!(light > 40, "Bitmap Mono should have a readable light glyph body, got {light} pixels");
    }

    #[test]
    fn bitmap_shadow_slider_adds_only_one_controlled_shadow_layer() {
        let mut cfg = Config::default();
        cfg.osd.enabled = true;
        cfg.osd.text = "PLAY".into();
        cfg.osd.font_style = 1;
        cfg.osd.x_percent = 5.0;
        cfg.osd.y_percent = 5.0;
        cfg.osd.opacity = 1.0;
        cfg.osd.outline = 0.0;
        cfg.osd.shadow = 0.0;
        let mut no_shadow = vec![128u8; 160*40*4];
        let mut with_shadow = no_shadow.clone();
        compose(&mut no_shadow,160,40,0,&cfg);
        cfg.osd.shadow = 1.0;
        compose(&mut with_shadow,160,40,0,&cfg);
        let dark_without = no_shadow.chunks_exact(4).filter(|p| p[0] < 100).count();
        let dark_with = with_shadow.chunks_exact(4).filter(|p| p[0] < 100).count();
        assert!(dark_with > dark_without, "Shadow slider must add a single controllable shadow layer");
    }

    #[test]
    fn text_overlay_changes_only_its_glyph_pixels() {
        let mut cfg = Config::default();
        cfg.osd.enabled = true;
        cfg.osd.text = "PLAY".into();
        cfg.osd.x_percent = 0.0;
        cfg.osd.y_percent = 0.0;
        cfg.osd.opacity = 1.0;
        cfg.osd.shadow = 0.0;
        let mut pixels = vec![0u8; 120*24*4];
        compose(&mut pixels,120,24,0,&cfg);
        assert!(pixels.chunks_exact(4).filter(|p| p[0] > 200).count() > 10);
    }

    #[cfg(windows)]
    #[cfg(windows)]
    #[test]
    fn vhsm_color_static_waves_renders_and_preserves_alpha() {
        let mut cfg = Config::default();
        cfg.enabled = true;
        cfg.mode = 7;
        cfg.opacity = 1.0;
        cfg.strength = 1.0;
        cfg.time_seconds = 1.25;
        let mut pixels = vec![80u8; 96 * 64 * 4];
        for pixel in pixels.chunks_exact_mut(4) { pixel[3] = 173; }
        compose(&mut pixels, 96, 64, 30, &cfg);
        assert!(
            pixels.chunks_exact(4).any(|p| p[0] != 80 || p[1] != 80 || p[2] != 80),
            "VHSM screen type must render generated color static"
        );
        assert!(pixels.chunks_exact(4).all(|p| p[3] == 173), "source alpha must be preserved");
    }

    #[test]
    fn static_noise_1_is_animated_grayscale_and_preserves_alpha() {
        let mut cfg = Config::default();
        cfg.enabled = true;
        cfg.mode = 5;
        cfg.opacity = 1.0;
        cfg.time_seconds = 0.0;
        let width = 128usize;
        let height = 72usize;
        let mut first = vec![40u8; width * height * 4];
        for p in first.chunks_exact_mut(4) { p[3] = 177; }
        let mut second = first.clone();
        compose(&mut first, width, height, 30, &cfg);
        cfg.time_seconds += 1.0 / 30.0;
        compose(&mut second, width, height, 31, &cfg);
        assert_ne!(first, second, "Static Noise 1 must update between rendered frames");
        let mut levels = [false; 256];
        for p in first.chunks_exact(4) { levels[p[0] as usize] = true; }
        assert!(levels.iter().filter(|used| **used).count() > 32,
            "Static Noise 1 must not collapse to a flat black frame at time zero");
        assert!(first.chunks_exact(4).all(|p| p[0] == p[1] && p[1] == p[2]),
            "Static Noise 1 must preserve the source shader's monochrome output");
        assert!(first.chunks_exact(4).all(|p| p[3] == 177),
            "Static Noise 1 must preserve alpha");
    }

    #[cfg(windows)]
    #[test]
    fn static_noise_2_is_animated_grayscale_and_preserves_alpha() {
        let mut cfg = Config::default();
        cfg.enabled = true;
        cfg.mode = 6;
        cfg.opacity = 1.0;
        cfg.time_seconds = 0.0;
        let width = 128usize;
        let height = 72usize;
        let mut first = vec![40u8; width * height * 4];
        for p in first.chunks_exact_mut(4) { p[3] = 177; }
        let mut second = first.clone();
        compose(&mut first, width, height, 69, &cfg);
        cfg.time_seconds += 0.15;
        compose(&mut second, width, height, 73, &cfg);
        assert_ne!(first, second, "Static Noise 2 must evolve with its shader time uniform");
        let mut levels = [false; 256];
        for p in first.chunks_exact(4) { levels[p[0] as usize] = true; }
        assert!(levels.iter().filter(|used| **used).count() > 32,
            "Static Noise 2 must not collapse to a flat black frame at time zero");
        assert!(first.chunks_exact(4).all(|p| p[0] == p[1] && p[1] == p[2]),
            "Static Noise 2 must preserve the source shader's monochrome output");
        assert!(first.chunks_exact(4).all(|p| p[3] == 177),
            "Static Noise 2 must preserve alpha");
    }


}
