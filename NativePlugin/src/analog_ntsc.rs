//! Native wrapper for kdkd/Analog-NTSC's original portable C++ composite NTSC core.
//! The C++ signal encoder, composite effects and decoder are vendored unchanged.
//! Only frame-size adaptation and the After Effects parameter bridge live here.
//! Upstream source is pinned to kdkd/Analog-NTSC commit 1a67648eb6db4c472476a237bdf3f37fd328b709.
use serde_json::{Map, Value};

#[derive(Clone, Copy)]
pub struct ParamDef {
    pub id: u32,
    pub key: &'static str,
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub step: f64,
    pub is_bool: bool,
}

pub const PRESET_NAMES: [&str; 8] = [
    "Custom", "Clean", "Good RF", "Average RF", "Bad RF",
    "Good VHS", "Dirty Head VHS", "Damaged Tape VHS",
];

pub const PARAMS: [ParamDef; 41] = [
    ParamDef { id:100,key:"brightness",label:"Brightness",min:-0.5,max:0.5,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:101,key:"contrast",label:"Contrast",min:0.2,max:2.0,default:1.0,step:0.01,is_bool:false },
    ParamDef { id:102,key:"saturation",label:"Saturation",min:0.0,max:2.0,default:0.9,step:0.01,is_bool:false },
    ParamDef { id:103,key:"tint_degrees",label:"Tint",min:-45.0,max:45.0,default:0.0,step:0.1,is_bool:false },
    ParamDef { id:104,key:"sharpness",label:"Sharpness",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:105,key:"comb_filter",label:"Comb Filter",min:0.0,max:1.0,default:1.0,step:1.0,is_bool:true },
    ParamDef { id:106,key:"dot_crawl",label:"Dot Crawl",min:0.0,max:1.0,default:0.0,step:1.0,is_bool:true },
    ParamDef { id:107,key:"chroma_delay_pixels",label:"Chroma Delay",min:-6.0,max:6.0,default:0.0,step:0.1,is_bool:false },
    ParamDef { id:108,key:"overscan_reveal",label:"Overscan Reveal",min:0.0,max:0.25,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:110,key:"h_lock_instability",label:"H Lock Instability",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:111,key:"v_hold_instability",label:"V Hold Instability",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:112,key:"burst_lock_instability",label:"Burst Lock Instability",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:113,key:"decoder_random_seed",label:"Decoder Seed",min:1.0,max:4_294_967_295.0,default:1.0,step:1.0,is_bool:false },

    ParamDef { id:200,key:"noise_stddev_ire",label:"Noise",min:0.0,max:20.0,default:0.0,step:0.1,is_bool:false },
    ParamDef { id:201,key:"multipath_gain",label:"Ghost Gain",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:202,key:"multipath_delay_samples",label:"Ghost Delay",min:1.0,max:200.0,default:24.0,step:1.0,is_bool:false },
    ParamDef { id:203,key:"multipath_ensemble",label:"Ghost Ensemble",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:204,key:"line_time_jitter_samples",label:"Line Jitter",min:0.0,max:2.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:205,key:"afc_hunt",label:"AFC Hunt",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:206,key:"rf_drift",label:"RF Drift",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:207,key:"am_nonlinearity",label:"AM Nonlinearity",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:208,key:"impulse_noise",label:"Impulse Noise",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:209,key:"agc_pump",label:"AGC Pump",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:210,key:"hum",label:"Hum",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:211,key:"chroma_flutter",label:"Chroma Flutter",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:212,key:"yc_crosstalk",label:"Y/C Crosstalk",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:213,key:"h_sync_noise_ire",label:"H Sync Noise",min:0.0,max:16.0,default:0.0,step:0.1,is_bool:false },
    ParamDef { id:214,key:"v_sync_noise_ire",label:"V Sync Noise",min:0.0,max:16.0,default:0.0,step:0.1,is_bool:false },
    ParamDef { id:215,key:"burst_noise_ire",label:"Burst Noise",min:0.0,max:16.0,default:0.0,step:0.1,is_bool:false },
    ParamDef { id:216,key:"vhs_tracking",label:"VHS Tracking",min:-1.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:217,key:"vhs_wrinkle",label:"VHS Wrinkle",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:218,key:"vhs_head_switch",label:"VHS Head Switch",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:219,key:"vhs_dropouts",label:"VHS Dropouts",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:220,key:"effects_random_seed",label:"Effects Seed",min:1.0,max:4_294_967_295.0,default:1.0,step:1.0,is_bool:false },
    ParamDef { id:221,key:"noise_color",label:"Noise Color",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },
    ParamDef { id:222,key:"group_delay",label:"Group Delay",min:0.0,max:1.0,default:0.0,step:0.01,is_bool:false },

    ParamDef { id:300,key:"luma_cutoff_hz",label:"Luma Cutoff MHz",min:0.5,max:6.0,default:4.2,step:0.1,is_bool:false },
    ParamDef { id:301,key:"i_cutoff_hz",label:"I Cutoff MHz",min:0.2,max:1.5,default:1.1,step:0.1,is_bool:false },
    ParamDef { id:302,key:"q_cutoff_hz",label:"Q Cutoff MHz",min:0.1,max:0.6,default:0.45,step:0.01,is_bool:false },
    ParamDef { id:303,key:"chroma_mod_scale",label:"Chroma Mod Scale",min:0.5,max:1.5,default:0.88,step:0.01,is_bool:false },
    ParamDef { id:304,key:"filter_passes",label:"Filter Passes",min:1.0,max:6.0,default:3.0,step:1.0,is_bool:false },
];

