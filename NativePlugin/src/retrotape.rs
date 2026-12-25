// RetroTape CPU port for After Effects.
// Derived from SKBv0/ComfyUI_RetroTape (Apache-2.0).
// Ported from ntsc_core.py; ComfyUI preview/device/video plumbing is not included.
use ntscrt_engine::serde_json::{Map, Value};
use std::sync::OnceLock;

const PRESET_DATA: &str = include_str!("../assets/retrotape_presets.json");
pub const PRESET_NAMES: [&str; 19] = [
    "yobelkcip", "Master Nama", "RGM", "JaneLon", "Sun Bleached",
    "First Gen", "Home Movie 1987", "Rental Copy", "Film Transfer",
    "Late Night Broadcast", "Broadcast Dirty", "Weather Channel",
    "Security Cam", "Kinescope", "AE Punch", "Chrome Dream",
    "Bootleg Anime", "Damaged Tape", "Tracking Hell",
];
const RATE: f32 = (315_000_000.0 / 88.0) as f32 * 4.0;
const TEMPORAL_EPOCH: usize = 4;
const BLACK_PEDESTAL: f32 = 46.0;
const RING_TAPS: [f32; 7] = [0.16, -0.30, 0.42, 1.0, -0.42, 0.30, -0.16];

fn catalog() -> &'static Value {
    static CATALOG: OnceLock<Value> = OnceLock::new();
    CATALOG.get_or_init(|| ntscrt_engine::serde_json::from_str(PRESET_DATA).unwrap_or(Value::Null))
}
pub fn preset_value(name: &str, key: &str) -> Option<f64> {
    catalog().get("presets")?.get(name)?.get(key)?.as_f64()
}
pub fn preset_settings(name: &str) -> Map<String, Value> {
    catalog().get("presets").and_then(|p| p.get(name)).and_then(Value::as_object).cloned().unwrap_or_default()
}
pub fn preset_bool(name: &str, key: &str) -> Option<bool> {
    catalog().get("presets")?.get(name)?.get(key)?.as_bool()
}
pub fn preset_index(name: &str) -> usize {
    if name == "None" { 0 } else { PRESET_NAMES.iter().position(|n| *n == name).map(|i| i + 1).unwrap_or(3) }
}
pub fn preset_name(index: usize) -> &'static str {
    if index == 0 { "None" } else { PRESET_NAMES.get(index - 1).copied().unwrap_or("RGM") }
}

/// Neutral starting values for the None selection: no tape, noise, tracking,
/// scanline, color, or signal damage is applied until the user changes a knob.
pub fn neutral_settings() -> Map<String, Value> {
    let mut m = Map::new();
    for (key, value) in [
        ("blend",1.0),("saturation",1.0),("black_lift",0.0),("ringing",0.0),
        ("tracking_jitter",0.0),("tape_warp",0.0),("dropouts",0.0),("ghosting",0.0),
        ("scanlines",0.0),("color_drift",0.0),("luma_smear",0.0),("interlace",0.0),
        ("vertical_roll",0.0),("analog_glow",0.0),("seed",0.0),("video_noise",0.0),
        ("chroma_noise",0.0),("chroma_phase_noise",0.0),("chroma_loss",0.0),
        ("color_bleed_h",0.0),("color_bleed_v",0.0),("ringing_power",1.0),
        ("vhs_edge_wave",0.0),("scanline_phase",90.0),("scanline_offset",0.0),
        ("chroma_delay",0.0),
    ] { m.insert(key.into(), Value::from(value)); }
    m.insert("preset".into(), Value::String("None".into()));
    m.insert("vhs_enabled".into(), Value::Bool(false));
    m.insert("head_switching".into(), Value::Bool(false));
    m
}

/// Return true when None still contains only neutral values. In that state
/// the host must bypass the processor entirely to preserve every input bit.
pub fn is_noop(map: &Map<String, Value>) -> bool {
    let number = |key: &str, default: f64| map.get(key).and_then(Value::as_f64).unwrap_or(default);
    let boolean = |key: &str| map.get(key).and_then(Value::as_bool).unwrap_or(false);
    number("blend",1.0) >= 1.0
        && (number("saturation",1.0)-1.0).abs() < 1e-8
        && number("black_lift",0.0) == 0.0
        && ["ringing","tracking_jitter","tape_warp","dropouts","ghosting","scanlines",
            "color_drift","luma_smear","interlace","vertical_roll","analog_glow",
            "video_noise","chroma_noise","chroma_phase_noise","chroma_loss",
            "color_bleed_h","color_bleed_v","vhs_edge_wave","chroma_delay"]
            .iter().all(|key| number(key,0.0)==0.0)
        && !boolean("vhs_enabled")
        && !boolean("head_switching")
}

