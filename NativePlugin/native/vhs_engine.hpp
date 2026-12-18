// vhs_engine.hpp  --  header-only C++17 VHS ("RF Direct Capture" look) for After Effects AEX/SDK
// No AE SDK dependency: wrap PF_World with make_view_*(). In-place safe (in.data == out.data).
// Defaults are measured from the two supplied split-screen clips (see CALIBRATION notes in the reply).
#pragma once
#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <thread>
#include <vector>

namespace vhs {

enum class Format { U8, U15, F32 };          // U15 = AE 16-bit (0..32768, PF_MAX_CHAN16)
enum class Order  { ARGB, RGBA, BGRA };      // AE PF_World = ARGB

struct ImageView {
    void*  data = nullptr;
    int    width = 0, height = 0;
    size_t row_bytes = 0;                    // ALWAYS use this, never width*bpp
    Format fmt = Format::U8;
    Order  order = Order::ARGB;
};

// ---- Params (all calibratable) ----------------------------------------------------------
struct Params {
    // tone (0..1 signal space)
    float black_lift     = 0.018f;  // measured +0.015..0.02
    float white_ceiling  = 0.93f;   // highlight ceiling (VHS p99 0.70..0.94 depending on clip)
    float knee           = 0.55f;   // where highlight compression starts
    float saturation     = 1.50f;   // measured chroma-magnitude ratio 1.6..1.8
    float bias_i         = -0.012f; // chroma bias (cool / blue-magenta shift)
    float bias_q         =  0.010f;
    // luma / chroma bandwidth (px at 720-wide reference; auto-scaled by width/720)
    float luma_soft_px   = 0.70f;
    float edge_amount    = 0.60f;   // edge enhancement -> halo / ringing
    float edge_radius_px = 1.60f;
    float chroma_soft_px = 3.50f;   // horizontal chroma smear
    float chroma_shift_px= 1.50f;   // chroma delay (right)
    float chroma_vblur   = 0.50f;   // vertical chroma blend
    // noise / lines
    float luma_noise     = 0.012f;
    float chroma_noise   = 0.010f;
    float grain_len_px   = 1.50f;   // horizontal grain streak length
    float scanline_depth = 0.030f;
    float jitter_px      = 0.60f;   // per-line horizontal jitter
    float track_band     = 0.00f;   // disabled in RV Dark Capture to avoid a hard horizontal seam
    float track_amount_px= 0.0f;
    float dropout_rate   = 1.0f;    // events / frame
    float feedback       = 0.10f;   // temporal ghost (0 = off)
    float mix            = 1.0f;
    int   threads        = 1;       // 1 = single thread (safe default inside AE)
    uint32_t seed        = 1337u;
};

inline float clampf(float v, float a, float b) { return v < a ? a : (v > b ? b : v); }

inline Params sanitize_params(Params p) {
    p.black_lift = clampf(p.black_lift, 0.f, 0.2f);
    p.white_ceiling = clampf(p.white_ceiling, 0.4f, 1.f);
    p.knee = clampf(p.knee, 0.1f, p.white_ceiling - 0.05f);
    p.saturation = clampf(p.saturation, 0.f, 3.f);
    p.bias_i = clampf(p.bias_i, -0.2f, 0.2f);
    p.bias_q = clampf(p.bias_q, -0.2f, 0.2f);
    p.luma_soft_px = clampf(p.luma_soft_px, 0.f, 6.f);
    p.edge_amount = clampf(p.edge_amount, 0.f, 3.f);
    p.edge_radius_px = clampf(p.edge_radius_px, 0.3f, 8.f);
    p.chroma_soft_px = clampf(p.chroma_soft_px, 0.f, 20.f);
    p.chroma_shift_px = clampf(p.chroma_shift_px, -10.f, 10.f);
    p.chroma_vblur = clampf(p.chroma_vblur, 0.f, 1.f);
    p.luma_noise = clampf(p.luma_noise, 0.f, 0.2f);
    p.chroma_noise = clampf(p.chroma_noise, 0.f, 0.2f);
    p.grain_len_px = clampf(p.grain_len_px, 1.f, 16.f);
    p.scanline_depth = clampf(p.scanline_depth, 0.f, 0.5f);
    p.jitter_px = clampf(p.jitter_px, 0.f, 10.f);
    p.track_band = clampf(p.track_band, 0.f, 0.3f);
    p.track_amount_px = clampf(p.track_amount_px, 0.f, 60.f);
    p.dropout_rate = clampf(p.dropout_rate, 0.f, 30.f);
    p.feedback = clampf(p.feedback, 0.f, 0.9f);
    p.mix = clampf(p.mix, 0.f, 1.f);
    p.threads = std::max(1, std::min(p.threads, 64));
    return p;
}

// ---- internals --------------------------------------------------------------------------
namespace detail {

inline uint32_t hash32(uint32_t x) {
    x ^= x >> 16; x *= 0x7feb352dU; x ^= x >> 15; x *= 0x846ca68bU; x ^= x >> 16; return x;
}
inline float rnd(uint32_t a, uint32_t b, uint32_t c, uint32_t d) {   // stateless 0..1
    uint32_t h = hash32(a * 0x9E3779B1U ^ hash32((b + 0x85ebca6bU) ^ hash32(c * 0xc2b2ae35U ^ hash32(d))));
    return float(h >> 8) * (1.0f / 16777216.0f);
}
inline float gauss(uint32_t a, uint32_t b, uint32_t c, uint32_t d) { // ~unit sigma
    return (rnd(a, b, c, d) + rnd(a, b, c, d + 7919u) - 1.0f) * 2.449f;
}

template <class F> void parallel_rows(int nt, int h, F&& f) {
    if (nt <= 1 || h < 64) { f(0, h); return; }
    std::vector<std::thread> th;
    int step = (h + nt - 1) / nt;
    for (int i = 0; i < nt; ++i) {
        int a = i * step, b = std::min(h, a + step);
        if (a >= b) break;
        th.emplace_back([=, &f] { f(a, b); });
    }
    for (auto& t : th) t.join();
}

inline std::vector<float> make_kernel(float sigma) {
    if (sigma < 0.05f) return {1.f};
    int r = int(std::ceil(sigma * 3.f));
    std::vector<float> k(2 * r + 1);
    float s = 0;
    for (int i = -r; i <= r; ++i) { k[i + r] = std::exp(-0.5f * i * i / (sigma * sigma)); s += k[i + r]; }
    for (auto& v : k) v /= s;
    return k;
}
inline void blur_row(const float* s, float* d, int w, const std::vector<float>& k) {
    int r = int(k.size() / 2);
    if (r == 0) { std::memcpy(d, s, sizeof(float) * w); return; }
    for (int x = 0; x < w; ++x) {
        float a = 0;
        for (int i = -r; i <= r; ++i) a += k[i + r] * s[std::min(w - 1, std::max(0, x + i))];
        d[x] = a;
    }
}
inline float sample(const float* s, int w, float x) {
    if (x <= 0) return s[0];
    if (x >= w - 1) return s[w - 1];
    int i = int(x); float t = x - i;
    return s[i] * (1 - t) + s[i + 1] * t;
}

struct Idx { int r, g, b, a; };
inline Idx idx(Order o) {
    switch (o) { case Order::ARGB: return {1, 2, 3, 0};
                 case Order::RGBA: return {0, 1, 2, 3};
                 default:          return {2, 1, 0, 3}; }
}
inline void to_yiq(float r, float g, float b, float& Y, float& I, float& Q) {
    Y = 0.299f * r + 0.587f * g + 0.114f * b;
    I = 0.596f * r - 0.274f * g - 0.322f * b;
    Q = 0.211f * r - 0.523f * g + 0.312f * b;
}
inline void from_yiq(float Y, float I, float Q, float& r, float& g, float& b) {
    r = Y + 0.956f * I + 0.621f * Q;
    g = Y - 0.272f * I - 0.647f * Q;
    b = Y - 1.106f * I + 1.703f * Q;
}

struct Dropout { int y, x0, len, thick; float strength; };

} // namespace detail

// ---- per-instance state (NO globals) -----------------------------------------------------
class EngineState {
public:
    void reset() { fb_valid_ = false; last_frame_ = -1000000; }
    bool feedback_valid() const { return fb_valid_; }
private:
    friend class Engine;
    int w_ = 0, h_ = 0;
    std::vector<float> P0_[3], P1_[3], O_[3], FB_[3];
    bool fb_valid_ = false;
    int last_frame_ = -1000000;
    void ensure(int w, int h) {
        if (w == w_ && h == h_) return;
        w_ = w; h_ = h;
        size_t n = size_t(w) * h;
        for (int c = 0; c < 3; ++c) { P0_[c].assign(n, 0); P1_[c].assign(n, 0); O_[c].assign(n, 0); FB_[c].assign(n, 0); }
        fb_valid_ = false;
    }
};

class Engine {
public:
    // frame = absolute frame number. Non-sequential jump => feedback is dropped (random access safe);
    // all noise/jitter/dropouts are stateless hashes of (seed, frame, x, y) so any frame renders identically.
    static void process(EngineState& st, const ImageView& in, ImageView& out, Params p, int frame) {
        using namespace detail;
        p = sanitize_params(p);
        const int w = in.width, h = in.height;
        if (w < 2 || h < 2 || !in.data || !out.data) return;
        st.ensure(w, h);
        if (frame != st.last_frame_ + 1) st.fb_valid_ = false;

        const float sc = float(w) / 720.f;
        const Idx ix = idx(in.order);
        const bool useFB = p.feedback > 0.f && st.fb_valid_;

        // ---- Pass A: read -> YIQ, tone ----
        parallel_rows(p.threads, h, [&](int y0, int y1) {
            for (int y = y0; y < y1; ++y) {
                const uint8_t* row = static_cast<const uint8_t*>(in.data) + size_t(y) * in.row_bytes;
                for (int x = 0; x < w; ++x) {
                    float c[4];
                    if (in.fmt == Format::U8) {
                        const uint8_t* q = row + x * 4; for (int k = 0; k < 4; ++k) c[k] = q[k] * (1.f / 255.f);
                    } else if (in.fmt == Format::U15) {
                        const uint16_t* q = reinterpret_cast<const uint16_t*>(row) + x * 4;
                        for (int k = 0; k < 4; ++k) c[k] = q[k] * (1.f / 32768.f);
                    } else {
                        const float* q = reinterpret_cast<const float*>(row) + x * 4; for (int k = 0; k < 4; ++k) c[k] = q[k];
                    }
                    float Y, I, Q; to_yiq(c[ix.r], c[ix.g], c[ix.b], Y, I, Q);
                    size_t i = size_t(y) * w + x;
                    st.O_[0][i] = Y; st.O_[1][i] = I; st.O_[2][i] = Q;
                    float y2 = p.black_lift + Y * (1.f - p.black_lift);
                    if (y2 > p.knee) {
                        float span = p.white_ceiling - p.knee;
                        y2 = p.knee + span * (1.f - std::exp(-(y2 - p.knee) / span));
                    }
                    st.P0_[0][i] = y2;
                    st.P0_[1][i] = I * p.saturation + p.bias_i;
                    st.P0_[2][i] = Q * p.saturation + p.bias_q;
                }
            }
        });

        // ---- per-frame row shifts (jitter + bottom tracking band) ----
        std::vector<float> rs(h, 0.f);
        const uint32_t fu = uint32_t(frame);
        int bandH = int(h * p.track_band);
        for (int y = 0; y < h; ++y) {
            float s = p.jitter_px * sc * gauss(p.seed, fu, uint32_t(y), 11u);
            if (bandH > 0 && y >= h - bandH) {
                float t = float(y - (h - bandH)) / float(bandH);
                s += p.track_amount_px * sc * t * t * (0.6f + 0.8f * rnd(p.seed, fu, 77u, 5u))
                   + 2.f * sc * t * gauss(p.seed, fu, uint32_t(y), 23u);
            }
            rs[y] = s;
        }

        // ---- Pass B: horizontal luma (soft + edge enhance) / chroma smear + shifts ----
        const auto kL  = make_kernel(p.luma_soft_px * sc);
        const auto kE  = make_kernel(p.edge_radius_px * sc);
        const auto kC  = make_kernel(p.chroma_soft_px * sc);
        parallel_rows(p.threads, h, [&](int y0, int y1) {
            std::vector<float> a(w), b(w), c(w);
            for (int y = y0; y < y1; ++y) {
                size_t o = size_t(y) * w;
                blur_row(&st.P0_[0][o], a.data(), w, kL);
                blur_row(a.data(), b.data(), w, kE);
                for (int x = 0; x < w; ++x) c[x] = a[x] + p.edge_amount * (a[x] - b[x]);
                for (int x = 0; x < w; ++x) st.P1_[0][o + x] = sample(c.data(), w, x - rs[y]);
                for (int ch = 1; ch <= 2; ++ch) {
                    blur_row(&st.P0_[ch][o], a.data(), w, kC);
                    for (int x = 0; x < w; ++x)
                        st.P1_[ch][o + x] = sample(a.data(), w, x - rs[y] - p.chroma_shift_px * sc);
                }
            }
        });

        // ---- Pass C: vertical chroma, noise, scanlines, feedback, mix ----
        const float gl  = p.grain_len_px * sc;
        const float gl2 = gl * 4.f;
        auto lat = [&](float xf, uint32_t y, uint32_t ch) {
            int i0 = int(std::floor(xf)); float t = xf - i0;
            return gauss(p.seed, fu, y * 3u + ch, uint32_t(i0)) * (1 - t) + gauss(p.seed, fu, y * 3u + ch, uint32_t(i0 + 1)) * t;
        };
        parallel_rows(p.threads, h, [&](int y0, int y1) {
            for (int y = y0; y < y1; ++y) {
                int ym = std::max(0, y - 1), yp = std::min(h - 1, y + 1);
                float sl = (y & 1) ? (1.f - p.scanline_depth) : 1.f;
                for (int x = 0; x < w; ++x) {
                    size_t i = size_t(y) * w + x;
                    float Y = st.P1_[0][i];
                    float I = st.P1_[1][i], Q = st.P1_[2][i];
                    float Iv = 0.25f * st.P1_[1][size_t(ym) * w + x] + 0.5f * I + 0.25f * st.P1_[1][size_t(yp) * w + x];
                    float Qv = 0.25f * st.P1_[2][size_t(ym) * w + x] + 0.5f * Q + 0.25f * st.P1_[2][size_t(yp) * w + x];
                    I += (Iv - I) * p.chroma_vblur; Q += (Qv - Q) * p.chroma_vblur;
                    Y += p.luma_noise * lat(x / gl, uint32_t(y), 0u);
                    I += p.chroma_noise * lat(x / gl2, uint32_t(y), 1u);
                    Q += p.chroma_noise * lat(x / gl2, uint32_t(y), 2u);
                    Y *= sl;
                    if (useFB) {
                        Y = Y + (st.FB_[0][i] - Y) * p.feedback;
                        I = I + (st.FB_[1][i] - I) * p.feedback;
                        Q = Q + (st.FB_[2][i] - Q) * p.feedback;
                    }
                    st.FB_[0][i] = Y; st.FB_[1][i] = I; st.FB_[2][i] = Q;
                    st.P0_[0][i] = Y; st.P0_[1][i] = I; st.P0_[2][i] = Q;
                }
            }
        });
        st.fb_valid_ = p.feedback > 0.f;
        st.last_frame_ = frame;

        // ---- dropouts (serial, cheap; not fed back) ----
        float rate = p.dropout_rate;
        int n = int(rate) + (rnd(p.seed, fu, 991u, 1u) < (rate - int(rate)) ? 1 : 0);
        for (int e = 0; e < n; ++e) {
            uint32_t k = uint32_t(e) * 131u;
            Dropout d;
            d.y = int(rnd(p.seed, fu, k + 1, 2u) * h);
            d.x0 = int(rnd(p.seed, fu, k + 2, 3u) * w);
            d.len = int((8.f + 52.f * rnd(p.seed, fu, k + 3, 4u)) * sc);
            d.thick = 1 + int(rnd(p.seed, fu, k + 4, 5u) * 2.f);
            d.strength = 0.5f + 0.5f * rnd(p.seed, fu, k + 5, 6u);
            for (int t = 0; t < d.thick; ++t) {
                int yy = d.y + t; if (yy >= h) break;
                for (int x = d.x0; x < std::min(w, d.x0 + d.len); ++x) {
                    size_t i = size_t(yy) * w + x;
                    st.P0_[0][i] += (1.0f - st.P0_[0][i]) * d.strength;
                    st.P0_[1][i] *= (1.f - d.strength); st.P0_[2][i] *= (1.f - d.strength);
                }
            }
        }

        // ---- Pass D: mix, write (alpha preserved) ----
        const Idx ox = idx(out.order);
        const bool same = (in.data == out.data);
        parallel_rows(p.threads, h, [&](int y0, int y1) {
            for (int y = y0; y < y1; ++y) {
                uint8_t* row = static_cast<uint8_t*>(out.data) + size_t(y) * out.row_bytes;
                const uint8_t* irow = static_cast<const uint8_t*>(in.data) + size_t(y) * in.row_bytes;
                for (int x = 0; x < w; ++x) {
                    size_t i = size_t(y) * w + x;
                    float Y = st.P0_[0][i], I = st.P0_[1][i], Q = st.P0_[2][i];
                    if (p.mix < 0.999f) {
                        Y = st.O_[0][i] + (Y - st.O_[0][i]) * p.mix;
                        I = st.O_[1][i] + (I - st.O_[1][i]) * p.mix;
                        Q = st.O_[2][i] + (Q - st.O_[2][i]) * p.mix;
                    }
                    float r, g, b; from_yiq(Y, I, Q, r, g, b);
                    if (out.fmt == Format::U8) {
                        uint8_t* q = row + x * 4;
                        if (!same) q[ox.a] = irow[x * 4 + ix.a];
                        q[ox.r] = uint8_t(clampf(r, 0.f, 1.f) * 255.f + 0.5f);
                        q[ox.g] = uint8_t(clampf(g, 0.f, 1.f) * 255.f + 0.5f);
                        q[ox.b] = uint8_t(clampf(b, 0.f, 1.f) * 255.f + 0.5f);
                    } else if (out.fmt == Format::U15) {
                        uint16_t* q = reinterpret_cast<uint16_t*>(row) + x * 4;
                        if (!same) q[ox.a] = reinterpret_cast<const uint16_t*>(irow)[x * 4 + ix.a];
                        q[ox.r] = uint16_t(clampf(r, 0.f, 1.f) * 32768.f + 0.5f);
                        q[ox.g] = uint16_t(clampf(g, 0.f, 1.f) * 32768.f + 0.5f);
                        q[ox.b] = uint16_t(clampf(b, 0.f, 1.f) * 32768.f + 0.5f);
                    } else {
                        float* q = reinterpret_cast<float*>(row) + x * 4;
                        if (!same) q[ox.a] = reinterpret_cast<const float*>(irow)[x * 4 + ix.a];
                        q[ox.r] = std::max(0.f, r); q[ox.g] = std::max(0.f, g); q[ox.b] = std::max(0.f, b);
                    }
                }
            }
        });
    }
};

// ---- AE glue helpers (compile only inside the plugin, where AE_Effect.h is included) ------
#ifdef VHS_AE_GLUE   // define after including AE_Effect.h / AE_EffectCB.h
inline ImageView make_view(PF_EffectWorld* w, PF_PixelFormat fmt) {
    ImageView v; v.data = w->data; v.width = w->width; v.height = w->height; v.row_bytes = w->rowbytes;
    v.fmt = fmt == PF_PixelFormat_ARGB128 ? Format::F32 : fmt == PF_PixelFormat_ARGB64 ? Format::U15 : Format::U8;
    v.order = Order::ARGB; return v;
}
#endif

} // namespace vhs