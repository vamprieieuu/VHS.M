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

std = replace_once(std, '''impl SettingsEnum for UseField {}''', '''impl SettingsEnum for UseField {}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TryFromPrimitive, IntoPrimitive)]
pub enum HeadSwitchingDirection {
    BottomToTop = 0,
    TopToBottom,
    LeftToRight,
    RightToLeft,
}
impl SettingsEnum for HeadSwitchingDirection {}''', "head-switching direction enum")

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
    pub position_y: f32,
    pub direction: HeadSwitchingDirection,
    #[settings_block]
    pub mid_line: Option<HeadSwitchingMidLineSettings>,
}''', "head-switching amount field")
std = replace_once(std, '''            horiz_shift: 72.0,
            mid_line: Some(HeadSwitchingMidLineSettings::default()),''', '''            horiz_shift: 72.0,
            position_y: 1.0,
            direction: HeadSwitchingDirection::BottomToTop,
            mid_line: Some(HeadSwitchingMidLineSettings::default()),''', "head-switching amount default")
std = replace_once(std, '''    pub const HEAD_SWITCHING_HORIZONTAL_SHIFT: NtscSettingID = setting_id!(14, "head_switching_horizontal_shift", head_switching.settings.horiz_shift);''', '''    pub const HEAD_SWITCHING_HORIZONTAL_SHIFT: NtscSettingID = setting_id!(14, "head_switching_horizontal_shift", head_switching.settings.horiz_shift);
    pub const HEAD_SWITCHING_POSITION_Y: NtscSettingID = setting_id!(65, "head_switching_position_y", head_switching.settings.position_y);
    pub const HEAD_SWITCHING_DIRECTION: NtscSettingID = setting_id!(66, "head_switching_direction", head_switching.settings.direction);''', "head-switching amount ID")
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
                            id: setting_id::HEAD_SWITCHING_HEIGHT,''', '''                            kind: SettingKind::IntRange { range: 0..=8192 },
                            id: setting_id::HEAD_SWITCHING_HEIGHT,''', "head-switching height range")
std = replace_once(std, '''                            id: setting_id::HEAD_SWITCHING_HEIGHT,
                        },
                        SettingDescriptor {
                            label: "Offset",''', '''                            id: setting_id::HEAD_SWITCHING_HEIGHT,
                        },
                        SettingDescriptor {
                            label: "Position Y",
                            description: Some("Vertical location of the head-switching band. 0 is top; 100 is bottom."),
                            kind: SettingKind::Percentage { logarithmic: false },
                            id: setting_id::HEAD_SWITCHING_POSITION_Y,
                        },
                        SettingDescriptor {
                            label: "DSP Direction",
                            description: Some("Choose the direction in which the head-switching band travels."),
                            kind: SettingKind::Enumeration {
                                options: vec![
                                    MenuItem { label: "Bottom to Top", description: None, index: 0 },
                                    MenuItem { label: "Top to Bottom", description: None, index: 1 },
                                    MenuItem { label: "Left to Right", description: None, index: 2 },
                                    MenuItem { label: "Right to Left", description: None, index: 3 },
                                ],
                            },
                            id: setting_id::HEAD_SWITCHING_DIRECTION,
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
                position_y: 1.0,
                direction: HeadSwitchingDirection::BottomToTop,
                mid_line: SettingsBlock {''', "legacy head-switching initializer")
std_path.write_text(std, encoding="utf-8", newline="\n")

