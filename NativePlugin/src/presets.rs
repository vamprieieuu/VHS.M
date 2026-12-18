//! The upstream NTSCRT still-image looks bundled into the effect.
//! Screen Loop presets are intentionally excluded: they are camera-feedback
//! compositions, not a single-frame source effect.
pub const PRESET_NAMES: &[&str] = &[
    "VHS Pro Default",
    "Fresh Tape",
    "Rental Copy",
    "Worn Out",
    "Bad Tracking",
    "Home Camcorder",
    "Color Bleed",
    "Broadcast",
    "Dubbed Copy",
    "Music Video",
    "Dirty Vertical RF",
    "Head Drum Mislock",
    "Color Carrier Collapse",
    "Tape Edge Damage",
    "Broadcast Dropout Burst",
    "2 second dirty VCR loop",
    "2 second glitch",
    "2 second glitches",
    "2 second mild glitch",
    "5 second blips",
    "90s VHS bootleg",
    "CD-ROM (low quality)",
    "CRT RF edge crawl",
    "CRT aperture mask",
    "Cheap camcorder",
    "Chunky webcam",
    "Clean VHS",
    "Damaged VHS - strong",
    "Dirty VCR + CRT (vertical)",
    "Dirty VCR",
    "Gentle waves loop",
    "Glitch 1",
    "Glitch 2",
    "Glitch loop 1",
    "Glitch pop",
    "Glitchy title screen",
    "Low Res",
    "Medium VHS",
    "MiniDV tape",
    "Noisy TV broadcast on VHS",
    "Obliterated",
    "Static loop 1",
    "Two blips loop",
    "V Hold glitch",
    "VHS with color loss",
    "Wavy loop",
    "Webcam (low quality)",
    "Webcam Glitchy Dataloss",
    "glitchy streaming video with noise",
    "glitchy streaming video",
    "snappy jerks w CRT 2 seconds"
];

