#!/usr/bin/env python3
"""Patch pinned ntsc-rs with VHS.M-native controls and VHS6RIFT-style effects."""
from pathlib import Path

def replace_once(source, old, new, label):
    count = source.count(old)
    if count != 1:
        raise RuntimeError(f"{label}: expected one match, found {count}")
    return source.replace(old, new, 1)

std_path = Path("Vendor/ntsc-rs/crates/ntscrs/src/settings/standard.rs")
easy_path = Path("Vendor/ntsc-rs/crates/ntscrs/src/settings/easy.rs")
ntsc_path = Path("Vendor/ntsc-rs/crates/ntscrs/src/ntsc.rs")
std = std_path.read_text(encoding="utf-8")

std = replace_once(std, '''pub struct HeadSwitchingSettings {
    pub height: i32,
    pub offset: i32,
    pub horiz_shift: f32,
    #[settings_block]
    pub mid_line: Option<HeadSwitchingMidLineSettings>,
}''', '''pub struct HeadSwitchingSettings {
    pub height: i32,
    pub offset: i32,
    pub horiz_shift: f32,
    pub amount: f32,
    #[settings_block]
    pub mid_line: Option<HeadSwitchingMidLineSettings>,
}''', "head-switching amount field")
std = replace_once(std, '''            horiz_shift: 72.0,
            mid_line: Some(HeadSwitchingMidLineSettings::default()),''', '''            horiz_shift: 72.0,
            amount: 0.65,
            mid_line: Some(HeadSwitchingMidLineSettings::default()),''', "head-switching amount default")
std = replace_once(std, '''    pub const HEAD_SWITCHING_HORIZONTAL_SHIFT: NtscSettingID = setting_id!(14, "head_switching_horizontal_shift", head_switching.settings.horiz_shift);''', '''    pub const HEAD_SWITCHING_HORIZONTAL_SHIFT: NtscSettingID = setting_id!(14, "head_switching_horizontal_shift", head_switching.settings.horiz_shift);
    pub const HEAD_SWITCHING_AMOUNT: NtscSettingID = setting_id!(62, "head_switching_amount", head_switching.settings.amount);''', "head-switching amount ID")
std = replace_once(std, '''    pub const SCALE_SETTINGS: NtscSettingID = setting_id!(61, "scale_settings", scale.enabled);''', '''    pub const SCALE_SETTINGS: NtscSettingID = setting_id!(61, "scale_settings", scale.enabled);
    pub const CHROMA_SNOW: NtscSettingID = setting_id!(63, "chroma_snow", chroma_snow.enabled);
    pub const CHROMA_SNOW_INTENSITY: NtscSettingID = setting_id!(64, "chroma_snow_intensity", chroma_snow.settings.intensity);''', "chroma snow IDs")
std = replace_once(std, '''impl Default for TrackingNoiseSettings {
    fn default() -> Self {
        Self {
            height: 12,
            wave_intensity: 15.0,
            snow_intensity: 0.025,
            snow_anisotropy: 0.25,
            noise_intensity: 0.25,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RingingSettings''', '''impl Default for TrackingNoiseSettings {
    fn default() -> Self {
        Self {
            height: 12,
            wave_intensity: 15.0,
            snow_intensity: 0.025,
            snow_anisotropy: 0.25,
            noise_intensity: 0.25,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChromaSnowSettings {
    pub intensity: f32,
}

impl Default for ChromaSnowSettings {
    fn default() -> Self {
        Self { intensity: 0.0 }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RingingSettings''', "chroma snow struct")
std = replace_once(std, '''    #[settings_block]
    pub chroma_noise: Option<FbmNoiseSettings>,
    pub snow_intensity: f32,''', '''    #[settings_block]
    pub chroma_noise: Option<FbmNoiseSettings>,
    #[settings_block]
    pub chroma_snow: Option<ChromaSnowSettings>,
    pub snow_intensity: f32,''', "chroma snow field")
std = replace_once(std, '''            chroma_noise: Some(FbmNoiseSettings {
                frequency: 0.05,
                intensity: 0.1,
                detail: 2,
            }),
            chroma_phase_noise_intensity: 0.001,''', '''            chroma_noise: Some(FbmNoiseSettings {
                frequency: 0.05,
                intensity: 0.1,
                detail: 2,
            }),
            chroma_snow: Some(ChromaSnowSettings::default()),
            chroma_phase_noise_intensity: 0.001,''', "chroma snow default")