pub fn preset_index(name: &str) -> usize {
    PRESET_NAMES.iter().position(|n| *n == name).unwrap_or(0)
}
pub fn preset_name(index: usize) -> &'static str {
    PRESET_NAMES.get(index).copied().unwrap_or("Custom")
}
pub fn default_settings() -> Map<String, Value> {
    let mut m = Map::new();
    for p in PARAMS {
        m.insert(p.key.into(), if p.is_bool { Value::Bool(p.default >= 0.5) } else { Value::from(p.default) });
    }
    m.insert("letterbox_to_4_3".into(), Value::Bool(true));
    m.insert("preset".into(), Value::String("Custom".into()));
    m
}
fn set(m: &mut Map<String, Value>, key: &str, value: f64) {
    m.insert(key.into(), Value::from(value));
}
fn built_in_base() -> Map<String, Value> {
    // These are the clean values assigned by the source plug-in before each
    // non-Custom preset is applied (distinct from the first-install defaults).
    let mut m = default_settings();
    for (k,v) in [
        ("brightness",0.0),("contrast",1.0),("saturation",1.0),("tint_degrees",0.0),("sharpness",0.0),
        ("chroma_delay_pixels",0.0),("overscan_reveal",0.0),("h_lock_instability",0.0),
        ("v_hold_instability",0.0),("burst_lock_instability",0.0),("noise_stddev_ire",0.0),
        ("multipath_gain",0.0),("multipath_delay_samples",24.0),("multipath_ensemble",0.0),
        ("line_time_jitter_samples",0.0),("afc_hunt",0.0),("rf_drift",0.0),("am_nonlinearity",0.0),
        ("impulse_noise",0.0),("agc_pump",0.0),("hum",0.0),("chroma_flutter",0.0),("yc_crosstalk",0.0),
        ("h_sync_noise_ire",0.0),("v_sync_noise_ire",0.0),("burst_noise_ire",0.0),("vhs_tracking",0.0),
        ("vhs_wrinkle",0.0),("vhs_head_switch",0.0),("vhs_dropouts",0.0),("noise_color",0.0),("group_delay",0.0),
        ("luma_cutoff_hz",4.2),("i_cutoff_hz",1.1),("q_cutoff_hz",0.45),
        ("chroma_mod_scale",1.0),("filter_passes",3.0),
    ] { set(&mut m,k,v); }
    m.insert("comb_filter".into(),Value::Bool(true));
    m.insert("dot_crawl".into(),Value::Bool(false));
    m.insert("letterbox_to_4_3".into(),Value::Bool(true));
    m
}
pub fn preset_settings(name: &str) -> Map<String, Value> {
    if name == "Custom" { return default_settings(); }
    let mut m = built_in_base();
    match name {
        "Clean" => {},
        "Good RF" => {
            for (k,v) in [("chroma_mod_scale",0.88),("noise_stddev_ire",1.0),("noise_color",0.25),
                ("multipath_gain",0.05),("multipath_delay_samples",24.0),("am_nonlinearity",0.02),
                ("yc_crosstalk",0.03),("h_sync_noise_ire",0.2),("v_sync_noise_ire",0.2),
                ("burst_noise_ire",0.3),("group_delay",0.05)] { set(&mut m,k,v); }
        },
        "Average RF" => {
            for (k,v) in [("chroma_mod_scale",0.88),("noise_stddev_ire",2.5),("noise_color",0.35),
                ("multipath_gain",0.12),("multipath_delay_samples",28.0),("multipath_ensemble",0.15),
                ("line_time_jitter_samples",0.15),("afc_hunt",0.08),("rf_drift",0.05),
                ("am_nonlinearity",0.06),("agc_pump",0.03),("hum",0.04),("chroma_flutter",0.04),
                ("yc_crosstalk",0.08),("h_sync_noise_ire",1.0),("v_sync_noise_ire",0.6),
                ("burst_noise_ire",1.0),("group_delay",0.15)] { set(&mut m,k,v); }
        },
        "Bad RF" => {
            for (k,v) in [("chroma_mod_scale",0.88),("noise_stddev_ire",5.0),("noise_color",0.50),
                ("multipath_gain",0.25),("multipath_delay_samples",32.0),("multipath_ensemble",0.30),
                ("line_time_jitter_samples",0.45),("afc_hunt",0.15),("rf_drift",0.15),
                ("am_nonlinearity",0.12),("impulse_noise",0.10),("agc_pump",0.08),("hum",0.08),
                ("chroma_flutter",0.08),("yc_crosstalk",0.12),("h_sync_noise_ire",3.0),
                ("v_sync_noise_ire",2.0),("burst_noise_ire",3.5),("h_lock_instability",0.10),
                ("v_hold_instability",0.06),("burst_lock_instability",0.10),("group_delay",0.25)] { set(&mut m,k,v); }
        },
        "Good VHS" => {
            for (k,v) in [("luma_cutoff_hz",3.0),("i_cutoff_hz",0.5),("q_cutoff_hz",0.3),
                ("filter_passes",2.0),("chroma_mod_scale",0.80),("saturation",0.95),("tint_degrees",0.5),
                ("chroma_delay_pixels",0.3),("noise_stddev_ire",0.8),("noise_color",0.35),
                ("line_time_jitter_samples",0.05),("am_nonlinearity",0.02),("chroma_flutter",0.03),
                ("yc_crosstalk",0.05),("h_sync_noise_ire",0.3),("burst_noise_ire",0.4),
                ("burst_lock_instability",0.02),("vhs_head_switch",0.30),("group_delay",0.08)] { set(&mut m,k,v); }
        },
        "Dirty Head VHS" => {
            for (k,v) in [("luma_cutoff_hz",3.0),("i_cutoff_hz",0.5),("q_cutoff_hz",0.3),
                ("filter_passes",2.0),("chroma_mod_scale",0.80),("brightness",0.01),("contrast",0.97),
                ("saturation",0.88),("tint_degrees",1.0),("chroma_delay_pixels",0.5),("noise_stddev_ire",2.0),
                ("noise_color",0.45),("line_time_jitter_samples",0.10),("am_nonlinearity",0.03),
                ("agc_pump",0.02),("hum",0.02),("chroma_flutter",0.08),("yc_crosstalk",0.10),
                ("h_sync_noise_ire",0.8),("v_sync_noise_ire",0.4),("burst_noise_ire",1.5),
                ("burst_lock_instability",0.05),("vhs_head_switch",0.50),("vhs_dropouts",0.15),
                ("group_delay",0.15)] { set(&mut m,k,v); }
        },
        "Damaged Tape VHS" => {
            for (k,v) in [("luma_cutoff_hz",2.8),("i_cutoff_hz",0.45),("q_cutoff_hz",0.28),
                ("filter_passes",2.0),("chroma_mod_scale",0.78),("brightness",0.02),("contrast",0.92),
                ("saturation",0.75),("tint_degrees",2.0),("chroma_delay_pixels",1.0),("h_lock_instability",0.08),
                ("v_hold_instability",0.06),("burst_lock_instability",0.15),("noise_stddev_ire",4.0),
                ("noise_color",0.55),("line_time_jitter_samples",0.30),("am_nonlinearity",0.08),
                ("impulse_noise",0.04),("agc_pump",0.06),("hum",0.04),("chroma_flutter",0.20),
                ("yc_crosstalk",0.18),("h_sync_noise_ire",2.5),("v_sync_noise_ire",1.5),
                ("burst_noise_ire",3.5),("vhs_tracking",0.20),("vhs_wrinkle",0.20),
                ("vhs_head_switch",0.60),("vhs_dropouts",0.25),("group_delay",0.25)] { set(&mut m,k,v); }
        },
        _ => return default_settings(),
    }
    m.insert("preset".into(),Value::String(name.to_string()));
    m
}

