//! The upstream NTSCRT still-image looks bundled into the effect.
//! Screen Loop presets are intentionally excluded: they are camera-feedback
//! compositions, not a single-frame source effect.
pub const PRESET_NAMES: &[&str] = &[
    "Bad Tracking",
    "Blue Screen Playback Failure",
    "Broadcast",
    "Broadcast Dropout Burst",
    "CD-ROM (low quality)",
    "Chunky webcam",
    "Clean VHS",
    "Color Bleed",
    "Color Bleed Only",
    "Color Carrier Collapse",
    "CRT aperture mask",
    "CRT RF edge crawl",
    "Damaged VHS - strong",
    "Dirty VCR",
    "Dirty VCR + CRT (vertical)",
    "Dirty Vertical RF",
    "Dubbed Copy",
    "Fresh Tape",
    "Gentle waves loop",
    "Glitch 1",
    "Glitch 2",
    "Glitch loop 1",
    "Glitch pop",
    "glitchy streaming video",
    "glitchy streaming video with noise",
    "Glitchy title screen",
    "Green Screen Signal Loss",
    "Head Drum Mislock",
    "Home Camcorder",
    "Image to VHS",
    "Light Tracking",
    "Low Res",
    "Medium VHS",
    "MiniDV tape",
    "Music Video",
    "Ringing & Sharpen",
    "Sharp VHS RF video",
    "snappy jerks w CRT 2 seconds",
    "Static loop 1",
    "Tape Edge Damage",
    "Toy camera",
    "TV Error Bars Collapse",
    "V Hold glitch",
    "VHS Pro Default",
    "Webcam (low quality)",
    "Webcam Glitchy Dataloss",
    "2 second dirty VCR loop",
    "2 second mild glitch",
    "5 second blips",
    "90s VHS bootleg",
];pub const PRESETS: &[(&str, &str)] = &[
    ("Bad Tracking", include_str!(concat!("../../Presets/VHS Glitches/", "Bad Tracking.json"))),
    ("Blue Screen Playback Failure", include_str!(concat!("../../Presets/VHS Glitches/", "Blue Screen Playback Failure.json"))),
    ("Broadcast", include_str!(concat!("../../Presets/VHS Pro/", "Broadcast.json"))),
    ("Broadcast Dropout Burst", include_str!(concat!("../../Presets/VHS Glitches/", "Broadcast Dropout Burst.json"))),
    ("CD-ROM (low quality)", include_str!(concat!("../../Presets/", "CD-ROM (low quality).json"))),
    ("Chunky webcam", include_str!(concat!("../../Presets/", "Chunky webcam.json"))),
    ("Clean VHS", include_str!(concat!("../../Presets/", "Clean VHS.json"))),
    ("Color Bleed", include_str!(concat!("../../Presets/VHS Pro/", "Color Bleed.json"))),
    ("Color Bleed Only", include_str!(concat!("../../Presets/", "Color Bleed Only.json"))),
    ("Color Carrier Collapse", include_str!(concat!("../../Presets/VHS Glitches/", "Color Carrier Collapse.json"))),
    ("CRT aperture mask", include_str!(concat!("../../Presets/", "CRT aperture mask.json"))),
    ("CRT RF edge crawl", include_str!(concat!("../../Presets/", "CRT RF edge crawl.json"))),
    ("Damaged VHS - strong", include_str!(concat!("../../Presets/", "Damaged VHS - strong.json"))),
    ("Dirty VCR", include_str!(concat!("../../Presets/", "Dirty VCR.json"))),
    ("Dirty VCR + CRT (vertical)", include_str!(concat!("../../Presets/", "Dirty VCR + CRT (vertical).json"))),
    ("Dirty Vertical RF", include_str!(concat!("../../Presets/VHS Glitches/", "Dirty Vertical RF.json"))),
    ("Dubbed Copy", include_str!(concat!("../../Presets/VHS Pro/", "Dubbed Copy.json"))),
    ("Fresh Tape", include_str!(concat!("../../Presets/VHS Pro/", "Fresh Tape.json"))),
    ("Gentle waves loop", include_str!(concat!("../../Presets/", "Gentle waves loop.json"))),
    ("Glitch 1", include_str!(concat!("../../Presets/", "Glitch 1.json"))),
    ("Glitch 2", include_str!(concat!("../../Presets/", "Glitch 2.json"))),
    ("Glitch loop 1", include_str!(concat!("../../Presets/", "Glitch loop 1.json"))),
    ("Glitch pop", include_str!(concat!("../../Presets/", "Glitch pop.json"))),
    ("glitchy streaming video", include_str!(concat!("../../Presets/", "glitchy streaming video.json"))),
    ("glitchy streaming video with noise", include_str!(concat!("../../Presets/", "glitchy streaming video with noise.json"))),
    ("Glitchy title screen", include_str!(concat!("../../Presets/", "Glitchy title screen.json"))),
    ("Green Screen Signal Loss", include_str!(concat!("../../Presets/VHS Glitches/", "Green Screen Signal Loss.json"))),
    ("Head Drum Mislock", include_str!(concat!("../../Presets/VHS Glitches/", "Head Drum Mislock.json"))),
    ("Home Camcorder", include_str!(concat!("../../Presets/VHS Pro/", "Home Camcorder.json"))),
    ("Image to VHS", include_str!(concat!("../../Presets/", "Image to VHS.json"))),
    ("Light Tracking", include_str!(concat!("../../Presets/", "Light Tracking.json"))),
    ("Low Res", include_str!(concat!("../../Presets/", "Low Res.json"))),
    ("Medium VHS", include_str!(concat!("../../Presets/", "Medium VHS.json"))),
    ("MiniDV tape", include_str!(concat!("../../Presets/", "MiniDV tape.json"))),
    ("Music Video", include_str!(concat!("../../Presets/VHS Pro/", "Music Video.json"))),
    ("Ringing & Sharpen", include_str!(concat!("../../Presets/", "Ringing & Sharpen.json"))),
    ("Sharp VHS RF video", include_str!(concat!("../../Presets/", "Sharp VHS RF video.json"))),
    ("snappy jerks w CRT 2 seconds", include_str!(concat!("../../Presets/", "snappy jerks w CRT 2 seconds.json"))),
    ("Static loop 1", include_str!(concat!("../../Presets/", "Static loop 1.json"))),
    ("Tape Edge Damage", include_str!(concat!("../../Presets/VHS Glitches/", "Tape Edge Damage.json"))),
    ("Toy camera", include_str!(concat!("../../Presets/", "Toy camera.json"))),
    ("TV Error Bars Collapse", include_str!(concat!("../../Presets/VHS Glitches/", "TV Error Bars Collapse.json"))),
    ("V Hold glitch", include_str!(concat!("../../Presets/", "V Hold glitch.json"))),
    ("VHS Pro Default", include_str!(concat!("../../Presets/VHS Pro/", "VHS Pro Default.json"))),
    ("Webcam (low quality)", include_str!(concat!("../../Presets/", "Webcam (low quality).json"))),
    ("Webcam Glitchy Dataloss", include_str!(concat!("../../Presets/", "Webcam Glitchy Dataloss.json"))),
    ("2 second dirty VCR loop", include_str!(concat!("../../Presets/", "2 second dirty VCR loop.json"))),
    ("2 second mild glitch", include_str!(concat!("../../Presets/", "2 second mild glitch.json"))),
    ("5 second blips", include_str!(concat!("../../Presets/", "5 second blips.json"))),
    ("90s VHS bootleg", include_str!(concat!("../../Presets/", "90s VHS bootleg.json"))),
];