std = replace_once(std, '''                            kind: SettingKind::IntRange { range: 0..=24 },
                            id: setting_id::HEAD_SWITCHING_HEIGHT,''', '''                            kind: SettingKind::IntRange { range: 0..=60 },
                            id: setting_id::HEAD_SWITCHING_HEIGHT,''', "head-switching height range")
std = replace_once(std, '''                            id: setting_id::HEAD_SWITCHING_HEIGHT,
                        },
                        SettingDescriptor {
                            label: "Offset",''', '''                            id: setting_id::HEAD_SWITCHING_HEIGHT,
                        },
                        SettingDescriptor {
                            label: "Amount",
                            description: Some("Strength of the bottom head-switch distortion and monochrome static."),
                            kind: SettingKind::Percentage { logarithmic: false },
                            id: setting_id::HEAD_SWITCHING_AMOUNT,
                        },
                        SettingDescriptor {
                            label: "Offset",''', "head-switching amount descriptor")
std = replace_once(std, '''                            kind: SettingKind::IntRange { range: 0..=120 },
                            id: setting_id::TRACKING_NOISE_HEIGHT,''', '''                            kind: SettingKind::IntRange { range: 0..=32768 },
                            id: setting_id::TRACKING_NOISE_HEIGHT,''', "tracking error height range")
std = replace_once(std, '''            SettingDescriptor {
                label: "Chroma noise",
                description: Some("Noise applied to the chrominance (color) signal."),
                kind: SettingKind::Group {
                    children: vec![
                        SettingDescriptor {
                            label: "Intensity",
                            description: Some("Intensity of the noise."),
                            kind: SettingKind::Percentage { logarithmic: true },
                            id: setting_id::CHROMA_NOISE_INTENSITY,
                        },
                        SettingDescriptor {
                            label: "Frequency",
                            description: Some("Base wavelength, in pixels, of the noise."),
                            kind: SettingKind::FloatRange {
                                range: 0.0..=0.5,
                                logarithmic: false,
                            },
                            id: setting_id::CHROMA_NOISE_FREQUENCY,
                        },
                        SettingDescriptor {
                            label: "Detail",
                            description: Some("Octaves of noise."),
                            kind: SettingKind::IntRange { range: 1..=5 },
                            id: setting_id::CHROMA_NOISE_DETAIL,
                        },
                    ],
                },
                id: setting_id::CHROMA_NOISE,
            },''', '''            SettingDescriptor {
                label: "Chroma noise",
                description: Some("Noise applied to the chrominance (color) signal."),
                kind: SettingKind::Group {
                    children: vec![
                        SettingDescriptor {
                            label: "Intensity",
                            description: Some("Intensity of the noise."),
                            kind: SettingKind::Percentage { logarithmic: true },
                            id: setting_id::CHROMA_NOISE_INTENSITY,
                        },
                        SettingDescriptor {
                            label: "Frequency",
                            description: Some("Base wavelength, in pixels, of the noise."),
                            kind: SettingKind::FloatRange {
                                range: 0.0..=0.5,
                                logarithmic: false,
                            },
                            id: setting_id::CHROMA_NOISE_FREQUENCY,
                        },
                        SettingDescriptor {
                            label: "Detail",
                            description: Some("Octaves of noise."),
                            kind: SettingKind::IntRange { range: 1..=5 },
                            id: setting_id::CHROMA_NOISE_DETAIL,
                        },
                    ],
                },
                id: setting_id::CHROMA_NOISE,
            },
            SettingDescriptor {
                label: "Chroma color static",
                description: Some("A separate high-intensity colored static layer. Enable it independently from ordinary Chroma Noise."),
                kind: SettingKind::Group {
                    children: vec![
                        SettingDescriptor {
                            label: "Intensity",
                            description: Some("Strength of the colored static across the chrominance channels."),
                            kind: SettingKind::Percentage { logarithmic: false },
                            id: setting_id::CHROMA_SNOW_INTENSITY,
                        },
                    ],
                },
                id: setting_id::CHROMA_SNOW,
            },''', "chroma color static descriptor")

std = replace_once(std, '''                horiz_shift: 6.0,
                mid_line: SettingsBlock {''', '''                horiz_shift: 6.0,
                amount: 0.65,
                mid_line: SettingsBlock {''', "legacy head-switching initializer")
std_path.write_text(std, encoding="utf-8", newline="\n")