#[cfg(windows)]
extern "C" {
    fn vhs_analog_ntsc_param_count() -> u32;
    fn vhs_analog_ntsc_process_frame(
        rgb_in: *const u8, rgb_out: *mut u8, frame_index: u32,
        param_values: *const f32, param_count: u32,
    ) -> i32;
}

fn sample_rgba(src:&[u8],w:usize,h:usize,x:f32,y:f32,c:usize)->f32 {
    let x=x.clamp(0.0,(w.saturating_sub(1)) as f32);
    let y=y.clamp(0.0,(h.saturating_sub(1)) as f32);
    let x0=x.floor() as usize; let y0=y.floor() as usize;
    let x1=(x0+1).min(w-1); let y1=(y0+1).min(h-1);
    let fx=x-x0 as f32; let fy=y-y0 as f32;
    let a=src[(y0*w+x0)*4+c] as f32;
    let b=src[(y0*w+x1)*4+c] as f32;
    let d=src[(y1*w+x0)*4+c] as f32;
    let e=src[(y1*w+x1)*4+c] as f32;
    (a+(b-a)*fx)*(1.0-fy)+(d+(e-d)*fx)*fy
}
fn sample_rgb(src:&[u8],w:usize,h:usize,x:f32,y:f32,c:usize)->f32 {
    let x=x.clamp(0.0,(w.saturating_sub(1)) as f32);
    let y=y.clamp(0.0,(h.saturating_sub(1)) as f32);
    let x0=x.floor() as usize; let y0=y.floor() as usize;
    let x1=(x0+1).min(w-1); let y1=(y0+1).min(h-1);
    let fx=x-x0 as f32; let fy=y-y0 as f32;
    let a=src[(y0*w+x0)*3+c] as f32;
    let b=src[(y0*w+x1)*3+c] as f32;
    let d=src[(y1*w+x0)*3+c] as f32;
    let e=src[(y1*w+x1)*3+c] as f32;
    (a+(b-a)*fx)*(1.0-fy)+(d+(e-d)*fx)*fy
}