easy = easy_path.read_text(encoding="utf-8")
easy = replace_once(easy,
'''        ChromaDemodulationFilter, ChromaLowpass, FbmNoiseSettings, FilterType,''',
'''        ChromaDemodulationFilter, ChromaLowpass, ChromaSnowSettings, FbmNoiseSettings, FilterType, HeadSwitchingDirection,''',
"easy ChromaSnowSettings import")
easy = replace_once(easy, '''                    horiz_shift: easy_settings.vhs_settings.settings.head_switching * 8.0,
                    mid_line: SettingsBlock {''', '''                    horiz_shift: easy_settings.vhs_settings.settings.head_switching * 8.0,
                    position_y: 1.0,
                    direction: HeadSwitchingDirection::BottomToTop,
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


ntsc = replace_once(ntsc, '''fn head_switching(
    yiq: &mut YiqView,
    info: &CommonInfo,
    num_rows: usize,
    offset: usize,
    shift: f32,
    mid_line: Option<&HeadSwitchingMidLineSettings>,
) {
    let num_rows = (num_rows as f32 * info.vertical_scale).round() as usize;
    let offset = (offset as f32 * info.vertical_scale).round() as usize;
    if offset > num_rows {
        return;
    }
    let num_affected_rows = num_rows - offset;

    let width = yiq.dimensions.0;
    let height = yiq.num_rows();
    // Handle cases where the number of affected rows exceeds the number of actual rows in the image
    let start_row = height.max(num_affected_rows) - num_affected_rows;
    let affected_rows = &mut yiq.y[start_row * width..];
    let scratch = &mut yiq.scratch[start_row * width..];
    let cut_off_rows = num_affected_rows.saturating_sub(height);

    let seeder = Seeder::new(info.seed)
        .mix(noise_seeds::HEAD_SWITCHING)
        .mix(info.frame_num);

    ZipChunks::new([affected_rows, scratch], width).par_for_each(|index, [row, scratch]| {
        let index = num_affected_rows - (index + cut_off_rows);
        let row_shift = shift * ((index + offset) as f32 / num_rows as f32).powf(1.5);
        let noisy_shift = (row_shift + (seeder.clone().mix(index).finalize::<f32>() - 0.5))
            * info.horizontal_scale;

        if index == num_affected_rows
            && let Some(mid_line) = mid_line
        {
            // Shift the entire row, but only copy back a portion of it.
            shift_row_to(
                row,
                scratch,
                noisy_shift,
                BoundaryHandling::Constant(0.0),
                info.level,
            );

            let seeder = Seeder::new(info.seed)
                .mix(noise_seeds::HEAD_SWITCHING_MID_LINE_JITTER)
                .mix(info.frame_num);

            // Average two random numbers to bias the result towards the middle
            let jitter_rand = (seeder.clone().mix(0).finalize::<f32>()
                + seeder.clone().mix(1).finalize::<f32>())
                * 0.5;
            let jitter = (jitter_rand - 0.5) * mid_line.jitter;

            let copy_start = (width as f32 * (mid_line.position + jitter)) as usize;
            if copy_start > width {
                return;
            }
            row[copy_start..].copy_from_slice(&scratch[copy_start..]);

            // Add a transient where the head switch is supposed to start
            let transient_intensity = (seeder.clone().mix(0).finalize::<f32>() + 0.5) * 0.5;
            let transient_len = 16.0 * info.horizontal_scale;

            for i in copy_start..(copy_start + transient_len.ceil() as usize).min(width) {
                let x = (i - copy_start) as f32;
                row[i] += (1.0 - (x / transient_len)).powi(3) * transient_intensity;
            }
        } else {
            shift_row(
                row,
                noisy_shift,
                BoundaryHandling::Constant(0.0),
                info.level,
            );
        }
    });
}''', '''fn head_switching(
    yiq: &mut YiqView,
    info: &CommonInfo,
    num_rows: usize,
    offset: usize,
    shift: f32,
    position_y: f32,
    mid_line: Option<&HeadSwitchingMidLineSettings>,
    direction: HeadSwitchingDirection,
) {
    // Rotate/flip only the signal entering this original Head Switching pass.
    // All other Tape, Glitch and CRT processing keeps the normal frame orientation.
    if direction != HeadSwitchingDirection::BottomToTop {
        let width = yiq.dimensions.0;
        let height = yiq.num_rows();
        let horizontal = matches!(direction, HeadSwitchingDirection::LeftToRight | HeadSwitchingDirection::RightToLeft);
        let (rot_width, rot_height) = if horizontal { (height, width) } else { (width, height) };
        let count = width * height;
        let mut rotated_y = vec![0.0f32; count];
        let mut rotated_i = vec![0.0f32; count];
        let mut rotated_q = vec![0.0f32; count];
        let mut rotated_scratch = vec![0.0f32; count];
        for y in 0..height {
            for x in 0..width {
                let (rx, ry) = match direction {
                    HeadSwitchingDirection::TopToBottom => (x, height - 1 - y),
                    HeadSwitchingDirection::LeftToRight => (y, width - 1 - x),
                    HeadSwitchingDirection::RightToLeft => (height - 1 - y, x),
                    HeadSwitchingDirection::BottomToTop => (x, y),
                };
                let src = y * width + x;
                let dst = ry * rot_width + rx;
                rotated_y[dst] = yiq.y[src];
                rotated_i[dst] = yiq.i[src];
                rotated_q[dst] = yiq.q[src];
            }
        }
        let mut rotated_view = YiqView {
            y: &mut rotated_y,
            i: &mut rotated_i,
            q: &mut rotated_q,
            scratch: &mut rotated_scratch,
            dimensions: (rot_width, rot_height),
            field: YiqField::Both,
        };
        let rotated_info = CommonInfo {
            level: info.level,
            seed: info.seed,
            frame_num: info.frame_num,
            horizontal_scale: if horizontal { info.vertical_scale } else { info.horizontal_scale },
            vertical_scale: if horizontal { info.horizontal_scale } else { info.vertical_scale },
        };
        head_switching(
            &mut rotated_view, &rotated_info, num_rows, offset, shift,
            position_y,
            mid_line, HeadSwitchingDirection::BottomToTop,
        );
        drop(rotated_view);
        for y in 0..height {
            for x in 0..width {
                let (rx, ry) = match direction {
                    HeadSwitchingDirection::TopToBottom => (x, height - 1 - y),
                    HeadSwitchingDirection::LeftToRight => (y, width - 1 - x),
                    HeadSwitchingDirection::RightToLeft => (height - 1 - y, x),
                    HeadSwitchingDirection::BottomToTop => (x, y),
                };
                yiq.y[y * width + x] = rotated_y[ry * rot_width + rx];
            }
        }
        return;
    }
    let num_rows = (num_rows as f32 * info.vertical_scale).round() as usize;
    let offset = (offset as f32 * info.vertical_scale).round() as usize;
    if offset > num_rows {
        return;
    }
    let num_affected_rows = num_rows - offset;

    let width = yiq.dimensions.0;
    let height = yiq.num_rows();
    // Handle cases where the number of affected rows exceeds the number of actual rows in the image
    let original_start_row = height.max(num_affected_rows) - num_affected_rows;
    let vertical_room = height.saturating_sub(num_affected_rows.min(height));
    let y_offset = (vertical_room as f32 * (1.0 - position_y.clamp(0.0, 1.0))).round() as usize;
    let start_row = original_start_row.saturating_sub(y_offset).min(height);
    let end_row = (start_row + num_affected_rows.min(height)).min(height);
    let start = start_row * width;
    let end = end_row * width;
    let affected_rows = &mut yiq.y[start..end];
    let scratch = &mut yiq.scratch[start..end];
    let cut_off_rows = num_affected_rows.saturating_sub(height);

    let seeder = Seeder::new(info.seed)
        .mix(noise_seeds::HEAD_SWITCHING)
        .mix(info.frame_num);

    ZipChunks::new([affected_rows, scratch], width).par_for_each(|index, [row, scratch]| {
        let index = num_affected_rows - (index + cut_off_rows);
        let row_shift = shift * ((index + offset) as f32 / num_rows as f32).powf(1.5);
        // Preserve the original head-switch displacement and add a moving,
        // frame-randomized sine wave to the tape edge. The phase and frequency
        // are re-seeded per frame so the head band wanders instead of wiping
        // the image along a fixed straight line.
        let wave_seed = Seeder::new(info.seed)
            .mix(noise_seeds::HEAD_SWITCHING)
            .mix(0x57415645u64);
        let wave_phase = wave_seed.clone().mix(0).finalize::<f32>()
            * std::f32::consts::TAU;
        let wave_rate = 0.75
            + wave_seed.clone().mix(1).finalize::<f32>() * 2.25;
        let wave_speed = 0.65
            + wave_seed.clone().mix(2).finalize::<f32>() * 1.55;
        let wave_time = info.frame_num as f32 * wave_speed * 0.08;
        let wave = ((index as f32 / num_rows.max(1) as f32)
            * std::f32::consts::TAU * wave_rate + wave_phase + wave_time).sin()
            * shift.abs() * 0.22;
        let noisy_shift = (row_shift + wave
            + (seeder.clone().mix(index).finalize::<f32>() - 0.5))
            * info.horizontal_scale;

        if index == num_affected_rows
            && let Some(mid_line) = mid_line
        {
            // Shift the entire row, but only copy back a portion of it.
            shift_row_to(
                row,
                scratch,
                noisy_shift,
                BoundaryHandling::Extend,
                info.level,
            );

            let seeder = Seeder::new(info.seed)
                .mix(noise_seeds::HEAD_SWITCHING_MID_LINE_JITTER)
                .mix(info.frame_num);

            // Average two random numbers to bias the result towards the middle
            let jitter_rand = (seeder.clone().mix(0).finalize::<f32>()
                + seeder.clone().mix(1).finalize::<f32>())
                * 0.5;
            let jitter = (jitter_rand - 0.5) * mid_line.jitter;

            let copy_start = (width as f32 * (mid_line.position + jitter)) as usize;
            if copy_start > width {
                return;
            }
            row[copy_start..].copy_from_slice(&scratch[copy_start..]);

            // Add a transient where the head switch is supposed to start
            let transient_intensity = (seeder.clone().mix(0).finalize::<f32>() + 0.5) * 0.5;
            let transient_len = 16.0 * info.horizontal_scale;

            for i in copy_start..(copy_start + transient_len.ceil() as usize).min(width) {
                let x = (i - copy_start) as f32;
                row[i] += (1.0 - (x / transient_len)).powi(3) * transient_intensity;
            }
        } else {
            shift_row(
                row,
                noisy_shift,
                BoundaryHandling::Extend,
                info.level,
            );
        }
    });
}''', "Original Head Switching with independent Y positioning")
ntsc = replace_once(ntsc, '''            horiz_shift,
            mid_line,
        }) = &self.head_switching''', '''            horiz_shift,
            position_y,
            direction,
            mid_line,
        }) = &self.head_switching''', "Head Switching Y destructure")
ntsc = replace_once(ntsc, '''                *horiz_shift,
                mid_line.as_ref(),''', '''                *horiz_shift,
                *position_y,
                mid_line.as_ref(),
                *direction,''', "Head Switching Y call")


ntsc = replace_once(ntsc, '''fn row_speckles(
    row: &mut [f32],
    rng: &mut Xoshiro256PlusPlus,
    intensity: f32,
    anisotropy: f32,
    horizontal_scale: f32,
) {''', '''fn row_speckles(
    row: &mut [f32],
    rng: &mut Xoshiro256PlusPlus,
    intensity: f32,
    anisotropy: f32,
    horizontal_scale: f32,
    full_coverage: bool,
) {''', "Snow full-coverage argument")

ntsc = replace_once(ntsc, '''    const TRANSIENT_LEN_RANGE: RangeInclusive<f32> = 8.0..=64.0;''', '''    const TRANSIENT_LEN_RANGE: RangeInclusive<f32> = 8.0..=64.0;
    // At 100%, Snow is full-frame monochrome static rather than sparse
    // horizontal speckles. Tracking Error snow keeps the original behavior.
    if full_coverage {
        for sample in row.iter_mut() {
            *sample = rng.random::<f32>();
        }
        return;
    }''', "Snow full-frame static");

ntsc = replace_once(ntsc, '''    line_snow_intensity *= 0.125;
    line_snow_intensity = line_snow_intensity.clamp(0.0, 1.0);''', '''    line_snow_intensity *= if full_coverage { 1.0 } else { 0.125 };
    line_snow_intensity = line_snow_intensity.clamp(0.0, 1.0);''', "Snow transient density")

ntsc = replace_once(ntsc, '''            snow_intensity * intensity_scale.powi(2),
            snow_anisotropy,
            info.horizontal_scale,
        );''', '''            snow_intensity * intensity_scale.powi(2),
            snow_anisotropy,
            info.horizontal_scale,
            false,
        );''', "Tracking Error Snow density")

ntsc = replace_once(ntsc, '''            intensity,
            anisotropy,
            info.horizontal_scale,
        );''', '''            intensity,
            anisotropy,
            info.horizontal_scale,
            intensity >= 0.999,
        );''', "Global Snow full coverage")

ntsc = replace_once(ntsc, '''            intensity >= 0.999,
        );
    });
}