easy = easy_path.read_text(encoding="utf-8")
easy = replace_once(easy,
'''        ChromaDemodulationFilter, ChromaLowpass, FbmNoiseSettings, FilterType,''',
'''        ChromaDemodulationFilter, ChromaLowpass, ChromaSnowSettings, FbmNoiseSettings, FilterType,''',
"easy ChromaSnowSettings import")
easy = replace_once(easy, '''                    horiz_shift: easy_settings.vhs_settings.settings.head_switching * 8.0,
                    mid_line: SettingsBlock {''', '''                    horiz_shift: easy_settings.vhs_settings.settings.head_switching * 8.0,
                    amount: 0.65,
                    mid_line: SettingsBlock {''', "easy head-switching initializer")
easy = replace_once(easy,
'''            luma_noise: easy_settings.luma_noise.clone(),
            chroma_noise: easy_settings.chroma_noise.clone(),
            snow_intensity: easy_settings.snow,''',
'''            luma_noise: easy_settings.luma_noise.clone(),
            chroma_noise: easy_settings.chroma_noise.clone(),
            chroma_snow: SettingsBlock {
                enabled: false,
                settings: ChromaSnowSettings { intensity: 0.0 },
            },
            snow_intensity: easy_settings.snow,''',
"easy Chroma color static initializer")
easy_path.write_text(easy, encoding="utf-8", newline="\n")

ntsc = ntsc_path.read_text(encoding="utf-8")

# A maximum Noise intensity must be capable of replacing the image with static,
# rather than merely applying a weak additive overlay.
ntsc = replace_once(ntsc, '''/// Add gradient noise to an NTSC-encoded (composite) signal.
fn composite_noise(yiq: &mut YiqView, info: &CommonInfo, noise_settings: &FbmNoiseSettings) {''', '''/// Replace a complete signal plane with frame-varying static at full intensity.
fn full_frame_static(
    plane: &mut [f32],
    width: usize,
    info: &CommonInfo,
    noise_seed: u64,
    luma_plane: bool,
) {
    let seeder = Seeder::new(info.seed).mix(noise_seed).mix(info.frame_num);
    ZipChunks::new([plane], width).par_for_each(|index, [row]| {
        let mut rng = Xoshiro256PlusPlus::seed_from_u64(seeder.clone().mix(index).finalize());
        for sample in row.iter_mut() {
            *sample = if luma_plane {
                rng.random::<f32>()
            } else {
                rng.random_range(-0.5..0.5)
            };
        }
    });
}

/// Add gradient noise to an NTSC-encoded (composite) signal.
fn composite_noise(yiq: &mut YiqView, info: &CommonInfo, noise_settings: &FbmNoiseSettings) {''', "full-frame static helper")

ntsc = replace_once(ntsc, '''fn composite_noise(yiq: &mut YiqView, info: &CommonInfo, noise_settings: &FbmNoiseSettings) {
    let width = yiq.dimensions.0;
    let seeder = Seeder::new(info.seed)''', '''fn composite_noise(yiq: &mut YiqView, info: &CommonInfo, noise_settings: &FbmNoiseSettings) {
    let width = yiq.dimensions.0;
    if noise_settings.intensity >= 0.999 {
        full_frame_static(yiq.y, width, info, noise_seeds::VIDEO_COMPOSITE, true);
        return;
    }
    let seeder = Seeder::new(info.seed)''', "composite noise maximum")

ntsc = replace_once(ntsc, '''fn plane_noise(
    plane: &mut [f32],
    width: usize,
    info: &CommonInfo,
    settings: &FbmNoiseSettings,
    noise_seed: u64,
) {
    let seeder = Seeder::new(info.seed).mix(noise_seed).mix(info.frame_num);''', '''fn plane_noise(
    plane: &mut [f32],
    width: usize,
    info: &CommonInfo,
    settings: &FbmNoiseSettings,
    noise_seed: u64,
) {
    if settings.intensity >= 0.999 {
        full_frame_static(
            plane,
            width,
            info,
            noise_seed,
            noise_seed == noise_seeds::VIDEO_LUMA,
        );
        return;
    }
    let seeder = Seeder::new(info.seed).mix(noise_seed).mix(info.frame_num);''', "plane noise maximum")