/// Returns true if the native processor accepted and rendered the frame.
pub fn apply_rgba8(rgba:&mut [u8],width:usize,height:usize,frame:usize,settings:&Map<String,Value>)->bool {
    if width==0 || height==0 || rgba.len()<width.saturating_mul(height).saturating_mul(4) { return false; }
    #[cfg(not(windows))]
    { let _=(rgba,width,height,frame,settings); return false; }
    #[cfg(windows)]
    {
        const W:usize=720; const H:usize=480;
        if unsafe { vhs_analog_ntsc_param_count() as usize } != PARAMS.len() { return false; }
        let letterbox=settings.get("letterbox_to_4_3").and_then(Value::as_bool).unwrap_or(true);
        let source_aspect=width as f32/height as f32;
        let target_aspect=W as f32/H as f32;
        let (sx,sy,sw,sh,dx,dy,dw,dh)=if letterbox {
            let scale=(W as f32/width as f32).min(H as f32/height as f32);
            let dw=(width as f32*scale).round().clamp(1.0,W as f32) as usize;
            let dh=(height as f32*scale).round().clamp(1.0,H as f32) as usize;
            (0.0,0.0,width as f32,height as f32,(W-dw)/2,(H-dh)/2,dw,dh)
        } else if source_aspect>target_aspect {
            let sw=height as f32*target_aspect;
            ((width as f32-sw)*0.5,0.0,sw,height as f32,0,0,W,H)
        } else {
            let sh=width as f32/target_aspect;
            (0.0,(height as f32-sh)*0.5,width as f32,sh,0,0,W,H)
        };
        let mut rgb_in=vec![0u8;W*H*3];
        for y in 0..dh { for x in 0..dw {
            let src_x=sx+((x as f32+0.5)*sw/dw as f32)-0.5;
            let src_y=sy+((y as f32+0.5)*sh/dh as f32)-0.5;
            let dst=((dy+y)*W+(dx+x))*3;
            for c in 0..3 {
                rgb_in[dst+c]=sample_rgba(rgba,width,height,src_x,src_y,c).round().clamp(0.0,255.0) as u8;
            }
        }}
        let mut rgb_out=vec![0u8;W*H*3];
        let frame_seed=(frame as u32).wrapping_add(1);
        let values:Vec<f32>=PARAMS.iter().map(|p| {
            let v=if matches!(p.key,"decoder_random_seed"|"effects_random_seed") {
                frame_seed as f64
            } else {
                settings.get(p.key).and_then(Value::as_f64)
                    .or_else(||settings.get(p.key).and_then(Value::as_bool).map(|b|if b{1.0}else{0.0}))
                    .unwrap_or(p.default).clamp(p.min,p.max)
            };
            if matches!(p.key,"luma_cutoff_hz"|"i_cutoff_hz"|"q_cutoff_hz") {
                (v*1_000_000.0) as f32
            } else { v as f32 }
        }).collect();
        let ok=unsafe { vhs_analog_ntsc_process_frame(rgb_in.as_ptr(),rgb_out.as_mut_ptr(),
            frame as u32,values.as_ptr(),values.len() as u32) };
        if ok==0 { return false; }
        // Match the source plug-in: scale the complete 720x480 decoded
        // composite frame to the output, retaining any letterbox bars created
        // before encoding instead of cropping them away on the return path.
        for y in 0..height { for x in 0..width {
            let out_x=((x as f32+0.5)*W as f32/width as f32)-0.5;
            let out_y=((y as f32+0.5)*H as f32/height as f32)-0.5;
            let dst=(y*width+x)*4;
            for c in 0..3 {
                rgba[dst+c]=sample_rgb(&rgb_out,W,H,out_x,out_y,c).round().clamp(0.0,255.0) as u8;
            }
        }}
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parameter_catalog_is_unique_and_matches_native_table_contract() {
        assert_eq!(PARAMS.len(),41);
        let mut ids=std::collections::HashSet::new();
        let mut keys=std::collections::HashSet::new();
        for p in PARAMS {
            assert!(ids.insert(p.id));
            assert!(keys.insert(p.key));
            assert!(p.min<=p.default && p.default<=p.max, "{}",p.key);
        }
        assert_eq!(preset_name(preset_index("Good RF")),"Good RF");
        let luma=PARAMS.iter().find(|p|p.key=="luma_cutoff_hz").unwrap();
        assert_eq!((luma.min,luma.max,luma.default),(0.5,6.0,4.2));
        let good_vhs=preset_settings("Good VHS");
        assert_eq!(good_vhs["luma_cutoff_hz"].as_f64(),Some(3.0));
        assert_eq!(good_vhs["i_cutoff_hz"].as_f64(),Some(0.5));
        assert_eq!(good_vhs["q_cutoff_hz"].as_f64(),Some(0.3));
    }
    #[test]
    fn source_presets_keep_exact_rf_values_and_clean_custom_defaults() {
        let custom=default_settings();
        assert_eq!(custom["saturation"].as_f64(),Some(0.9));
        assert_eq!(custom["chroma_mod_scale"].as_f64(),Some(0.88));
        let good=preset_settings("Good RF");
        assert_eq!(good["noise_stddev_ire"].as_f64(),Some(1.0));
        assert_eq!(good["multipath_gain"].as_f64(),Some(0.05));
        let damaged=preset_settings("Damaged Tape VHS");
        assert_eq!(damaged["vhs_dropouts"].as_f64(),Some(0.25));
        assert_eq!(damaged["luma_cutoff_hz"].as_f64(),Some(2.8));
    }
}