#[derive(Clone)]
struct Settings {
    blend: f32, seed: u64, video_noise: f32, chroma_noise: f32,
    chroma_phase_noise: f32, chroma_loss: f32, color_bleed_h: f32,
    color_bleed_v: f32, ringing: f32, ringing_power: f32,
    vhs_enabled: bool, vhs_edge_wave: f32, head_switching: bool,
    scanline_phase: f32, scanline_offset: f32, chroma_delay: f32,
    tracking_jitter: f32, tape_warp: f32, dropouts: f32, ghosting: f32,
    scanlines: f32, color_drift: f32, luma_smear: f32, interlace: f32,
    vertical_roll: f32, analog_glow: f32, saturation: f32, black_lift: f32,
}
impl Settings {
    fn from_map(map: &Map<String, Value>) -> Self {
        let name = map.get("preset").and_then(Value::as_str).unwrap_or("RGM");
        let name = if name == "None" || PRESET_NAMES.contains(&name) { name } else { "RGM" };
        let f = |key: &str, default: f64, lo: f64, hi: f64| -> f32 {
            map.get(key).and_then(Value::as_f64).filter(|v| v.is_finite())
                .unwrap_or_else(|| preset_value(name, key).unwrap_or(default))
                .clamp(lo, hi) as f32
        };
        let b = |key: &str, default: bool| -> bool {
            map.get(key).and_then(Value::as_bool).unwrap_or_else(|| preset_bool(name, key).unwrap_or(default))
        };
        Self {
            blend: f("blend", 1.0, 0.0, 1.0),
            seed: map.get("seed").and_then(Value::as_f64).unwrap_or_else(|| preset_value(name,"seed").unwrap_or(0.0))
                .round().clamp(0.0,2_147_483_647.0) as u64,
            video_noise: f("video_noise", 0.0, 0.0, 9000.0),
            chroma_noise: f("chroma_noise", 0.0, 0.0, 32768.0),
            chroma_phase_noise: f("chroma_phase_noise", 0.0, 0.0, 120.0),
            chroma_loss: f("chroma_loss", 0.0, 0.0, 5000.0),
            color_bleed_h: f("color_bleed_h", 0.0, 0.0, 24.0),
            color_bleed_v: f("color_bleed_v", 0.0, 0.0, 12.0),
            ringing: f("ringing", 0.0, 0.0, 1.0),
            ringing_power: f("ringing_power", 1.0, 1.0, 12.0),
            vhs_enabled: b("vhs_enabled", name != "None"), vhs_edge_wave: f("vhs_edge_wave", 0.0, 0.0, 12.0),
            head_switching: b("head_switching", false),
            scanline_phase: f("scanline_phase", 90.0, 0.0, 270.0),
            scanline_offset: f("scanline_offset", 0.0, 0.0, 3.0),
            chroma_delay: f("chroma_delay", 0.0, 0.0, 24.0),
            tracking_jitter: f("tracking_jitter", 0.0, 0.0, 12.0),
            tape_warp: f("tape_warp", 0.0, 0.0, 18.0),
            dropouts: f("dropouts", 0.0, 0.0, 1.0),
            ghosting: f("ghosting", 0.0, 0.0, 1.0),
            scanlines: f("scanlines", 0.0, 0.0, 1.0),
            color_drift: f("color_drift", 0.0, 0.0, 1.0),
            luma_smear: f("luma_smear", 0.0, 0.0, 1.0),
            interlace: f("interlace", 0.0, 0.0, 1.0),
            vertical_roll: f("vertical_roll", 0.0, 0.0, 1.0),
            analog_glow: f("analog_glow", 0.0, 0.0, 1.0),
            saturation: f("saturation", 1.0, 0.0, 2.0),
            black_lift: f("black_lift", 0.0, 0.0, 1.0),
        }
    }
}