ntsc = replace_once(ntsc, '''        if let Some(chroma_noise_settings) = &self.chroma_noise {
            plane_noise(
                yiq.i,
                yiq.dimensions.0,
                &info,
                chroma_noise_settings,
                noise_seeds::VIDEO_CHROMA_I,
            );''', '''        if let Some(chroma_noise_settings) = &self.chroma_noise {
            if chroma_noise_settings.intensity >= 0.999 {
                // At full Chroma Noise, remove the luminance image too so the
                // result becomes full-frame colored static, not just color specks.
                full_frame_static(
                    yiq.y,
                    yiq.dimensions.0,
                    &info,
                    noise_seeds::VIDEO_LUMA,
                    true,
                );
            }
            plane_noise(
                yiq.i,
                yiq.dimensions.0,
                &info,
                chroma_noise_settings,
                noise_seeds::VIDEO_CHROMA_I,
            );''', "full-frame chroma noise")

ntsc = replace_once(ntsc, '''    pub const VIDEO_CHROMA_I: u64 = 1;
    pub const VIDEO_CHROMA_Q: u64 = 9;
    pub const VIDEO_LUMA: u64 = 10;''', '''    pub const VIDEO_CHROMA_I: u64 = 1;
    pub const VIDEO_CHROMA_Q: u64 = 9;
    pub const VIDEO_LUMA: u64 = 10;
    pub const CHROMA_STATIC_I: u64 = 11;
    pub const CHROMA_STATIC_Q: u64 = 12;''', "chroma static seeds")
ntsc = replace_once(ntsc, '''            settings.frequency / info.horizontal_scale,
            settings.intensity,
            settings.detail.try_into().unwrap_or_default(),''', '''            settings.frequency / info.horizontal_scale,
            settings.intensity * 4.0,
            settings.detail.try_into().unwrap_or_default(),''', "luma/chroma plane noise headroom")
ntsc = replace_once(ntsc, '''    });
}

/// Emulate timing error in the chrominance carrier for a single line.''', '''    });
}

/// Apply independent noise to the I/Q planes for a separate saturated color-static layer.
fn chroma_color_static(yiq: &mut YiqView, info: &CommonInfo, intensity: f32) {
    if intensity <= 0.0 {
        return;
    }
    let settings = FbmNoiseSettings {
        frequency: 0.5,
        intensity,
        detail: 4,
    };
    plane_noise(yiq.i, yiq.dimensions.0, info, &settings, noise_seeds::CHROMA_STATIC_I);
    plane_noise(yiq.q, yiq.dimensions.0, info, &settings, noise_seeds::CHROMA_STATIC_Q);
}

/// Emulate timing error in the chrominance carrier for a single line.''', "chroma color static processor")
ntsc = replace_once(ntsc, '''            snow(yiq, &info, self.snow_intensity * 0.01, self.snow_anisotropy);''', '''            snow(yiq, &info, self.snow_intensity * 0.01, self.snow_anisotropy);''', "global snow normalization")

# At maximum global Snow, fill the complete luminance plane with deterministic
# frame-varying static. Keep the upstream transient/speckle algorithm below max.
ntsc = replace_once(ntsc, '''fn snow(yiq: &mut YiqView, info: &CommonInfo, intensity: f32, anisotropy: f32) {
    let seeder = Seeder::new(info.seed)
        .mix(noise_seeds::SNOW)
        .mix(info.frame_num);''', '''fn snow(yiq: &mut YiqView, info: &CommonInfo, intensity: f32, anisotropy: f32) {
    if intensity >= 0.999 {
        let seeder = Seeder::new(info.seed)
            .mix(noise_seeds::SNOW)
            .mix(info.frame_num);
        ZipChunks::new([yiq.y], yiq.dimensions.0).par_for_each(|index, [row]| {
            let mut rng = Xoshiro256PlusPlus::seed_from_u64(seeder.clone().mix(index).finalize());
            for sample in row.iter_mut() {
                *sample = rng.random::<f32>();
            }
        });
        return;
    }

    let seeder = Seeder::new(info.seed)
        .mix(noise_seeds::SNOW)
        .mix(info.frame_num);''', "full-frame snow at maximum")

# Clamp Tracking Error's effective line count to the actual frame height, so
# full-frame coverage also reaches full wave/noise/snow intensity.
ntsc = replace_once(ntsc, '''    let num_rows = (num_rows as f32 * info.vertical_scale).round() as usize;
    let width = yiq.dimensions.0;
    let height = yiq.num_rows();

    let mut seeder = Seeder::new(info.seed)''', '''    let requested_rows = (num_rows as f32 * info.vertical_scale).round() as usize;
    let width = yiq.dimensions.0;
    let height = yiq.num_rows();
    let num_rows = requested_rows.min(height);

    let mut seeder = Seeder::new(info.seed)''', "tracking error requested height")