pub fn default_index() -> usize {
    PRESETS.iter().position(|(name, _)| *name == "Clean VHS").unwrap_or(0)
}


const VHS_GLITCH_PRESETS: [&str; 17] = [
    "Bad Tracking",
    "Blue Screen Playback Failure",
    "Broadcast Dropout Burst",
    "Color Carrier Collapse",
    "Damaged VHS - strong",
    "Dirty VCR",
    "Dirty VCR + CRT (vertical)",
    "Dirty Vertical RF",
    "Dubbed Copy",
    "Glitchy title screen",
    "Green Screen Signal Loss",
    "Head Drum Mislock",
    "Tape Edge Damage",
    "TV Error Bars Collapse",
    "V Hold glitch",
    "2 second dirty VCR loop",
    "90s VHS bootleg",
];

pub fn tape_preset_indices() -> Vec<usize> {
    PRESETS.iter().enumerate()
        .filter(|(_, (name, _))| !VHS_GLITCH_PRESETS.contains(name))
        .map(|(index, _)| index)
        .collect()
}

pub fn glitch_preset_indices() -> Vec<usize> {
    PRESETS.iter().enumerate()
        .filter(|(_, (name, _))| VHS_GLITCH_PRESETS.contains(name))
        .map(|(index, _)| index)
        .collect()
}