#[derive(Clone)]
struct Plane { w: usize, h: usize, d: Vec<f32> }
impl Plane {
    fn new(w: usize, h: usize) -> Self { Self { w, h, d: vec![0.0; w*h] } }
    fn at(&self, x: usize, y: usize) -> f32 { self.d[y*self.w+x] }
    fn set(&mut self, x: usize, y: usize, v: f32) { self.d[y*self.w+x]=v; }
    fn same(&self) -> Self { self.clone() }
}
#[derive(Clone)]
struct Rng { state: u64, spare: Option<f32> }
impl Rng {
    fn new(seed: u64) -> Self { Self { state: seed.wrapping_add(0x9E3779B97F4A7C15), spare: None } }
    fn u64(&mut self) -> u64 {
        self.state=self.state.wrapping_add(0x9E3779B97F4A7C15);
        let mut z=self.state; z=(z^(z>>30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z=(z^(z>>27)).wrapping_mul(0x94D049BB133111EB); z^(z>>31)
    }
    fn f(&mut self) -> f32 { ((self.u64()>>40) as f32) / 16_777_216.0 }
    fn range(&mut self, lo: usize, hi: usize) -> usize { if hi<=lo {lo} else {lo+(self.u64() as usize % (hi-lo))} }
    fn normal(&mut self) -> f32 {
        if let Some(v)=self.spare.take(){return v;}
        let u1=self.f().max(1e-7); let u2=self.f();
        let r=(-2.0*u1.ln()).sqrt(); let a=std::f32::consts::TAU*u2;
        self.spare=Some(r*a.sin()); r*a.cos()
    }
    fn poisson(&mut self, lambda: f32) -> usize {
        if lambda<=0.0{return 0;} if lambda>30.0{return (lambda+lambda.sqrt()*self.normal()).max(0.0) as usize;}
        let limit=(-lambda).exp(); let mut p=1.0; let mut k=0;
        loop {k+=1;p*=self.f();if p<=limit{return k-1;}if k>256{return k-1;}}
    }
}
fn mix_seed(seed:u64, frame:usize, mul:u64)->u64 {
    seed.wrapping_mul(mul).wrapping_add((frame as u64).wrapping_mul(1009)) & 0xFFFF_FFFF
}
fn reflect(i:isize,n:usize)->usize {
    if n<=1{return 0;} let mut x=i; let m=n as isize;
    while x<0 || x>=m { if x<0{x=-x;} if x>=m{x=2*m-x-2;} }
    x as usize
}
fn shift(p:&Plane,dx:isize,dy:isize)->Plane {
    if dx==0&&dy==0{return p.clone();}
    let mut o=Plane::new(p.w,p.h);
    for y in 0..p.h {for x in 0..p.w {
        let sx=(x as isize-dx).clamp(0,p.w.saturating_sub(1) as isize) as usize;
        let sy=(y as isize-dy).clamp(0,p.h.saturating_sub(1) as isize) as usize;
        o.set(x,y,p.at(sx,sy));
    }} o
}
fn shift_rows(p:&Plane,shifts:&[i32])->Plane {
    let mut o=Plane::new(p.w,p.h);
    for y in 0..p.h {let s=*shifts.get(y).unwrap_or(&0) as isize;
        for x in 0..p.w {let sx=(x as isize-s).clamp(0,p.w.saturating_sub(1) as isize) as usize;o.set(x,y,p.at(sx,y));}
    } o
}
fn lowpass(p:&Plane,cutoff:f32,passes:usize,hscale:f32)->Plane {
    if passes==0{return p.clone();}
    let tau=1.0/(cutoff*std::f32::consts::TAU);
    let interval=1.0/(RATE*hscale.max(0.05));
    let alpha=interval/(tau+interval);
    let mut out=p.clone();
    for _ in 0..passes {for y in 0..p.h {let mut prev=0.0;for x in 0..p.w {
        let i=y*p.w+x; let v=alpha*out.d[i]+(1.0-alpha)*prev;out.d[i]=v;prev=v;
    }}}
    out
}
fn gaussian(p:&Plane,sigma_x:f32,sigma_y:f32)->Plane {
    if sigma_x<=0.0&&sigma_y<=0.0{return p.clone();}
    let mut cur=p.clone();
    for (sigma,horiz) in [(sigma_x,true),(sigma_y,false)] {
        if sigma<=0.0{continue;}
        let radius=(sigma*3.0).ceil().max(1.0) as isize;
        let mut kernel=Vec::new();let mut sum=0.0;
        for i in -radius..=radius {let v=(-0.5*(i as f32/sigma).powi(2)).exp();kernel.push(v);sum+=v;}
        for v in &mut kernel{*v/=sum;}
        let mut next=Plane::new(p.w,p.h);
        for y in 0..p.h {for x in 0..p.w {let mut v=0.0;
            for (k,weight) in (-radius..=radius).zip(kernel.iter()) {
                let (sx,sy)=if horiz{(reflect(x as isize+k,p.w),y)}else{(x,reflect(y as isize+k,p.h))};
                v+=cur.at(sx,sy)*weight;
            } next.set(x,y,v);
        }} cur=next;
    } cur
}
fn rgb_yiq(rgb:&[u8],w:usize,h:usize)->(Plane,Plane,Plane) {
    let mut y=Plane::new(w,h);let mut i=Plane::new(w,h);let mut q=Plane::new(w,h);
    for n in 0..w*h {let r=rgb[n*4] as f32;let g=rgb[n*4+1] as f32;let b=rgb[n*4+2] as f32;
        y.d[n]=0.299*r+0.587*g+0.114*b;i.d[n]=0.596*r-0.274*g-0.322*b;q.d[n]=0.211*r-0.523*g+0.312*b;
    }(y,i,q)
}
fn yiq_rgb(y:&Plane,i:&Plane,q:&Plane,out:&mut [u8],w:usize,h:usize) {
    for n in 0..w*h {let yy=y.d[n];let ii=i.d[n];let qq=q.d[n];
        out[n*4]=(yy+0.956*ii+0.621*qq).round().clamp(0.0,255.0) as u8;
        out[n*4+1]=(yy-0.272*ii-0.647*qq).round().clamp(0.0,255.0) as u8;
        out[n*4+2]=(yy-1.106*ii+1.703*qq).round().clamp(0.0,255.0) as u8;
    }
}
fn color_drift(i:&Plane,q:&Plane,s:&Settings,frame:usize,vscale:f32)->(Plane,Plane) {
    let a=s.color_drift;if a<=0.0{return(i.clone(),q.clone());}
    let base=((frame as f32)*0.19+s.seed as f32*0.00011).sin()*a*0.36;
    let mut oi=Plane::new(i.w,i.h);let mut oq=Plane::new(i.w,i.h);
    for y in 0..i.h {let row=y as f32;
        let angle=base+(row*((0.013+a*0.007)/vscale)+frame as f32*0.11).sin()*a*0.16;
        let sn=angle.sin();let cs=angle.cos();let gain=1.0+a*0.16;
        for x in 0..i.w {let n=y*i.w+x;oi.d[n]=(i.d[n]*cs-q.d[n]*sn)*gain;oq.d[n]=(i.d[n]*sn+q.d[n]*cs)*gain;}
    }(oi,oq)
}
fn resample_taps(scale:f32)->Vec<f32>{
    let len=((7.0*scale).round() as usize).max(3)|1;
    if len==7{return RING_TAPS.to_vec();}
    let mut v=Vec::with_capacity(len);
    for j in 0..len {let t=j as f32/(len-1) as f32*6.0;let a=t.floor() as usize;let b=(a+1).min(6);let f=t-a as f32;v.push(RING_TAPS[a]*(1.0-f)+RING_TAPS[b]*f);}
    let old:f32=RING_TAPS.iter().sum();let sum:f32=v.iter().sum();if sum.abs()>1e-6{for x in &mut v{*x*=old/sum;}}v
}
fn ringing(y:&Plane,s:&Settings,hscale:f32)->Plane {
    if s.ringing<=0.0{return y.clone();}
    let sigma=(1.25+s.ringing_power*0.15)*hscale;let blur=gaussian(y,sigma,sigma);
    let mut edge=y.clone();for n in 0..edge.d.len(){edge.d[n]-=blur.d[n];}
    let taps=resample_taps(hscale);let radius=(taps.len()/2) as isize;let mut ring=Plane::new(y.w,y.h);
    for row in 0..y.h {for x in 0..y.w {let mut v=0.0;for (j,t) in taps.iter().enumerate(){let sx=reflect(x as isize+j as isize-radius,y.w);v+=edge.at(sx,row)*t;}ring.set(x,row,v);}}
    let forward=(s.ringing_power*hscale).round().max(1.0) as isize;
    let backward=(((s.ringing_power.floor() as i32/2).max(1) as f32)*hscale).round().max(1.0) as isize;
    let f=shift(&edge,forward,0);let b=shift(&edge,-backward,0);
    let mut out=y.clone();for n in 0..out.d.len(){let r=ring.d[n]*s.ringing*(1.05+s.ringing_power*0.22);let echo=(f.d[n]-b.d[n])*s.ringing*0.22;out.d[n]+=r+echo;}out
}
fn composite(y:&Plane,i:&Plane,q:&Plane,s:&Settings,hscale:f32,vscale:f32)->(Plane,Plane,Plane){
    let mut yy=y.clone();for row in 0..y.h{let phase=(row as f32/vscale)*s.scanline_phase.to_radians();
        for x in 0..y.w {let carrier=(((x as f32/hscale+s.scanline_offset)*std::f32::consts::FRAC_PI_2)+phase).sin()*(i.at(x,row).hypot(q.at(x,row)))*(0.045+s.scanlines*0.065);yy.set(x,row,y.at(x,row)+carrier);}
    }(yy,lowpass(i,1_300_000.0,3,hscale),lowpass(q,600_000.0,3,hscale))
}
fn noise(y:&Plane,i:&Plane,q:&Plane,s:&Settings,rng:&mut Rng,hscale:f32)->(Plane,Plane,Plane){
    let mut yy=y.clone();let mut ii=i.clone();let mut qq=q.clone();
    if s.video_noise>0.0 {
        let sigma=s.video_noise/9000.0*42.0;
        let mut n=Plane::new(y.w,y.h);
        for v in &mut n.d{*v=rng.normal()*sigma;}
        n=lowpass(&n,2_000_000.0,1,hscale);
        let mut fine=Plane::new(y.w,y.h);
        for v in &mut fine.d{*v=rng.normal()*sigma*0.28;}
        for k in 0..n.d.len(){yy.d[k]+=n.d[k]+fine.d[k];}
    }
    if s.chroma_noise>0.0 {
        let sigma=s.chroma_noise/32768.0*82.0;
        for v in &mut ii.d{*v+=rng.normal()*sigma;}
        for v in &mut qq.d{*v+=rng.normal()*sigma;}
    }
    if s.chroma_phase_noise>0.0 {
        let mut row_angles=vec![0.0f32;i.h];
        for v in &mut row_angles{*v=rng.normal()*s.chroma_phase_noise/120.0*0.72;}
        for row in 0..i.h {let angle=row_angles[row];let sn=angle.sin();let cs=angle.cos();
            for x in 0..i.w{let n=row*i.w+x;let a=ii.d[n];let b=qq.d[n];ii.d[n]=a*cs-b*sn;qq.d[n]=a*sn+b*cs;}
        }
    }
    if s.chroma_loss>0.0 {
        let chance=(s.chroma_loss/65000.0).min(1.0);
        for row in 0..i.h{if rng.f()<chance{for x in 0..i.w{let n=row*i.w+x;ii.d[n]*=0.08;qq.d[n]*=0.08;}}}
    }
    (yy,ii,qq)
}
fn ghosting(y:&Plane,i:&Plane,q:&Plane,s:&Settings,hscale:f32)->(Plane,Plane,Plane){
    if s.ghosting<=0.0&&s.chroma_delay<=0.0{return(y.clone(),i.clone(),q.clone());}
    let mut yy=y.clone();let mut ii=i.clone();let mut qq=q.clone();
    if s.ghosting>0.0 {let delay=((s.chroma_delay*hscale+y.w as f32*s.ghosting*0.035).round() as isize).max(1);let second=((delay as f32*2.35) as isize).max(delay+1);let echo=shift(y,delay,0);let old=yy.clone();for n in 0..yy.d.len(){yy.d[n]=old.d[n]*(1.0-s.ghosting*0.18)+echo.d[n]*s.ghosting*0.15;}let echo2=shift(&yy,second,0);for n in 0..yy.d.len(){yy.d[n]+=echo2.d[n]*s.ghosting*0.06;}}
    if s.chroma_delay>0.0 {let d=(s.chroma_delay*hscale).round().max(1.0) as isize;let a=shift(i,d,0);let b=shift(q,(d/2).max(1),0);for n in 0..ii.d.len(){ii.d[n]=i.d[n]*0.35+a.d[n]*0.65;qq.d[n]=q.d[n]*0.45+b.d[n]*0.55;}}
    (yy,ii,qq)
}
fn one_pole_profile(seed:u64,epoch:usize,height:usize,amount:f32,vscale:f32,edge:bool)->Vec<f32>{
    let mul=if edge{3_732_913_099u64}else{2_654_435_761u64};let mut rng=Rng::new(seed.wrapping_mul(mul).wrapping_add(epoch as u64*40_503) & 0xFFFF_FFFF);
    let gain0: f32=if edge{0.08}else{0.055};let pole0: f32=if edge{0.92}else{0.945};
    let pole=pole0.powf(1.0/vscale.max(1e-6));let gain=gain0*((1.0-pole*pole)/(1.0-pole0*pole0)).max(1e-12).sqrt();
    let sigma=if edge{amount}else{amount*0.55};let mut out=vec![0.0;height];let mut prev=0.0;
    for v in &mut out{let raw=rng.normal()*sigma;prev=gain*raw+pole*prev;*v=prev;}out
}
fn tracking(y:&Plane,i:&Plane,q:&Plane,s:&Settings,frame:usize,hscale:f32,vscale:f32,rng:&mut Rng)->(Plane,Plane,Plane){
    if s.tracking_jitter<=0.0&&s.tape_warp<=0.0{return(y.clone(),i.clone(),q.clone());}
    let mut shifts=vec![0.0f32;y.h];let epoch=frame/TEMPORAL_EPOCH;let mix=(frame%TEMPORAL_EPOCH) as f32/TEMPORAL_EPOCH as f32;
    for row in 0..y.h {let rows=row as f32/vscale;
        if s.tape_warp>0.0 {let phase=frame as f32*0.17+s.seed as f32*0.0003;shifts[row]+=(rows*(0.020+s.tape_warp*0.0015)+phase).sin()*s.tape_warp*0.62+(rows*0.071+phase*1.9).sin()*s.tape_warp*0.28;}
    }
    if s.tracking_jitter>0.0 {let a=one_pole_profile(s.seed,epoch,y.h,s.tracking_jitter,vscale,false);let b=one_pole_profile(s.seed,epoch+1,y.h,s.tracking_jitter,vscale,false);
        for row in 0..y.h{shifts[row]+=a[row]*(1.0-mix)+b[row]*mix;}
        for _ in 0..(s.tracking_jitter/3.0) as usize {let start=rng.range(0,y.h);let length=rng.range((y.h/80).max(2),(y.h/18).max(3));let end=(start+length).min(y.h);let amount=rng.normal()*s.tracking_jitter*1.65;for row in start..end{let t=(row-start) as f32/(end-start).max(1) as f32;shifts[row]+=amount*(1.0-t);}}
    }
    let limit=(y.w/3).max(1) as f32;let shifts:Vec<i32>=shifts.iter().map(|v|(v*hscale).round().clamp(-limit,limit) as i32).collect();
    (shift_rows(y,&shifts),shift_rows(i,&shifts),shift_rows(q,&shifts))
}
fn roll_rows(p:&Plane,offset:isize)->Plane{let mut o=Plane::new(p.w,p.h);for y in 0..p.h{let sy=(y as isize-offset).rem_euclid(p.h as isize) as usize;for x in 0..p.w{o.set(x,y,p.at(x,sy));}}o}
fn interlace_roll(y:&Plane,i:&Plane,q:&Plane,s:&Settings,frame:usize,hscale:f32,vscale:f32)->(Plane,Plane,Plane){
    let mut yy=y.clone();let mut ii=i.clone();let mut qq=q.clone();
    if s.vertical_roll>0.0 {let offset=((frame as f32*0.23+s.seed as f32*0.00017).sin()*s.vertical_roll*y.h as f32*0.045).round() as isize;if offset!=0{yy=roll_rows(&yy,offset);ii=roll_rows(&ii,offset);qq=roll_rows(&qq,offset);}}
    if s.interlace<=0.0||y.h<2{return(yy,ii,qq);}
    let step=(hscale).round().max(1.0) as isize;
    let y_pos=shift(&yy,step,0);let y_neg=shift(&yy,-step,0);
    let i_shift=shift(&ii,step,0);let q_shift=shift(&qq,step,0);
    for row in 0..y.h {let refline=(row as f32/vscale).floor() as usize;if (refline+frame)%2==1{
        for x in 0..y.w {let n=row*y.w+x;let sy=if frame%2==0{y_pos.d[n]}else{y_neg.d[n]};yy.d[n]=yy.d[n]*(1.0-s.interlace*0.22)+sy*s.interlace*0.08;
            ii.d[n]=ii.d[n]*(1.0-s.interlace*0.16)+i_shift.d[n]*s.interlace*0.08;qq.d[n]=qq.d[n]*(1.0-s.interlace*0.16)+q_shift.d[n]*s.interlace*0.08;
        }
    }}(yy,ii,qq)
}
fn smear(y:&Plane,s:&Settings,hscale:f32)->Plane{
    let a=s.luma_smear;if a<=0.0{return y.clone();}
    let mut len=((3.0+a*23.0)*hscale).round().max(3.0) as usize;if len%2==0{len+=1;}
    let decay:Vec<f32>=(0..len).map(|k|(-3.2*k as f32/(len-1).max(1) as f32).exp()).collect();let sum:f32=decay.iter().sum();
    let weights:Vec<f32>=decay.iter().map(|v|v/sum).collect();let mut out=Plane::new(y.w,y.h);
    for row in 0..y.h{for x in 0..y.w{let mut m=0.0;let mut glow=0.0;for k in 0..len{let sx=x.saturating_sub(k);let v=y.at(sx,row);let wt=weights[k];m+=v*wt;glow+=(v-154.0).max(0.0)*wt;}
        let n=row*y.w+x;out.d[n]=y.d[n]*(1.0-a*0.18)+m*a*0.18+glow*a*0.22;
    }}out
}
fn dropouts(y:&mut Plane,i:&mut Plane,q:&mut Plane,s:&Settings,rng:&mut Rng,_hscale:f32,vscale:f32){
    // Tape-surface oxide loss is represented as short RF-envelope collapses.
    // A defect is a tapered, irregular dash across one recorded scanline,
    // not a solid rectangle or a black overlay. Its position and shape are
    // sampled in tape coordinates for each frame.
    let amount=s.dropouts.clamp(0.0,1.0);
    if amount<=0.0{return;}
    let mut loss=vec![0.0f32;y.w*y.h];
    let line_scale=vscale.max(0.05);
    let events=rng.poisson(amount*(y.h as f32/line_scale)*0.18);
    for _ in 0..events {
        let cx=rng.range(0,y.w) as f32;
        let cy=rng.range(0,y.h) as f32;
        // Most oxide flaws are only a few samples wide; a small tail are
        // longer dashes. Height is close to one line, occasionally two.
        let half_width=(0.8+rng.f().powi(2)*y.w as f32*0.009).max(1.0);
        let half_height=(0.28+rng.f()*0.48)*line_scale;
        let depth=0.38+rng.f()*0.57;
        let rough_a=0.72+rng.f()*0.56;
        let rough_b=0.72+rng.f()*0.56;
        let x0=(cx-half_width*1.7).floor().max(0.0) as usize;
        let x1=(cx+half_width*1.7).ceil().min(y.w as f32) as usize;
        let y0=(cy-half_height*1.8).floor().max(0.0) as usize;
        let y1=(cy+half_height*1.8).ceil().min(y.h as f32) as usize;
        for yy in y0..y1 { for xx in x0..x1 {
            let dx=(xx as f32-cx)/(half_width*rough_a);
            let dy=(yy as f32-cy)/(half_height*rough_b).max(0.35);
            let edge=(dx*dx+dy*dy).sqrt();
            if edge>=1.7 {continue;}
            // A rounded, noisy shoulder prevents hard rectangular edges.
            let local=1.0+(rng.f()-0.5)*0.16;
            let t=((1.7-edge*local)/0.85).clamp(0.0,1.0);
            let profile=t*t*(3.0-2.0*t);
            let n=yy*y.w+xx;
            loss[n]=loss[n].max(depth*profile);
        }}
    }
    // Sparse pinholes are individual RF sample losses, not pixel-sized
    // black squares. They are intentionally much rarer than the dash flaws.
    let pinholes=rng.poisson(amount*(y.w*y.h) as f32*0.000018);
    for _ in 0..pinholes {
        let n=rng.range(0,loss.len());
        loss[n]=loss[n].max(0.25+rng.f()*0.48);
    }

    // Convert oxide defects into a lost carrier envelope. The luma/chroma
    // attenuation follows the RF loss; it is not a direct RGB paint pass.
    let mut envelope=vec![0.0f32;loss.len()];
    for n in 0..loss.len() {
        let rf=(1.0-loss[n]).clamp(0.0,1.0);
        envelope[n]=rf;
        if loss[n]>0.0 {
            y.d[n]*=rf;
            i.d[n]*=rf;
            q.d[n]*=rf;
        }
    }

    // FM envelope detector: fast attack, slow reference decay and short
    // release hold. It flags sudden carrier collapses, not dark picture pixels.
    let mut flagged=vec![false;loss.len()];
    for row in 0..y.h {
        let base=row*y.w;
        let mut reference=0.0f32;
        for x in 0..y.w.min(120) {reference=reference.max(envelope[base+x]);}
        let mut env=envelope[base];
        let mut reference_level=reference.max(0.05);
        let mut active=false;
        let mut hold=0i32;
        for x in 0..y.w {
            let amp=envelope[base+x];
            env+=0.28*(amp-env);
            if env>reference_level {reference_level+=0.05*(env-reference_level);}
            else {reference_level*=0.99885;}
            let on=0.08f32.max(0.58*reference_level);
            let off=0.12f32.max(0.78*reference_level);
            if active {
                if env>off {hold-=1;if hold<=0{active=false;}}
                else {hold=14;}
            } else if env<on {active=true;hold=14;}
            flagged[base+x]=active;
        }
    }

    // A deck's one-horizontal-line dropout compensator replays the preceding
    // clean line at the same horizontal position. Tall flaws may repeat more
    // than one line; no compensation is invented where no clean line exists.
    let damaged_y=y.clone();
    let damaged_i=i.clone();
    let damaged_q=q.clone();
    for row in 0..y.h { for x in 0..y.w {
        let n=row*y.w+x;
        if !flagged[n] {continue;}
        for back in 1..=64usize.min(row) {
            let candidate=(row-back)*y.w+x;
            if !flagged[candidate] {
                y.d[n]=damaged_y.d[candidate];
                i.d[n]=damaged_i.d[candidate];
                q.d[n]=damaged_q.d[candidate];
                break;
            }
        }
    }}
}
fn scanlines(y:&Plane,s:&Settings,hscale:f32,vscale:f32)->Plane{
    let a=s.scanlines;if a<=0.0{return y.clone();}let mut o=y.clone();
    let triad=std::f32::consts::TAU/(3.0*hscale).max(1.0);
    for row in 0..y.h{let r=(row as f32/vscale).floor() as usize;let alternating=(r%2) as f32;
        for x in 0..y.w{let dark=((x as f32*triad+(row as f32/vscale)*0.03+s.scanline_offset).sin()*0.5+0.5)*0.08+0.16*alternating;
            o.set(x,row,y.at(x,row)*(1.0-dark*a));}
    }o
}
fn head_switch(y:&mut Plane,i:&mut Plane,q:&mut Plane,rng:&mut Rng){
    let band=(y.h as f32*0.045) as usize;let band=band.max(2);let start=y.h.saturating_sub(band);let base=((y.w as f32*0.035) as usize).max(4);
    for row in start..y.h{
        let decay=1.0-(row-start) as f32/band.max(1) as f32;let shift=((base as f32*decay) as usize).max(1);
        let original=y.d[row*y.w..(row+1)*y.w].to_vec();
        let noise:Vec<f32>=(0..y.w).map(|_|rng.normal()*8.0).collect();
        for x in 0..y.w{let sx=x.saturating_sub(shift);y.d[row*y.w+x]=original[sx]*(0.75+0.2*decay)+noise[x];}
        for x in 0..y.w{let n=row*y.w+x;i.d[n]*=0.45;q.d[n]*=0.45;}
    }
}
fn analog_glow(rgb:&mut [u8],w:usize,h:usize,amount:f32,hscale:f32){
    if amount<=0.0{return;}
    let sigma=(1.8+amount*5.0)*hscale;
    let mut channels=[Plane::new(w,h),Plane::new(w,h),Plane::new(w,h)];
    for n in 0..w*h{
        let r=rgb[n*4] as f32;let g=rgb[n*4+1] as f32;let b=rgb[n*4+2] as f32;
        let luma=0.299*r+0.587*g+0.114*b;
        let mask=((luma-135.0)/120.0).clamp(0.0,1.0);
        channels[0].d[n]=r*mask;channels[1].d[n]=g*mask;channels[2].d[n]=b*mask;
    }
    let gains=[0.696,0.473,0.301];
    for c in 0..3{
        let bloom=gaussian(&channels[c],sigma,sigma);
        for n in 0..w*h{rgb[n*4+c]=(rgb[n*4+c] as f32+bloom.d[n]*gains[c]*amount).round().clamp(0.0,255.0) as u8;}
    }
}
pub fn apply_rgba8(rgba:&mut [u8],width:usize,height:usize,frame:usize,settings:&Map<String,Value>){
    if width==0||height==0||rgba.len()<width*height*4{return;}
    let s=Settings::from_map(settings);
    // None with untouched neutral controls is a true pass-through, including
    // bypassing the composite low-pass stage below.
    if s.blend >= 1.0 && s.saturation == 1.0 && s.black_lift == 0.0
        && s.ringing == 0.0 && s.tracking_jitter == 0.0 && s.tape_warp == 0.0
        && s.dropouts == 0.0 && s.ghosting == 0.0 && s.scanlines == 0.0
        && s.color_drift == 0.0 && s.luma_smear == 0.0 && s.interlace == 0.0
        && s.vertical_roll == 0.0 && s.analog_glow == 0.0 && s.video_noise == 0.0
        && s.chroma_noise == 0.0 && s.chroma_phase_noise == 0.0 && s.chroma_loss == 0.0
        && s.color_bleed_h == 0.0 && s.color_bleed_v == 0.0 && s.chroma_delay == 0.0
        && !s.vhs_enabled && !s.head_switching && s.vhs_edge_wave == 0.0 {
        return;
    }
    let original=rgba.to_vec();
    let pad=(4-width%4)%4;let w=width+pad;let h=height;
    let mut padded=vec![0u8;w*h*4];
    for y in 0..h{for x in 0..w{let sx=reflect(x as isize,width);let a=(y*width+sx)*4;let b=(y*w+x)*4;padded[b..b+4].copy_from_slice(&original[a..a+4]);}}
    let hscale=(w as f32/720.0).max(0.05);let vscale=(h as f32/480.0).max(0.05);
    let (mut y,mut i,mut q)=rgb_yiq(&padded,w,h);
    let seed=s.seed;let mut rng=Rng::new(mix_seed(seed,frame,1_000_003));
    let mut slow=Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add((frame/TEMPORAL_EPOCH) as u64*40_503) & 0xFFFF_FFFF);
    let mut drng=Rng::new(seed.wrapping_mul(2_246_822_519).wrapping_add(((frame+TEMPORAL_EPOCH/2)/TEMPORAL_EPOCH) as u64*40_503) & 0xFFFF_FFFF);
    if s.saturation!=1.0{for n in 0..i.d.len(){i.d[n]*=s.saturation;q.d[n]*=s.saturation;}}
    if s.black_lift>0.0{let pedestal=BLACK_PEDESTAL*s.black_lift;for v in &mut y.d{*v=*v*(1.0-pedestal/255.0)+pedestal;}}
    let bh=(s.color_bleed_h*hscale).round() as isize;let bv=(s.color_bleed_v*vscale).round() as isize;
    if bh!=0||bv!=0{i=shift(&i,bh,bv);q=shift(&q,bh,bv);}
    (i,q)=color_drift(&i,&q,&s,frame,vscale);
    (y,i,q)=composite(&y,&i,&q,&s,hscale,vscale);
    y=ringing(&y,&s,hscale);
    (y,i,q)=noise(&y,&i,&q,&s,&mut rng,hscale);
    (y,i,q)=ghosting(&y,&i,&q,&s,hscale);
    if s.vhs_enabled{
        y=lowpass(&y,1_900_000.0,3,hscale);i=lowpass(&i,300_000.0,3,hscale);q=lowpass(&q,300_000.0,3,hscale);
        if s.vhs_edge_wave>0.0{let epoch=frame/TEMPORAL_EPOCH;let mix=(frame%TEMPORAL_EPOCH) as f32/TEMPORAL_EPOCH as f32;
            let a=one_pole_profile(seed,epoch,h,s.vhs_edge_wave*0.62*hscale,vscale,true);let b=one_pole_profile(seed,epoch+1,h,s.vhs_edge_wave*0.62*hscale,vscale,true);
            let shifts:Vec<i32>=(0..h).map(|r|(a[r]*(1.0-mix)+b[r]*mix).round() as i32).collect();y=shift_rows(&y,&shifts);i=shift_rows(&i,&shifts);q=shift_rows(&q,&shifts);
        }
        let blur=gaussian(&y,0.75*hscale,0.75*hscale);for n in 0..y.d.len(){y.d[n]+=(y.d[n]-blur.d[n])*(0.65+s.ringing*0.28);}
        if h>=2{for row in (1..h).rev(){for x in 0..w{let n=row*w+x;let p=(row-1)*w+x;i.d[n]=(i.d[n]+i.d[p])*0.5;q.d[n]=(q.d[n]+q.d[p])*0.5;}}}
    }
    (y,i,q)=tracking(&y,&i,&q,&s,frame,hscale,vscale,&mut slow);
    (y,i,q)=interlace_roll(&y,&i,&q,&s,frame,hscale,vscale);
    y=smear(&y,&s,hscale);
    dropouts(&mut y,&mut i,&mut q,&s,&mut drng,hscale,vscale);
    y=scanlines(&y,&s,hscale,vscale);
    if s.head_switching{head_switch(&mut y,&mut i,&mut q,&mut rng);}
    let mut out=padded.clone();yiq_rgb(&y,&i,&q,&mut out,w,h);
    for row in 0..h{for x in 0..width{let n=(row*w+x)*4;let src=(row*width+x)*4;rgba[src..src+3].copy_from_slice(&out[n..n+3]);}}
    analog_glow(rgba,width,height,s.analog_glow,hscale);
    if s.blend<1.0{for n in 0..width*height{for c in 0..3{let k=n*4+c;rgba[k]=(rgba[k] as f32*s.blend+original[k] as f32*(1.0-s.blend)).round().clamp(0.0,255.0) as u8;}}}
}


#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: usize, h: usize) -> Vec<u8> {
        let mut p=vec![0u8;w*h*4];
        for y in 0..h { for x in 0..w {
            let n=(y*w+x)*4;
            p[n]=(x*255/w.max(1)) as u8;
            p[n+1]=(y*255/h.max(1)) as u8;
            p[n+2]=((x*7+y*11)&255) as u8;
            p[n+3]=((x+y)&255) as u8;
        }}
        p
    }

    #[test]
    fn embeds_all_nineteen_source_presets() {
        assert_eq!(PRESET_NAMES.len(),19);
        for name in PRESET_NAMES {
            let p=preset_settings(name);
            assert_eq!(p.get("preset").and_then(Value::as_str),Some(name));
            assert_eq!(p.len(),29);
        }
    }

    #[test]
    fn none_selection_is_a_true_neutral_bypass() {
        let settings=neutral_settings();
        let mut image=frame(96,64);
        let original=image.clone();
        apply_rgba8(&mut image,96,64,19,&settings);
        assert_eq!(image,original,"None must not run hidden composite or tape processing");
    }

    #[test]
    fn film_transfer_and_weather_channel_keep_source_chroma() {
        for (name,expected_saturation) in [("Film Transfer",1.12),("Weather Channel",1.28)] {
            let settings=preset_settings(name);
            assert_eq!(settings.get("saturation").and_then(Value::as_f64),Some(expected_saturation));
            let mut image=frame(96,64);
            apply_rgba8(&mut image,96,64,23,&settings);
            let colored=image.chunks_exact(4)
                .filter(|p| (p[0] as i16-p[1] as i16).abs()>3 || (p[1] as i16-p[2] as i16).abs()>3)
                .count();
            assert!(colored>96*64/5,"{name} must retain visible color; got {colored} chromatic pixels");
        }
    }

    #[test]
    fn processing_is_deterministic_and_preserves_alpha() {
        let mut settings=preset_settings("RGM");
        settings.insert("seed".into(),Value::from(9876));
        let mut a=frame(96,64);let original=a.clone();let mut b=original.clone();
        apply_rgba8(&mut a,96,64,37,&settings);
        apply_rgba8(&mut b,96,64,37,&settings);
        assert_eq!(a,b);
        assert_ne!(a,original);
        for n in 0..96*64 {assert_eq!(a[n*4+3],original[n*4+3]);}
    }

    #[test]
    fn none_selection_is_a_true_bit_exact_no_effect_state() {
        let settings=neutral_settings();
        assert!(is_noop(&settings));
        let mut image=frame(83,57);
        let original=image.clone();
        apply_rgba8(&mut image,83,57,17,&settings);
        assert_eq!(image,original);
        let mut adjusted=settings;
        adjusted.insert("dropouts".into(),Value::from(0.15));
        assert!(!is_noop(&adjusted));
    }

    #[test]
    fn zero_blend_is_a_bit_exact_bypass() {
        let mut settings=preset_settings("Damaged Tape");
        settings.insert("blend".into(),Value::from(0.0));
        let mut image=frame(79,53);let original=image.clone();
        apply_rgba8(&mut image,79,53,12,&settings);
        assert_eq!(image,original);
    }

    #[test]
    fn every_source_preset_renders_without_invalid_dimensions() {
        for name in PRESET_NAMES {
            let settings=preset_settings(name);
            let mut image=frame(64,48);
            apply_rgba8(&mut image,64,48,3,&settings);
            assert_eq!(image.len(),64*48*4);
            assert!(image.chunks_exact(4).all(|px| px[3] <= 255));
        }
    }
}