/// Offset the chrominance (I and Q) planes horizontally and/or vertically.''', '''            intensity >= 0.999,
        );
    });
    // A full-screen Snow field is monochrome: clear both chroma planes after
    // generating the random luma field so the source image's colors cannot leak through.
    if intensity >= 0.999 {
        yiq.i.fill(0.0);
        yiq.q.fill(0.0);
    }
}

/// Offset the chrominance (I and Q) planes horizontally and/or vertically.''', "Snow 100 percent monochrome output")


ntsc = replace_once(ntsc, '''fn composite_noise(yiq: &mut YiqView, info: &CommonInfo, noise_settings: &FbmNoiseSettings) {
    let width = yiq.dimensions.0;
    let seeder = Seeder::new(info.seed)
        .mix(noise_seeds::VIDEO_COMPOSITE)
        .mix(info.frame_num);

    ZipChunks::new([yiq.y], width).par_for_each(|index, [row]| {
        video_noise_line(
            row,
            &seeder,
            info.level,
            index,
            noise_settings.frequency / info.horizontal_scale,
            noise_settings.intensity,
            noise_settings.detail.try_into().unwrap_or_default(),
        );
    });
}''', '''fn composite_noise(yiq: &mut YiqView, info: &CommonInfo, noise_settings: &FbmNoiseSettings) {
    let width = yiq.dimensions.0;
    let seeder = Seeder::new(info.seed)
        .mix(noise_seeds::VIDEO_COMPOSITE)
        .mix(info.frame_num);

    ZipChunks::new([yiq.y], width).par_for_each(|index, [row]| {
        video_noise_line(
            row,
            &seeder,
            info.level,
            index,
            noise_settings.frequency / info.horizontal_scale,
            noise_settings.intensity * 4.0,
            noise_settings.detail.try_into().unwrap_or_default(),
        );
    });
}''', "Composite Noise headroom")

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
            let noise = if luma_plane {
                rng.random_range(0.0..1.0)
            } else {
                rng.random_range(-0.5..0.5)
            };
            *sample = noise;
        }
    });
}