fn preset_display_name(name: &str) -> &str {
    match name {
        "2 second dirty VCR loop" => "Dirty VCR Loop (2s)",
        "90s VHS bootleg" => "90s Bootleg Glitch",
        "Damaged VHS - strong" => "Severe VHS Damage",
        "Dirty VCR + CRT (vertical)" => "Dirty VCR + CRT (Vertical)",
        "V Hold glitch" => "V-Hold Signal Break",
        "Dirty Vertical RF" => "Dirty Vertical RF",
        "Head Drum Mislock" => "Head Drum Mislock",
        "Color Carrier Collapse" => "Color Carrier Collapse",
        "Tape Edge Damage" => "Tape Edge Damage",
        "Broadcast Dropout Burst" => "Broadcast Dropout Burst",
        "Blue Screen Playback Failure" => "Blue Screen Playback Failure",
        "Green Screen Signal Loss" => "Green Screen Signal Loss",
        "TV Error Bars Collapse" => "TV Error Bars Collapse",
        "2 second glitch" => "VHS Hold & Roll (2s)",
        "2 second glitches" => "Rapid VHS Signal Failures",
        "2 second mild glitch" => "Gentle VHS Roll",
        "Glitch 1" => "VHS Warping & Color Bleed",
        "Glitch 2" => "Heavy VHS Static",
        "Glitch loop 1" => "Soft VHS Focus Pulse",
        "Glitch pop" => "VHS Color & Edge Pops",
        "Glitchy title screen" => "RF Title-Screen Tape",
        "Webcam Glitchy Dataloss" => "Webcam Data Loss",
        "glitchy block video" => "Blocky Digital Video",
        "glitchy streaming video with noise" => "Noisy Digital Stream",
        "glitchy streaming video" => "Digital Stream Artifacts",
        "snappy jerks w CRT 2 seconds" => "Fast VHS/CRT Jumps",
        _ => name,
    }
}

pub fn tape_preset_display_names() -> Vec<String> {
    tape_preset_indices().into_iter()
        .map(|index| preset_display_name(PRESETS[index].0).to_string())
        .collect()
}

pub fn glitch_preset_display_names() -> Vec<String> {
    glitch_preset_indices().into_iter()
        .map(|index| preset_display_name(PRESETS[index].0).to_string())
        .collect()
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_names_are_sorted_and_match_embedded_presets() {
        let mut sorted = PRESET_NAMES.to_vec();
        sorted.sort_by(|a, b| {
            let a_alpha = a.chars().next().is_some_and(|c| c.is_alphabetic());
            let b_alpha = b.chars().next().is_some_and(|c| c.is_alphabetic());
            b_alpha.cmp(&a_alpha).then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
        });
        assert_eq!(PRESET_NAMES, sorted.as_slice());
        assert_eq!(PRESET_NAMES.len(), PRESETS.len());
        for (expected, actual) in PRESET_NAMES.iter().zip(PRESETS.iter()) {
            assert_eq!(*expected, actual.0);
        }
    }

    #[test]
    fn requested_glitch_presets_are_classified_and_removed_looks_are_not_registered() {
        for name in ["Dubbed Copy","Glitchy title screen","Blue Screen Playback Failure","Green Screen Signal Loss","TV Error Bars Collapse"] {
            let index=PRESETS.iter().position(|(n,_)|*n==name).expect(name);
            assert!(glitch_preset_indices().contains(&index));
        }
        for name in ["Noisy TV broadcast on VHS","Obliterated","Rental Copy","Two blips loop","VHS with color loss","Wavy loop","Worn Out","2 second glitch","2 second glitches"] {
            assert!(!PRESETS.iter().any(|(n,_)|*n==name));
        }
    }

    #[test]
    fn clean_vhs_is_the_default() {
        assert_eq!(PRESETS[default_index()].0, "Clean VHS");
    }

    #[test]
    fn bad_tracking_is_a_glitch_and_cheap_camcorder_is_removed() {
        assert!(glitch_preset_indices().iter().any(|i| PRESETS[*i].0 == "Bad Tracking"));
        assert!(!tape_preset_indices().iter().any(|i| PRESETS[*i].0 == "Bad Tracking"));
        assert!(!PRESETS.iter().any(|(name, _)| *name == "Cheap camcorder"));
    }
}
