#!/usr/bin/env python3
"""Patch the pinned ntsc-rs head-switching routine without replacing its algorithm."""
from pathlib import Path
import re

def replace_once(source: str, old: str, new: str, label: str) -> str:
    count = source.count(old)
    if count != 1:
        raise RuntimeError(f"{label}: expected one match, found {count}")
    return source.replace(old, new, 1)

standard_path = Path("Vendor/ntsc-rs/crates/ntscrs/src/settings/standard.rs")
ntsc_path = Path("Vendor/ntsc-rs/crates/ntscrs/src/ntsc.rs")
standard = standard_path.read_text(encoding="utf-8")

standard = replace_once(
    standard,
    '''pub struct HeadSwitchingSettings {
    pub height: i32,
    pub offset: i32,
    pub horiz_shift: f32,
    #[settings_block]
    pub mid_line: Option<HeadSwitchingMidLineSettings>,
}''',
    '''pub struct HeadSwitchingSettings {
    pub height: i32,
    pub offset: i32,
    pub horiz_shift: f32,
    /// Negative values select the left side, positive values the right side.
    pub position_x: f32,
    /// 0 is the top of the frame; 1 is the bottom.
    pub position_y: f32,
    #[settings_block]
    pub mid_line: Option<HeadSwitchingMidLineSettings>,
}''',
    "HeadSwitchingSettings fields",
)
standard = replace_once(
    standard,
    '''            horiz_shift: 72.0,
            mid_line: Some(HeadSwitchingMidLineSettings::default()),''',
    '''            horiz_shift: 72.0,
            position_x: 0.0,
            position_y: 1.0,
            mid_line: Some(HeadSwitchingMidLineSettings::default()),''',
    "HeadSwitchingSettings defaults",
)
standard = replace_once(
    standard,
    '''    pub const HEAD_SWITCHING_HORIZONTAL_SHIFT: NtscSettingID = setting_id!(14, "head_switching_horizontal_shift", head_switching.settings.horiz_shift);''',
    '''    pub const HEAD_SWITCHING_HORIZONTAL_SHIFT: NtscSettingID = setting_id!(14, "head_switching_horizontal_shift", head_switching.settings.horiz_shift);
    pub const HEAD_SWITCHING_POSITION_X: NtscSettingID = setting_id!(62, "head_switching_position_x", head_switching.settings.position_x);
    pub const HEAD_SWITCHING_POSITION_Y: NtscSettingID = setting_id!(63, "head_switching_position_y", head_switching.settings.position_y);''',
    "Head Switching setting IDs",
)
standard = replace_once(
    standard,
    '''                description: Some(
                    "Emulate VHS head-switching artifacts at the bottom of the image.",
                ),''',
    '''                description: Some(
                    "Emulate VHS head-switching artifacts in a movable band of the image.",
                ),''',
    "Head Switching description",
)
height_pattern = re.compile(
    r'(label: "Height",\\s+description: Some\\("Total height of the head-switching artifact\\."\\),'
    r'\\s+kind: SettingKind::IntRange \\{ range: )0\\.\\.\\=24( \\},\\s+id: setting_id::HEAD_SWITCHING_HEIGHT,)',
    re.S,
)
standard, height_count = height_pattern.subn(
    lambda match: match.group(1) + "0..=32768" + match.group(2),
    standard, count=1,
)
if height_count != 1:
    raise RuntimeError(f"Head Switching height range: expected one match, found {height_count}")

horizontal_descriptor = '''                        SettingDescriptor {
                            label: "Horizontal shift",
                            description: Some(
                                "How much the head-switching artifact shifts rows horizontally.",
                            ),
                            kind: SettingKind::FloatRange {
                                range: -100.0..=100.0,
                                logarithmic: false,
                            },
                            id: setting_id::HEAD_SWITCHING_HORIZONTAL_SHIFT,
                        },'''
standard = replace_once(
    standard, horizontal_descriptor,
    horizontal_descriptor + '''
                        SettingDescriptor {
                            label: "Position X",
                            description: Some(
                                "0 affects the full width; positive values favour the right side, \
                                 negative values favour the left side.",
                            ),
                            kind: SettingKind::FloatRange {
                                range: -1.0..=1.0,
                                logarithmic: false,
                            },
                            id: setting_id::HEAD_SWITCHING_POSITION_X,
                        },
                        SettingDescriptor {
                            label: "Position Y",
                            description: Some(
                                "Move the head-switching band from the top (0%) to the bottom (100%).",
                            ),
                            kind: SettingKind::Percentage { logarithmic: false },
                            id: setting_id::HEAD_SWITCHING_POSITION_Y,
                        },''',
    "Head Switching X/Y descriptors",
)
standard_path.write_text(standard, encoding="utf-8", newline="\n")

