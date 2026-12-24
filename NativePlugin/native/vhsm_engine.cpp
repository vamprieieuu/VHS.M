// Complete native port of the supplied VHSM procedural engine.
// The AE-specific entry point in VHSNoiseEngine_Main.cpp is intentionally
// not compiled: VHS.M already owns the only EffectMain/PluginDataEntry.
#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>

namespace {
using Fp = double;
inline Fp fract(Fp x) { return x - std::floor(x); }
inline Fp clamp01(Fp x) { return std::clamp(x, 0.0, 1.0); }
inline std::uint8_t clamp_u8(Fp x) {
    if (x <= 0.0) return 0;
    if (x >= 255.0) return 255;
    return static_cast<std::uint8_t>(x + 0.5);
}
inline Fp vhsm_hash21(Fp x, Fp y) {
    return fract(std::sin(x * 127.1 + y * 311.7) * 43758.5453123);
}
inline Fp vhsm_value_noise(Fp x, Fp y) {
    const Fp xi=std::floor(x), yi=std::floor(y), xf=x-xi, yf=y-yi;
    const Fp ux=xf*xf*(3.0-2.0*xf), uy=yf*yf*(3.0-2.0*yf);
    const Fp a=vhsm_hash21(xi,yi), b=vhsm_hash21(xi+1.0,yi);
    const Fp c=vhsm_hash21(xi,yi+1.0), d=vhsm_hash21(xi+1.0,yi+1.0);
    return (a+(b-a)*ux) + ((c+(d-c)*ux)-(a+(b-a)*ux))*uy;
}
inline Fp vhsm_fbm(Fp x, Fp y, int octaves) {
    Fp total=0.0, amplitude=0.5, frequency=1.0, norm=0.0;
    for(int i=0;i<octaves;++i) {
        total += vhsm_value_noise(x*frequency,y*frequency)*amplitude;
        norm += amplitude; amplitude *= 0.5; frequency *= 2.0;
    }
    return norm > 0.0 ? total/norm : 0.0;
}
inline Fp vhsm_tracking_wave(Fp y, Fp t, Fp amplitude) {
    const Fp carrier=std::sin(y*6.283185307179586*2.0+t*1.3);
    const Fp wobble=std::sin(y*6.283185307179586*7.0-t*2.7)*0.25;
    return (carrier+wobble)*amplitude;
}
inline Fp vhsm_channel(Fp x,Fp y,Fp seed,Fp offset,Fp t,Fp scale,int octaves) {
    const Fp freq=0.015*(std::max(1.0,scale)/400.0);
    const Fp nx=(x+offset)*freq+seed*97.0;
    const Fp ny=y*0.08*(std::max(1.0,scale)/400.0)+t*11.0;
    return vhsm_fbm(nx,ny,octaves);
}
inline Fp vhsm_tv_grain(Fp x,Fp y,Fp seed,Fp t,Fp scale) {
    const Fp f=std::max(0.15,scale/400.0);
    const Fp grain=vhsm_hash21(std::floor(x*f+seed*17.0),std::floor(y*f+t*60.0));
    const Fp chevron=0.5+0.5*std::sin((y*0.20+x*0.075+std::sin(x*0.018+t*2.0))*3.141592653589793);
    return clamp01(grain*0.82+chevron*0.18);
}
}

extern "C" void vhs_native_vhsm_engine(
    std::uint8_t* rgba, int width, int height, int frame,
    float time_seconds, float opacity, float intensity, int mode,
    float seed_value, float scale_value, float drift_value, float distortion_value) {
    (void)frame;
    if(!rgba || width<=0 || height<=0) return;
    const Fp blend=clamp01(opacity), amp=clamp01(intensity);
    if(blend<=0.0001 || amp<=0.0001) return;
    const Fp w=width, h=height, t=time_seconds;
    const Fp seed=seed_value, scale=std::clamp<Fp>(scale_value,1.0,2000.0);
    const Fp drift=clamp01(drift_value), distortion=clamp01(distortion_value);
    const bool tv=(mode==9), blotchy=(mode==10), waves=(mode==11);
    const int octaves=tv?1:(blotchy?4:4);
    const Fp wave_amount=(waves?std::min(1.0,distortion*1.7):(mode==7?distortion:0.0))*60.0;
    const Fp streak=(mode==8 || mode==7 || waves)?1.0:0.0;

    for(int y=0;y<height;++y) {
        const Fp yn=static_cast<Fp>(y)/h;
        const Fp drift_y=static_cast<Fp>(y)+t*drift*180.0;
        const Fp wave=vhsm_tracking_wave(yn,t,wave_amount);
        const Fp eps=0.001;
        const Fp wave_hi=vhsm_tracking_wave(yn+eps,t,wave_amount);
        const Fp slope=(wave_hi-wave)/eps;
        const Fp aberration=(waves || mode==7)?std::fabs(slope)*0.6:0.0;
        const Fp scan=((y&1)==0)?1.0:0.82;
        for(int x=0;x<width;++x) {
            Fp rr=0.0,gg=0.0,bb=0.0;
            if(tv) {
                const Fp n=vhsm_tv_grain(x,drift_y,seed,t,scale);
                rr=gg=bb=n;
            } else {
                const Fp taps[3]={0.0,-3.0,-6.0};
                const Fp weights[3]={0.5,0.3,0.2};
                const int tap_count=streak?3:1;
                for(int k=0;k<tap_count;++k) {
                    const Fp sx=static_cast<Fp>(x)+wave+(streak?taps[k]:0.0);
                    const Fp wt=streak?weights[k]:1.0;
                    Fp r=vhsm_channel(sx-aberration,drift_y,seed,0.0,t,scale,octaves);
                    Fp g=vhsm_channel(sx,drift_y,seed,31.0,t,scale,octaves);
                    Fp b=vhsm_channel(sx+aberration,drift_y,seed,67.0,t,scale,octaves);
                    if(blotchy) {
                        // Multi-scale fBm clouds from the "static 5" reference.
                        r=vhsm_channel(sx-18.0,drift_y,seed,0.0,t,scale*0.42,4);
                        g=vhsm_channel(sx,drift_y,seed,31.0,t,scale*0.42,4)*0.72;
                        b=vhsm_channel(sx+18.0,drift_y,seed,67.0,t,scale*0.42,4);
                    }
                    rr+=r*wt; gg+=g*wt; bb+=b*wt;
                }
            }
            if(tv) {
                const Fp v=clamp_u8(rr*255.0*amp*scan);
                rr=gg=bb=v;
            } else {
                if(mode==8) { // Colorful horizontal static: no tracking warp, vivid channel offsets.
                    rr=clamp01(rr*1.18); gg=clamp01(gg*1.12); bb=clamp01(bb*1.22);
                }
                if(blotchy) { rr=clamp01(rr*1.18); gg=clamp01(gg*0.82); bb=clamp01(bb*1.25); }
                rr=clamp_u8(rr*255.0*amp*scan);
                gg=clamp_u8(gg*255.0*amp*scan);
                bb=clamp_u8(bb*255.0*amp*scan);
            }
            const std::size_t i=(static_cast<std::size_t>(y)*width+static_cast<std::size_t>(x))*4;
            rgba[i]=clamp_u8(rr*blend+rgba[i]*(1.0-blend));
            rgba[i+1]=clamp_u8(gg*blend+rgba[i+1]*(1.0-blend));
            rgba[i+2]=clamp_u8(bb*blend+rgba[i+2]*(1.0-blend));
        }
    }
}