pub const PRESETS: &[(&str, &str)] = &[
    ("VHS Pro Default", include_str!(concat!("../../Presets/VHS Pro/", "VHS Pro Default.json"))),
    ("Fresh Tape", include_str!(concat!("../../Presets/VHS Pro/", "Fresh Tape.json"))),
    ("Rental Copy", include_str!(concat!("../../Presets/VHS Pro/", "Rental Copy.json"))),
    ("Worn Out", include_str!(concat!("../../Presets/VHS Pro/", "Worn Out.json"))),
    ("Bad Tracking", include_str!(concat!("../../Presets/VHS Pro/", "Bad Tracking.json"))),
    ("Home Camcorder", include_str!(concat!("../../Presets/VHS Pro/", "Home Camcorder.json"))),
    ("Color Bleed", include_str!(concat!("../../Presets/VHS Pro/", "Color Bleed.json"))),
    ("Broadcast", include_str!(concat!("../../Presets/VHS Pro/", "Broadcast.json"))),
    ("Dubbed Copy", include_str!(concat!("../../Presets/VHS Pro/", "Dubbed Copy.json"))),
    ("Music Video", include_str!(concat!("../../Presets/VHS Pro/", "Music Video.json"))),
    ("Dirty Vertical RF", include_str!(concat!("../../Presets/VHS Glitches/", "Dirty Vertical RF.json"))),
    ("Head Drum Mislock", include_str!(concat!("../../Presets/VHS Glitches/", "Head Drum Mislock.json"))),
    ("Color Carrier Collapse", include_str!(concat!("../../Presets/VHS Glitches/", "Color Carrier Collapse.json"))),
    ("Tape Edge Damage", include_str!(concat!("../../Presets/VHS Glitches/", "Tape Edge Damage.json"))),
    ("Broadcast Dropout Burst", include_str!(concat!("../../Presets/VHS Glitches/", "Broadcast Dropout Burst.json"))),
    ("2 second dirty VCR loop", include_str!(concat!("../../Presets/", "2 second dirty VCR loop.json"))),
    ("2 second glitch", include_str!(concat!("../../Presets/", "2 second glitch.json"))),
    ("2 second glitches", include_str!(concat!("../../Presets/", "2 second glitches.json"))),
    ("2 second mild glitch", include_str!(concat!("../../Presets/", "2 second mild glitch.json"))),
    ("5 second blips", include_str!(concat!("../../Presets/", "5 second blips.json"))),
    ("90s VHS bootleg", include_str!(concat!("../../Presets/", "90s VHS bootleg.json"))),
    ("CD-ROM (low quality)", include_str!(concat!("../../Presets/", "CD-ROM (low quality).json"))),
    ("CRT RF edge crawl", include_str!(concat!("../../Presets/", "CRT RF edge crawl.json"))),
    ("CRT aperture mask", include_str!(concat!("../../Presets/", "CRT aperture mask.json"))),
    ("Cheap camcorder", include_str!(concat!("../../Presets/", "Cheap camcorder.json"))),
    ("Chunky webcam", include_str!(concat!("../../Presets/", "Chunky webcam.json"))),
    ("Clean VHS", include_str!(concat!("../../Presets/", "Clean VHS.json"))),
    ("Damaged VHS - strong", include_str!(concat!("../../Presets/", "Damaged VHS - strong.json"))),
    ("Dirty VCR + CRT (vertical)", include_str!(concat!("../../Presets/", "Dirty VCR + CRT (vertical).json"))),
    ("Dirty VCR", include_str!(concat!("../../Presets/", "Dirty VCR.json"))),
    ("Gentle waves loop", include_str!(concat!("../../Presets/", "Gentle waves loop.json"))),
    ("Glitch 1", include_str!(concat!("../../Presets/", "Glitch 1.json"))),
    ("Glitch 2", include_str!(concat!("../../Presets/", "Glitch 2.json"))),
    ("Glitch loop 1", include_str!(concat!("../../Presets/", "Glitch loop 1.json"))),
    ("Glitch pop", include_str!(concat!("../../Presets/", "Glitch pop.json"))),
    ("Glitchy title screen", include_str!(concat!("../../Presets/", "Glitchy title screen.json"))),
    ("Low Res", include_str!(concat!("../../Presets/", "Low Res.json"))),
    ("Medium VHS", include_str!(concat!("../../Presets/", "Medium VHS.json"))),
    ("MiniDV tape", include_str!(concat!("../../Presets/", "MiniDV tape.json"))),
    ("Noisy TV broadcast on VHS", include_str!(concat!("../../Presets/", "Noisy TV broadcast on VHS.json"))),
    ("Obliterated", include_str!(concat!("../../Presets/", "Obliterated.json"))),
    ("Static loop 1", include_str!(concat!("../../Presets/", "Static loop 1.json"))),
    ("Two blips loop", include_str!(concat!("../../Presets/", "Two blips loop.json"))),
    ("V Hold glitch", include_str!(concat!("../../Presets/", "V Hold glitch.json"))),
    ("VHS with color loss", include_str!(concat!("../../Presets/", "VHS with color loss.json"))),
    ("Wavy loop", include_str!(concat!("../../Presets/", "Wavy loop.json"))),
    ("Webcam (low quality)", include_str!(concat!("../../Presets/", "Webcam (low quality).json"))),
    ("Webcam Glitchy Dataloss", include_str!(concat!("../../Presets/", "Webcam Glitchy Dataloss.json"))),
    ("glitchy streaming video with noise", include_str!(concat!("../../Presets/", "glitchy streaming video with noise.json"))),
    ("glitchy streaming video", include_str!(concat!("../../Presets/", "glitchy streaming video.json"))),
    ("snappy jerks w CRT 2 seconds", include_str!(concat!("../../Presets/", "snappy jerks w CRT 2 seconds.json"))),
];

pub fn default_index() -> usize {
    PRESETS.iter().position(|(name, _)| *name == "Fresh Tape").unwrap_or(0)
}


const VHS_GLITCH_PRESETS: [&str; 11] = [
    "2 second dirty VCR loop", // explicitly grouped under VHS Glitches
    "90s VHS bootleg",
    "Damaged VHS - strong",
    "Dirty VCR + CRT (vertical)",
    "Dirty VCR",
    "V Hold glitch",
    "Dirty Vertical RF",
    "Head Drum Mislock",
    "Color Carrier Collapse",
    "Tape Edge Damage",
    "Broadcast Dropout Burst",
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