ntsc = replace_once(ntsc, '''    let start_row = height.max(num_rows) - num_rows;
    let cut_off_rows = num_rows.saturating_sub(height);
    let affected_rows = &mut yiq.y[start_row * width..];''', '''    let start_row = height - num_rows;
    let cut_off_rows = 0;
    let affected_rows = &mut yiq.y[start_row * width..];''', "tracking error full-frame row range")
ntsc = replace_once(ntsc, '''    shift: f32,
    mid_line: Option<&HeadSwitchingMidLineSettings>,
) {
    let num_rows = (num_rows as f32 * info.vertical_scale).round() as usize;''', '''    shift: f32,
    amount: f32,
    mid_line: Option<&HeadSwitchingMidLineSettings>,
) {
    let num_rows = (num_rows as f32 * info.vertical_scale).round() as usize;''', "head-switching amount argument")
ntsc = replace_once(ntsc, '''        let row_shift = shift * ((index + offset) as f32 / num_rows as f32).powf(1.5);''', '''        let switch_factor = (num_affected_rows.saturating_sub(index) as f32
            / num_affected_rows.max(1) as f32).clamp(0.0, 1.0);
        let row_shift = shift * amount.clamp(0.0, 1.0) * switch_factor.powf(2.0);''', "head-switching displacement amount")
ntsc = replace_once(ntsc, '''        } else {
            shift_row(
                row,
                noisy_shift,
                BoundaryHandling::Constant(0.0),
                info.level,
            );
        }
    });
}

/// Helper function for generating "snow"/transient speckles.''', '''        } else {
            shift_row(
                row,
                noisy_shift,
                BoundaryHandling::Constant(0.0),
                info.level,
            );
        }

        // VHS6RIFT-style head-switch static: monochrome speckles rise toward
        // the bottom of the affected band instead of rendering as a bare line.
        if amount > 0.0 && switch_factor > 0.0 {
            let threshold = 1.0 - switch_factor * amount.clamp(0.0, 1.0) * 0.7;
            let mut static_rng = Xoshiro256PlusPlus::seed_from_u64(
                seeder.clone().mix(index as u64).mix(0x4845414453574954u64).finalize(),
            );
            for sample in row.iter_mut() {
                let static_value = static_rng.random::<f32>();
                if static_value > threshold {
                    *sample = static_value;
                }
            }
        }
    });
}

/// Helper function for generating "snow"/transient speckles.''', "head-switching noise band")
ntsc = replace_once(ntsc, '''            horiz_shift,
            mid_line,
        }) = &self.head_switching''', '''            horiz_shift,
            amount,
            mid_line,
        }) = &self.head_switching''', "head-switching settings destructure")
ntsc = replace_once(ntsc, '''                *horiz_shift,
                mid_line.as_ref(),''', '''                *horiz_shift,
                *amount,
                mid_line.as_ref(),''', "head-switching amount call")
ntsc = replace_once(ntsc, '''        if let Some(chroma_noise_settings) = &self.chroma_noise {
            plane_noise(
                yiq.i,
                yiq.dimensions.0,
                &info,
                chroma_noise_settings,
                noise_seeds::VIDEO_CHROMA_I,
            );
            plane_noise(
                yiq.q,
                yiq.dimensions.0,
                &info,
                chroma_noise_settings,
                noise_seeds::VIDEO_CHROMA_Q,
            );
        }

        if self.chroma_phase_error > 0.0 {''', '''        if let Some(chroma_noise_settings) = &self.chroma_noise {
            plane_noise(
                yiq.i,
                yiq.dimensions.0,
                &info,
                chroma_noise_settings,
                noise_seeds::VIDEO_CHROMA_I,
            );
            plane_noise(
                yiq.q,
                yiq.dimensions.0,
                &info,
                chroma_noise_settings,
                noise_seeds::VIDEO_CHROMA_Q,
            );
        }

        if let Some(chroma_snow_settings) = &self.chroma_snow {
            chroma_color_static(yiq, &info, chroma_snow_settings.intensity);
        }

        if self.chroma_phase_error > 0.0 {''', "render color static")

ntsc_path.write_text(ntsc, encoding="utf-8", newline="\n")
print("Patched Head Switching, Tracking Error, global snow and separate Chroma color static.")