/// Add gradient noise to an NTSC-encoded (composite) signal.
fn composite_noise(yiq: &mut YiqView, info: &CommonInfo, noise_settings: &FbmNoiseSettings) {''', "full-frame static helper")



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
ntsc = replace_once(ntsc, '''        if let Some(luma_noise_settings) = &self.luma_noise {
            plane_noise(
                yiq.y,
                yiq.dimensions.0,
                &info,
                luma_noise_settings,
                noise_seeds::VIDEO_LUMA,
            );
        }''', '''        if let Some(luma_noise_settings) = &self.luma_noise {
            plane_noise(
                yiq.y,
                yiq.dimensions.0,
                &info,
                luma_noise_settings,
                noise_seeds::VIDEO_LUMA,
            );
            if luma_noise_settings.intensity >= 0.999 {
                yiq.i.fill(0.0);
                yiq.q.fill(0.0);
            }
        }''', "Black and White Noise full-frame monochrome")

ntsc = replace_once(ntsc, '''    });
}

/// Emulate timing error in the chrominance carrier for a single line.''', '''    });
}

/// Apply independent noise to the I/Q planes for a separate saturated color-static layer.
fn chroma_color_static(yiq: &mut YiqView, info: &CommonInfo, intensity: f32) {
    if intensity <= 0.0 {
        return;
    }
    if intensity >= 0.999 {
        // Chroma static covers every pixel's color channels without replacing
        // the luma plane; the source image's luminance remains intact.
        full_frame_static(yiq.i, yiq.dimensions.0, info, noise_seeds::CHROMA_STATIC_I, false);
        full_frame_static(yiq.q, yiq.dimensions.0, info, noise_seeds::CHROMA_STATIC_Q, false);
        full_frame_static(yiq.y, yiq.dimensions.0, info, noise_seeds::VIDEO_LUMA, true);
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

        if let Some(chroma_noise_settings) = &self.chroma_noise {
            if chroma_noise_settings.intensity >= 0.999 {
                full_frame_static(yiq.y, yiq.dimensions.0, &info, noise_seeds::VIDEO_LUMA, true);
            }
        }

        if let Some(chroma_snow_settings) = &self.chroma_snow {
            chroma_color_static(yiq, &info, chroma_snow_settings.intensity);
        }

        if self.chroma_phase_error > 0.0 {''', "render color static")


# At 100%, each selected noise family can fully replace the visible frame.
# The seeds remain distinct and all sub-maximum paths retain their upstream
# composite/luma/chroma algorithms.
ntsc = replace_once(ntsc, '''fn composite_noise(yiq: &mut YiqView, info: &CommonInfo, noise_settings: &FbmNoiseSettings) {
    let width = yiq.dimensions.0;''', '''fn composite_noise(yiq: &mut YiqView, info: &CommonInfo, noise_settings: &FbmNoiseSettings) {
    let width = yiq.dimensions.0;
    if noise_settings.intensity >= 0.999 {
        full_frame_static(yiq.y, width, info, noise_seeds::VIDEO_COMPOSITE, true);
        yiq.i.fill(0.0);
        yiq.q.fill(0.0);
        return;
    }''', "Composite Noise full-frame maximum")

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
        full_frame_static(plane, width, info, noise_seed, noise_seed == noise_seeds::VIDEO_LUMA);
        return;
    }
    let seeder = Seeder::new(info.seed).mix(noise_seed).mix(info.frame_num);''', "Plane Noise full-frame maximum")

ntsc = replace_once(ntsc, '''        if let Some(chroma_noise_settings) = &self.chroma_noise {
            plane_noise(''', '''        if let Some(chroma_noise_settings) = &self.chroma_noise {
            plane_noise(''', "Color Noise full-frame maximum")


# Preserve the original ntsc-rs Snow texture at ordinary values, but make its
# maximum a true full-frame static field (matching the Noise 1000 endpoint).
ntsc = replace_once(ntsc, """fn row_speckles(
    row: &mut [f32],
    rng: &mut Xoshiro256PlusPlus,
    intensity: f32,
    anisotropy: f32,
    horizontal_scale: f32,
) {""", """fn row_speckles(
    row: &mut [f32],
    rng: &mut Xoshiro256PlusPlus,
    intensity: f32,
    anisotropy: f32,
    horizontal_scale: f32,
    full_coverage: bool,
) {""", "Snow full-coverage argument")

ntsc = replace_once(ntsc, """    let intensity = intensity as f64;
    let anisotropy = anisotropy as f64;
    const TRANSIENT_LEN_RANGE: RangeInclusive<f32> = 8.0..=64.0;""", """    let intensity = intensity as f64;
    let anisotropy = anisotropy as f64;
    const TRANSIENT_LEN_RANGE: RangeInclusive<f32> = 8.0..=64.0;
    if full_coverage && intensity >= 0.999 {
        for sample in row.iter_mut() {
            *sample = rng.random::<f32>();
        }
        return;
    }""", "Snow maximum full-frame static")

ntsc = replace_once(ntsc, """            snow_intensity * intensity_scale.powi(2),
            snow_anisotropy,
            info.horizontal_scale,
        );""", """            snow_intensity * intensity_scale.powi(2),
            snow_anisotropy,
            info.horizontal_scale,
            false,
        );""", "Tracking Error keeps its original snow texture")

ntsc = replace_once(ntsc, """            intensity,
            anisotropy,
            info.horizontal_scale,
        );
    });
}""", """            intensity,
            anisotropy,
            info.horizontal_scale,
            true,
        );
    });
    if intensity >= 0.999 {
        // Snow is monochrome static at its maximum, so remove the source chroma.
        yiq.i.fill(0.0);
        yiq.q.fill(0.0);
    }
}""", "Global Snow full-frame monochrome")

ntsc_path.write_text(ntsc, encoding="utf-8", newline="\n")
print("Patched Head Switching, Tracking Error, global snow and separate Chroma color static.")