ntsc = ntsc_path.read_text(encoding="utf-8")
function_pattern = re.compile(
    r'/// Emulate VHS head-switching at the bottom of the image\\.\\n'
    r'fn head_switching\\(.*?\\n}\\n\\n'
    r'/// Helper function for generating "snow"/transient speckles\\.',
    re.S,
)
replacement = r'''/// Emulate VHS head-switching in a movable horizontal band.
fn head_switching(
    yiq: &mut YiqView,
    info: &CommonInfo,
    num_rows: usize,
    offset: usize,
    shift: f32,
    position_x: f32,
    position_y: f32,
    mid_line: Option<&HeadSwitchingMidLineSettings>,
) {
    let num_rows = (num_rows as f32 * info.vertical_scale).round() as usize;
    let offset = (offset as f32 * info.vertical_scale).round() as usize;
    if offset > num_rows || num_rows == 0 {
        return;
    }
    let num_affected_rows = num_rows - offset;
    if num_affected_rows == 0 {
        return;
    }

    let width = yiq.dimensions.0;
    let height = yiq.num_rows();
    if width == 0 || height == 0 {
        return;
    }

    // Position Y moves the same original band between the top and bottom.
    let start_row = if num_affected_rows >= height {
        0
    } else {
        ((height - num_affected_rows) as f32 * position_y.clamp(0.0, 1.0)).round() as usize
    };
    let end_row = start_row.saturating_add(num_affected_rows).min(height);
    let visible_rows = end_row.saturating_sub(start_row);
    if visible_rows == 0 {
        return;
    }

    let affected_rows = &mut yiq.y[start_row * width..end_row * width];
    let scratch = &mut yiq.scratch[start_row * width..end_row * width];

    // X = 0 keeps the original full-width band. Positive X favours the
    // right half; negative X favours the left half.
    let x = position_x.clamp(-1.0, 1.0);
    let side_start = if x > 0.0 {
        (width as f32 * x * 0.5).round() as usize
    } else {
        0
    }.min(width);
    let side_end = if x < 0.0 {
        (width as f32 * (1.0 - x.abs() * 0.5)).round() as usize
    } else {
        width
    }.min(width);

    let seeder = Seeder::new(info.seed)
        .mix(noise_seeds::HEAD_SWITCHING)
        .mix(info.frame_num);

    ZipChunks::new([affected_rows, scratch], width).par_for_each(|row_index, [row, scratch]| {
        // Keep the upstream seed/index direction. Normalize oversized bands
        // against visible rows so full-frame coverage remains strong.
        let index = visible_rows - row_index;
        let progress = (index as f32 + offset as f32)
            / (visible_rows as f32 + offset as f32).max(1.0);
        let row_shift = shift * progress.clamp(0.0, 1.0).powf(1.5);
        let noisy_shift = (row_shift + (seeder.clone().mix(index).finalize::<f32>() - 0.5))
            * info.horizontal_scale;

        let use_mid_line = if row_index == 0 { mid_line } else { None };
        if x.abs() > 0.000001 || use_mid_line.is_some() {
            shift_row_to(
                row,
                scratch,
                noisy_shift,
                BoundaryHandling::Constant(0.0),
                info.level,
            );

            let mut copy_start = side_start;
            let copy_end = side_end;
            let mut mid_line_start = None;

            if let Some(mid_line) = use_mid_line {
                let mid_line_seeder = Seeder::new(info.seed)
                    .mix(noise_seeds::HEAD_SWITCHING_MID_LINE_JITTER)
                    .mix(info.frame_num);
                let jitter_rand = (mid_line_seeder.clone().mix(0).finalize::<f32>()
                    + mid_line_seeder.clone().mix(1).finalize::<f32>())
                    * 0.5;
                let jitter = (jitter_rand - 0.5) * mid_line.jitter;
                let start = (width as f32 * (mid_line.position + jitter)) as usize;
                if start > width {
                    return;
                }
                copy_start = copy_start.max(start);
                mid_line_start = Some((start, mid_line_seeder));
            }

            if copy_start < copy_end {
                row[copy_start..copy_end].copy_from_slice(&scratch[copy_start..copy_end]);
            }

            if let Some((start, mid_line_seeder)) = mid_line_start {
                let transient_intensity =
                    (mid_line_seeder.clone().mix(0).finalize::<f32>() + 0.5) * 0.5;
                let transient_len = 16.0 * info.horizontal_scale;
                let transient_start = start.max(side_start);
                let transient_end =
                    (start + transient_len.ceil() as usize).min(copy_end).min(width);
                for i in transient_start..transient_end {
                    let distance = (i - start) as f32;
                    row[i] += (1.0 - (distance / transient_len)).powi(3) * transient_intensity;
                }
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
}

/// Helper function for generating "snow"/transient speckles.'''
ntsc, function_count = function_pattern.subn(lambda _match: replacement, ntsc, count=1)
if function_count != 1:
    raise RuntimeError(f"head_switching function: expected one match, found {function_count}")

call_old = '''        if let Some(HeadSwitchingSettings {
            height,
            offset,
            horiz_shift,
            mid_line,
        }) = &self.head_switching
        {
            head_switching(
                yiq,
                &info,
                (*height).try_into().unwrap_or_default(),
                (*offset).try_into().unwrap_or_default(),
                *horiz_shift,
                mid_line.as_ref(),
            );
        }'''
call_new = '''        if let Some(HeadSwitchingSettings {
            height,
            offset,
            horiz_shift,
            position_x,
            position_y,
            mid_line,
        }) = &self.head_switching
        {
            head_switching(
                yiq,
                &info,
                (*height).try_into().unwrap_or_default(),
                (*offset).try_into().unwrap_or_default(),
                *horiz_shift,
                *position_x,
                *position_y,
                mid_line.as_ref(),
            );
        }'''
ntsc = replace_once(ntsc, call_old, call_new, "Head Switching call site")
ntsc_path.write_text(ntsc, encoding="utf-8", newline="\n")
print("Patched original ntsc-rs Head Switching; original shift kernels and noise seeds retained.")
