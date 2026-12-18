#!/usr/bin/env python3
"""Expose X/Y placement and full-frame coverage for ntsc-rs's original Head Switching."""
from pathlib import Path

def replace_once(source, old, new, label):
    count = source.count(old)
    if count != 1:
        raise RuntimeError(f"{label}: expected one match, found {count}")
    return source.replace(old, new, 1)

std_path = Path("Vendor/ntsc-rs/crates/ntscrs/src/settings/standard.rs")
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
    /// Negative values select the left side; positive values select the right side.
    pub position_x: f32,
    /// 0.0 is the top of the frame; 1.0 is the bottom.
    pub position_y: f32,
    #[settings_block]
    pub mid_line: Option<HeadSwitchingMidLineSettings>,
}''', "settings fields")
std = replace_once(std, '''            horiz_shift: 72.0,
            mid_line: Some(HeadSwitchingMidLineSettings::default()),''', '''            horiz_shift: 72.0,
            position_x: 0.0,
            position_y: 1.0,
            mid_line: Some(HeadSwitchingMidLineSettings::default()),''', "defaults")
std = replace_once(std, '''    pub const HEAD_SWITCHING_HORIZONTAL_SHIFT: NtscSettingID = setting_id!(14, "head_switching_horizontal_shift", head_switching.settings.horiz_shift);''', '''    pub const HEAD_SWITCHING_HORIZONTAL_SHIFT: NtscSettingID = setting_id!(14, "head_switching_horizontal_shift", head_switching.settings.horiz_shift);
    pub const HEAD_SWITCHING_POSITION_X: NtscSettingID = setting_id!(62, "head_switching_position_x", head_switching.settings.position_x);
    pub const HEAD_SWITCHING_POSITION_Y: NtscSettingID = setting_id!(63, "head_switching_position_y", head_switching.settings.position_y);''', "setting IDs")
std = replace_once(std, '''                description: Some(
                    "Emulate VHS head-switching artifacts at the bottom of the image.",
                ),''', '''                description: Some(
                    "Emulate VHS head-switching artifacts in a movable band of the image.",
                ),''', "description")
height_block = '''                        SettingDescriptor {
                            label: "Height",
                            description: Some("Total height of the head-switching artifact."),
                            kind: SettingKind::IntRange { range: 0..=24 },
                            id: setting_id::HEAD_SWITCHING_HEIGHT,
                        },'''
std = replace_once(std, height_block, height_block.replace("0..=24", "0..=32768"), "height range")
horizontal = '''                        SettingDescriptor {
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
std = replace_once(std, horizontal, horizontal + '''
                        SettingDescriptor {
                            label: "Position X",
                            description: Some(
                                "0 affects the full width; positive values favour the right side; negative values favour the left side.",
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
                        },''', "X/Y descriptors")
std_path.write_text(std, encoding="utf-8", newline="\n")

easy_path = Path("Vendor/ntsc-rs/crates/ntscrs/src/settings/easy.rs")
easy = easy_path.read_text(encoding="utf-8")
easy = replace_once(easy,
'''                    horiz_shift: easy_settings.vhs_settings.settings.head_switching * 8.0,
                    mid_line: SettingsBlock {''',
'''                    horiz_shift: easy_settings.vhs_settings.settings.head_switching * 8.0,
                    position_x: 0.0,
                    position_y: 1.0,
                    mid_line: SettingsBlock {''', "easy preset initializer")
easy_path.write_text(easy, encoding="utf-8", newline="\\n")

standard = replace_once(standard,
'''                horiz_shift: 6.0,
                mid_line: SettingsBlock {''',
'''                horiz_shift: 6.0,
                position_x: 0.0,
                position_y: 1.0,
                mid_line: SettingsBlock {''', "legacy preset initializer")
std_path.write_text(standard, encoding="utf-8", newline="\\n")

ntsc = ntsc_path.read_text(encoding="utf-8")
ntsc = replace_once(ntsc, '''    shift: f32,
    mid_line: Option<&HeadSwitchingMidLineSettings>,
) {
    let num_rows = (num_rows as f32 * info.vertical_scale).round() as usize;''', '''    shift: f32,
    position_x: f32,
    position_y: f32,
    mid_line: Option<&HeadSwitchingMidLineSettings>,
) {
    let num_rows = (num_rows as f32 * info.vertical_scale).round() as usize;''', "function arguments")
ntsc = replace_once(ntsc, '''    let start_row = height.max(num_affected_rows) - num_affected_rows;
    let affected_rows = &mut yiq.y[start_row * width..];
    let scratch = &mut yiq.scratch[start_row * width..];
    let cut_off_rows = num_affected_rows.saturating_sub(height);''', '''    let start_row = if num_affected_rows >= height {
        0
    } else {
        ((height - num_affected_rows) as f32 * position_y.clamp(0.0, 1.0)).round() as usize
    };
    let end_row = start_row.saturating_add(num_affected_rows).min(height);
    let affected_rows = &mut yiq.y[start_row * width..end_row * width];
    let scratch = &mut yiq.scratch[start_row * width..end_row * width];
    let visible_rows = end_row.saturating_sub(start_row);
    let cut_off_rows = num_affected_rows.saturating_sub(visible_rows);''', "vertical positioning")
ntsc = replace_once(ntsc, '''        let row_shift = shift * ((index + offset) as f32 / num_rows as f32).powf(1.5);
        let noisy_shift = (row_shift + (seeder.clone().mix(index).finalize::<f32>() - 0.5))
            * info.horizontal_scale;

        if index == num_affected_rows
            && let Some(mid_line) = mid_line
        {''', '''        let shift_height = num_rows.min(visible_rows.saturating_add(offset)).max(1);
        let row_shift = shift * ((index + offset) as f32 / shift_height as f32).clamp(0.0, 1.0).powf(1.5);
        let noisy_shift = (row_shift + (seeder.clone().mix(index).finalize::<f32>() - 0.5))
            * info.horizontal_scale;

        let x = position_x.clamp(-1.0, 1.0);
        if x.abs() > 0.000001 {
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
            shift_row_to(
                row,
                scratch,
                noisy_shift,
                BoundaryHandling::Constant(0.0),
                info.level,
            );
            if side_start < side_end {
                row[side_start..side_end].copy_from_slice(&scratch[side_start..side_end]);
            }
        } else if index == num_affected_rows
            && let Some(mid_line) = mid_line
        {''', "horizontal placement")
ntsc = replace_once(ntsc, '''            offset,
            horiz_shift,
            mid_line,
        }) = &self.head_switching''', '''            offset,
            horiz_shift,
            position_x,
            position_y,
            mid_line,
        }) = &self.head_switching''', "call destructure")
ntsc = replace_once(ntsc, '''                *horiz_shift,
                mid_line.as_ref(),''', '''                *horiz_shift,
                *position_x,
                *position_y,
                mid_line.as_ref(),''', "call arguments")
ntsc_path.write_text(ntsc, encoding="utf-8", newline="\n")
print("Head Switching X/Y and full-frame coverage patched; original NTSC row-shift and seeded-noise routines are retained.")
