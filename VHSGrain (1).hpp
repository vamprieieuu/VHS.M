// VHSGrain.hpp -- header-only C++17 procedural VHS black-floor grain for After Effects SDK plugins.
// Layers: A low-freq mottling | B biased speckles | C rare sparks | D bottom head-switching dashes.
// No textures, no globals, no heap use anywhere (everything is stack / stateless hash of time+position).
// Works on PF_Pixel8 and PF_PixelFloat (any struct with .alpha/.red/.green/.blue members).
// Coordinates: AE rows are top-down (y). The head bar uses v = h-1-y (bottom-up) so it sits at the bottom.
#pragma once
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <type_traits>

namespace vhsgrain {

struct Params {
    // ---- main controls ----
    float fps        = 25.0f;   // effective noise update rate (measured: 30 fps capture, every 6th frame duplicated)
    float speckleAmt = 1.0f;    // layer B (+ layer C sparks)
    float mottleAmt  = 1.0f;    // layer A
    float headBarAmt = 1.0f;    // layer D
    float headBarFrac= 0.040f;  // band height / frame height (measured 7 rows of 176)
    float timeSec    = 0.0f;    // layer time in seconds (comp time - layer start)
    // ---- extra tunables (engineering assumptions, defaults from measurement) ----
    uint32_t seed    = 0x5EED1234u;
    float floorR = 0.058f, floorG = 0.058f, floorB = 0.083f; // dark floor (measured medians)
    float mottleSlowShare = 0.50f; // share of mottle variance that drifts slowly (temporal corr 0.35)
    float mottleSlowHz    = 0.7f;  // slow-layer refresh rate
    float speckleCellW    = 2.4f;  // px at 640 wide (horizontal stretch)
    float speckleCellH    = 1.7f;  // px at 640 wide (vertical, staggered)
    float sparkRate       = 3e-5f; // per speckle cell per update
    float dashesPerRow    = 1.7f;  // mean dashes per band row at 640 wide
    float mix             = 1.0f;  // 1 = pure generator, <1 = screen-blend over source
    bool  screenOverSource= false; // true: out = 1-(1-src)(1-grain)*...; false: replace
};

namespace detail {

inline uint32_t pcg(uint32_t v) {
    uint32_t s = v * 747796405u + 2891336453u;
    uint32_t w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (w >> 22u) ^ w;
}
inline uint32_t h4(uint32_t a, uint32_t b, uint32_t c, uint32_t d) {
    return pcg(a ^ pcg((b + 0x9E3779B9u) ^ pcg(c * 0x85EBCA6Bu + pcg(d))));
}
inline float u01(uint32_t h) { return float(h >> 8) * (1.0f / 16777216.0f); }
inline float sstep(float a, float b, float x) {
    float t = (x - a) / (b - a); t = t < 0 ? 0 : (t > 1 ? 1 : t); return t * t * (3.f - 2.f * t);
}
inline float clamp01(float v) { return v < 0 ? 0 : (v > 1 ? 1 : v); }

constexpr int kMaxBand = 64, kMaxEv = 32;
struct Dash { float x0, x1, peak; };
struct Frame {
    uint32_t tick, slowK; float slowT;
    float s;                       // width / 640
    int blackRows, bandRows;       // bottom crushed rows, band rows (v = blackRows .. blackRows+bandRows-1)
    float rowShift[kMaxBand + 8];  // horizontal tear per v (px)
    int   nEv[kMaxBand];           // dashes per band row
    Dash  ev[kMaxBand][kMaxEv];
};

// one value-noise octave on an anisotropic lattice; caches the current cell's nodes
struct Octave {
    float cw, ch;           // cell size (px)
    uint32_t salt;
    int cx = -9999; float n[2][2][2]; // [row][col][field]
    int cy = 0;
    float wS, wF;           // slow / fast weights (sqrt of variance share)
};
inline float node(const Frame& F, const Octave& o, int cx, int cy, int f) {
    float fast = u01(h4(uint32_t(cx), uint32_t(cy), F.tick * 2u + uint32_t(f), o.salt)) * 2.f - 1.f;
    float a = u01(h4(uint32_t(cx), uint32_t(cy), F.slowK * 2u + uint32_t(f), o.salt ^ 0xA5A5u)) * 2.f - 1.f;
    float b = u01(h4(uint32_t(cx), uint32_t(cy), (F.slowK + 1u) * 2u + uint32_t(f), o.salt ^ 0xA5A5u)) * 2.f - 1.f;
    float slow = a + (b - a) * sstep(0.f, 1.f, F.slowT);
    return o.wS * slow + o.wF * fast;
}
inline void oct_row(const Frame& F, Octave& o, float y) {
    o.cy = int(std::floor(y / o.ch)); o.cx = -9999; (void)F;
}
inline void oct_eval(const Frame& F, Octave& o, float x, float y, float out[2]) {
    float fx = x / o.cw, fy = y / o.ch;
    int cx = int(std::floor(fx)), cy = int(std::floor(fy));
    if (cy != o.cy) { o.cy = cy; o.cx = -9999; }
    if (cx != o.cx) {
        if (cx == o.cx + 1) { for (int r = 0; r < 2; ++r) for (int f = 0; f < 2; ++f) o.n[r][0][f] = o.n[r][1][f];
            for (int r = 0; r < 2; ++r) for (int f = 0; f < 2; ++f) o.n[r][1][f] = node(F, o, cx + 1, cy + r, f); }
        else { for (int r = 0; r < 2; ++r) for (int c = 0; c < 2; ++c) for (int f = 0; f < 2; ++f) o.n[r][c][f] = node(F, o, cx + c, cy + r, f); }
        o.cx = cx;
    }
    float tx = sstep(0.f, 1.f, fx - cx), ty = sstep(0.f, 1.f, fy - cy);
    for (int f = 0; f < 2; ++f) {
        float a = o.n[0][0][f] + (o.n[0][1][f] - o.n[0][0][f]) * tx;
        float b = o.n[1][0][f] + (o.n[1][1][f] - o.n[1][0][f]) * tx;
        out[f] = a + (b - a) * ty;
    }
}

inline Frame prepare(const Params& p, int w, int h) {
    Frame F{};
    float fps = p.fps < 0.01f ? 0.01f : p.fps;
    F.tick  = uint32_t(int64_t(std::floor(double(p.timeSec) * fps + 1e-4)));
    double ts = double(p.timeSec) * p.mottleSlowHz;
    double k = std::floor(ts); F.slowK = uint32_t(int64_t(k)); F.slowT = float(ts - k);
    F.s = float(w) / 640.f;
    int band = int(p.headBarFrac * float(h) + 0.5f);
    F.bandRows = band < 0 ? 0 : (band > kMaxBand ? kMaxBand : band);
    int blk = int(float(h) * 0.0057f + 0.5f); F.blackRows = blk < 1 ? 1 : blk;
    float cxTear = float(w) * (0.30f + 0.55f * u01(h4(p.seed, F.tick, 1u, 0u)));
    for (int i = 0; i < F.bandRows; ++i) {
        uint32_t v = uint32_t(F.blackRows + i);
        float g = (u01(h4(p.seed, F.tick, v, 11u)) + u01(h4(p.seed, F.tick, v, 12u)) - 1.f) * 2.45f;
        F.rowShift[F.blackRows + i] = g * 2.5f * F.s;
        float mean = p.dashesPerRow * F.s;
        int n = int(mean); if (u01(h4(p.seed, F.tick, v, 13u)) < mean - n) ++n;
        n = n > kMaxEv ? kMaxEv : n;
        F.nEv[i] = n;
        for (int e = 0; e < n; ++e) {
            uint32_t q = uint32_t(e) * 7u;
            float pos = u01(h4(p.seed, F.tick, v, 100u + q));
            float x0 = pos < 0.55f ? cxTear + (u01(h4(p.seed, F.tick, v, 101u + q)) - 0.5f) * 0.30f * float(w)
                                   : u01(h4(p.seed, F.tick, v, 102u + q)) * float(w);
            float ul = u01(h4(p.seed, F.tick, v, 103u + q));
            float ul2 = u01(h4(p.seed, F.tick, v, 104u + q)) + 1e-4f;
            float len = (ul < 0.70f ? 3.f - std::log(ul2) * 2.5f : 8.f - std::log(ul2) * 18.f);
            len = (len > 60.f ? 60.f : len) * F.s;
            F.ev[i][e] = {x0, x0 + len, 0.50f + 0.45f * u01(h4(p.seed, F.tick, v, 105u + q))};
        }
    }
    return F;
}

template <class T> inline T to_chan(float v) {
    if constexpr (std::is_integral_v<T>) return T(clamp01(v) * 255.f + 0.5f);
    else return T(v < 0 ? 0 : v);
}
template <class T> inline float from_chan(T v) {
    if constexpr (std::is_integral_v<T>) return float(v) * (1.f / 255.f);
    else return float(v);
}

} // namespace detail

// base/rowbytes: output world. src (optional, same layout) is used for mix<1 / screenOverSource and alpha.
template <class PX>
inline void render(PX* base, size_t rowbytes, int w, int h, const Params& p,
                   const PX* srcBase = nullptr, size_t srcRowbytes = 0) {
    using namespace detail;
    using CH = std::remove_reference_t<decltype(base->red)>;
    if (w < 1 || h < 1) return;
    const Frame F = prepare(p, w, h);
    const float s = F.s;
    const float A = p.mottleAmt, S = p.speckleAmt, HB = p.headBarAmt;
    const float cellW = p.speckleCellW * s < 1.f ? 1.f : p.speckleCellW * s;
    const float cellH = p.speckleCellH * s < 1.f ? 1.f : p.speckleCellH * s;

    Octave o1, o2;
    o1.cw = 56.f * s; o1.ch = 32.f * s; o1.salt = p.seed ^ 0x1111u;
    o2.cw = 24.f * s; o2.ch = 14.f * s; o2.salt = p.seed ^ 0x2222u;
    const float sh = std::sqrt(p.mottleSlowShare), fa = std::sqrt(1.f - p.mottleSlowShare);
    o1.wS = o2.wS = sh; o1.wF = o2.wF = fa;
    // amplitude per channel (additive on floor), calibrated to block-16 std R .012 / G .014 / B .029
    const float mAmpL = 0.040f, mAmpB = 0.125f;

    for (int y = 0; y < h; ++y) {
        PX* dst = reinterpret_cast<PX*>(reinterpret_cast<char*>(base) + size_t(y) * rowbytes);
        const PX* src = srcBase ? reinterpret_cast<const PX*>(reinterpret_cast<const char*>(srcBase) + size_t(y) * srcRowbytes) : nullptr;
        const int v = h - 1 - y;                                    // bottom-up row index
        const bool black = HB > 0.f && v < F.blackRows;
        const bool band  = HB > 0.f && v >= F.blackRows && v < F.blackRows + F.bandRows;
        const float shift = band ? F.rowShift[v] : 0.f;
        const float rowOff = float(h4(p.seed, uint32_t(y), 77u, 0u) & 1023u) * 0.37f;   // de-bands speckle cells
        o1.cy = o2.cy = -99999; o1.cx = o2.cx = -9999;

        for (int x = 0; x < w; ++x) {
            const float xe = float(x) + shift;
            // ---- Layer A: mottling (2 octaves x 2 fields: shared luma-ish + blue) ----
            float m1[2], m2[2];
            oct_eval(F, o1, xe, float(y), m1);
            oct_eval(F, o2, xe, float(y), m2);
            float nL = (0.75f * m1[0] + 0.45f * m2[0]);
            float nB = (0.75f * m1[1] + 0.45f * m2[1]);
            float r = p.floorR + A * mAmpL * nL;
            float g = p.floorG + A * mAmpL * (0.85f * nL + 0.5f * nB) * 1.1f;
            float b = p.floorB + A * (mAmpB * (0.55f * nB + 0.35f * nL));

            // ---- Layer B: grid-quantized, asymmetrically gated speckles ----
            uint32_t cx = uint32_t(int(std::floor((xe + rowOff) / cellW)));
            float colOff = float(h4(p.seed, cx, 5u, 0u) & 255u) * (cellH / 256.f);        // staggered cell height
            uint32_t cy = uint32_t(int(std::floor((float(y) + colOff) / cellH)));
            uint32_t hh = h4(p.seed, F.tick, cy, cx);
            float u1 = u01(hh), u2 = u01(pcg(hh ^ 0x68E31DA4u)), u3 = u01(pcg(hh ^ 0xB5297A4Du));
            float u4 = u01(pcg(hh ^ 0x2545F491u)), u5 = u01(pcg(hh ^ 0x7A3C5E21u));
            float bs = u4 * u4 * u4;                                                         // skewed fine grain
            float sl = 0.15f * std::pow(sstep(0.93f, 1.0f, u1), 8.0f);                       // shared (R~G) speckle
            float sb = 0.12f * std::pow(sstep(0.93f, 1.0f, u2), 3.0f);                       // extra blue speckle
            float sg = 0.03f * std::pow(sstep(0.95f, 1.0f, u3), 2.0f);                       // rare green tint
            r += S * (sl + 0.030f * bs); g += S * (sl + sg + 0.030f * bs);
            b += S * (0.80f * sl + sb + 0.036f * (0.6f * bs + 0.4f * u5 * u5 * u5));

            // ---- Layer C: rare sparks ----
            float us = u01(pcg(hh ^ 0x1B873593u));
            if (S > 0.f && us > 1.f - p.sparkRate) {
                float k = 0.30f + 0.60f * u01(pcg(hh ^ 0xCC9E2D51u));
                r += S * k; g += S * k; b += S * k * 1.05f;
            }

            // ---- Layer D: head-switching bar ----
            if (black) {
                float c = 0.28f + 0.72f * (1.f - HB); r *= c; g *= c; b *= c * 1.15f;
            } else if (band) {
                int i = v - F.blackRows;
                float vv = float(v - F.blackRows + 1);                              // 1 = nearest bottom
                float lift = (vv < 2.f ? 0.45f : std::exp(-(vv - 2.f) * 0.38f)) * 0.032f * HB;
                r += lift; g += lift; b += lift * 0.75f;
                for (int e = 0; e < F.nEv[i]; ++e) {
                    const Dash& d = F.ev[i][e];
                    float fx = float(x);
                    if (fx >= d.x0 - 1.f && fx <= d.x1 + 1.f) {
                        float edge = sstep(d.x0 - 1.f, d.x0 + 1.f, fx) * (1.f - sstep(d.x1 - 1.f, d.x1 + 1.f, fx));
                        float k = d.peak * edge * HB;
                        r += (1.f - r) * k; g += (1.f - g) * k; b += (1.f - b) * k;
                    }
                }
            }

            // ---- compose ----
            if (src && (p.screenOverSource || p.mix < 1.f)) {
                float sr = from_chan(src[x].red), sg2 = from_chan(src[x].green), sb2 = from_chan(src[x].blue);
                float k = p.mix;
                if (p.screenOverSource) { r = 1.f - (1.f - sr) * (1.f - r * k); g = 1.f - (1.f - sg2) * (1.f - g * k); b = 1.f - (1.f - sb2) * (1.f - b * k); }
                else { r = sr + (r - sr) * k; g = sg2 + (g - sg2) * k; b = sb2 + (b - sb2) * k; }
            }
            dst[x].red = to_chan<CH>(r); dst[x].green = to_chan<CH>(g); dst[x].blue = to_chan<CH>(b);
            if (src) dst[x].alpha = src[x].alpha;
            else dst[x].alpha = to_chan<CH>(1.f);
        }
    }
}

} // namespace vhsgrain
