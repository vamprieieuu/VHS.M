// ============================================================================
//  vhs_tracking_dsp.hpp  (C++17, header-only)
//  Signal-derived VHS tracking-collapse engine: row-coherent H-Sync / Chroma-PLL
//  failure, eroded dropout notch with chroma lag, OSD distorted by the same
//  signal, temporal hysteresis, planar-YIQ SoA processing, optional OpenMP,
//  8-bit / 16-bit / 32-bit-float input/output (AE ARGB layout) .
//
//  Pipeline per frame:
//    1. load  -> planar float YIQ (+alpha)           (cache friendly, SIMD friendly)
//    2. OSD   -> rasterised (5x7 bitmap font) straight into the YIQ planes
//    3. rows  -> hysteresis state machine + per-row parameters (bursts, streaks,
//                shear, gain, notch intervals)       (serial, O(H))
//    4. pixels-> per-row line pass: sub-pixel shear, one-pole luma/chroma lag,
//                streaks, chroma bursts, notch + chroma tail, grain, feedback
//    5. store -> 8/16/32f
// ============================================================================
#pragma once

#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>
#include <type_traits>
#include <vector>
#ifdef _OPENMP
#include <omp.h>
#endif

namespace vhs_tracking_dsp {

constexpr float kTwoPi  = 6.28318530718f;
constexpr int   kMaxSeg = 80; // 500% Tracking Intensity produces five times the 16-event baseline

// ----------------------------------------------------------------------------
// Basic types
// ----------------------------------------------------------------------------
struct RGB { float r = 0.f, g = 0.f, b = 0.f; };
struct YIQ { float y = 0.f, i = 0.f, q = 0.f; };

struct FrameBuffer {  // legacy float-RGB interface
    int width = 0, height = 0;
    std::vector<RGB> pixels;
    RGB& at(int x, int y) {
        x = std::clamp(x, 0, width - 1);
        y = std::clamp(y, 0, height - 1);
        return pixels[static_cast<size_t>(y) * width + x];
    }
    const RGB& at(int x, int y) const {
        x = std::clamp(x, 0, width - 1);
        y = std::clamp(y, 0, height - 1);
        return pixels[static_cast<size_t>(y) * width + x];
    }
};

enum class PixelFormat {
    U8_ARGB,   // PF_Pixel8      {A,R,G,B}, 0..255
    U16_ARGB,  // PF_Pixel16     {A,R,G,B}, 0..32768 (PF_MAX_CHAN16)
    F32_ARGB,  // PF_PixelFloat  {A,R,G,B}, 0..1
    F32_RGB    // packed float RGB (legacy FrameBuffer)
};

struct ImageView {
    void*          data      = nullptr;
    int            width     = 0;
    int            height    = 0;
    std::ptrdiff_t row_bytes = 0;
    PixelFormat    format    = PixelFormat::F32_ARGB;
    float          u16_max   = 32768.f;  // AE uses 32768; use 65535 for plain 16-bit
};

inline ImageView view_of(FrameBuffer& fb) {
    ImageView v;
    v.data = fb.pixels.data();
    v.width = fb.width;
    v.height = fb.height;
    v.row_bytes = static_cast<std::ptrdiff_t>(fb.width) * static_cast<std::ptrdiff_t>(sizeof(RGB));
    v.format = PixelFormat::F32_RGB;
    return v;
}

// ----------------------------------------------------------------------------
// Parameters
// ----------------------------------------------------------------------------
struct TrackingParams {
    // ---- حزمة التتبع العلوية (normalised 0..1 of frame height) ----
    float band_top_y         = 0.00f;  // بداية الحزمة
    float band_bottom_y      = 0.44f;  // خط التمزق (head-switch seam)
    float band_feather       = 0.08f;  // نعومة حواف الحزمة
    float position_x         = 0.0f;   // horizontal tracking error placement (-1..1)
    float position_y         = 0.0f;   // vertical tracking error placement (-1..1)
    float tracking_chaos     = 0.92f;  // 0..1 شدة الانهيار الكلية
    float max_row_shear_px   = 64.f;   // أقصى إزاحة سطرية (عند reference_width)
    float head_switch_skew_px= 28.f;   // انحناء رأس الفيديو قرب خط التمزق

    // ---- نموذج row-coherent ----
    float row_correlation    = 0.62f;  // 0..0.95 ترابط الانهيار بين السطور المتجاورة (AR(1))
    float row_contrast       = 0.80f;  // 0..1 تباين الإضاءة بين سطور متجاورة (dY/dy)
    int   max_bursts_per_row = 5;      // 0..6 عدد حزم الشرارات القصوى في السطر
    float burst_len_min      = 0.03f;  // طول الحزمة كنسبة من العرض
    float burst_len_max      = 0.28f;
    float spark_density      = 0.22f;  // 0..1 كثافة الشرارات (عدد الحزم)
    float spark_chroma_gain  = 1.65f;  // سعة كروما الشرارات
    float comb_freq_x        = 0.55f;  // تردد التمشيط داخل الحزمة (rad/px)
    float black_streak_density = 0.50f;// 0..1 قيعان سوداء (sync tips)
    float grain_bed          = 0.60f;  // 0..1 حبيبات سوداء داخل منطقة الانهيار

    // ---- Dropout notch ----
    float dropout_x          = 0.62f;  // مركز البقعة (0..1)
    float dropout_y          = 0.44f;  // يتبع خط التمزق مع الانجراف
    float dropout_w          = 0.16f;  // نصف العرض
    float dropout_h          = 0.14f;  // نصف الارتفاع
    float dropout_strength   = 0.88f;  // 0..1
    float dropout_erosion    = 0.45f;  // 0..1 تشظي الحواف (أسنان المشط)
    float dropout_soft_px    = 7.f;    // نعومة الحافة (عند reference_width)
    float dropout_chroma_lag_px = 46.f;// طول ذيل استعادة الكروما بعد البقعة
    float osd_protect        = 0.55f;  // 0..0.9 كم يحمي النص من الإخفاء الكامل

    // ---- كروما ولوما ----
    float chroma_smear_px    = 14.f;   // ثابت زمن الـ one-pole للكروما (px)
    float luma_lag_px        = 0.9f;   // نطاق لوما محدود (soft VHS bandwidth)
    float green_bias_i       = -0.18f; // انحياز YIQ (أخضر/سماوي)
    float green_bias_q       = 0.12f;
    float global_jitter_x    = 4.0f;   // px عند reference_width
    float global_jitter_y    = 2.0f;
    float jitter_hz          = 18.f;   // معدل تحديث الاهتزاز
    float luma_noise         = 0.020f; // حبيبات لوما أساسية

    // ---- ذاكرة زمنية / Hysteresis ----
    float feedback_decay     = 0.48f;  // 0..0.85 دمج الفريم السابق
    float row_attack         = 0.65f;  // سرعة صعود طاقة السطر
    float row_release        = 0.22f;  // سرعة هبوطها
    float schmitt_on         = 0.55f;  // عتبة الدخول لحالة الانهيار
    float schmitt_off        = 0.30f;  // عتبة الخروج (يجب أن تكون < on)
    int   min_lock_frames    = 3;      // أقل مدة بقاء في حالة الانهيار
    int   hold_frames        = 2;      // الضجيج يتغير كل N فريم

    // ---- عام ----
    float fps                = 24.f;
    float reference_width    = 720.f;  // كل قيم px أعلاه تُقاس عند هذا العرض
    bool  stateless_rows     = false;  // true = حتمي تماماً (إعادة تشغيل replay_frames)
    int   replay_frames      = 8;
    bool  use_openmp         = true;
    uint32_t seed            = 19920603u;
};

struct OSDStamp {
    bool        enabled  = true;
    std::string time_str = "3:13";
    std::string date_str = "6. 3. 1992";
    float       norm_x   = 0.51f;
    float       norm_y   = 0.74f;
    float       scale    = 1.2f;
};

// ----------------------------------------------------------------------------
// Math helpers
// ----------------------------------------------------------------------------
inline uint32_t hash_u32(uint32_t x) {
    x ^= x >> 16; x *= 0x7feb352dU;
    x ^= x >> 15; x *= 0x846ca68bU;
    x ^= x >> 16;
    return x;
}

inline float rand01(uint32_t seed, int a, int b, int c) {
    uint32_t h = hash_u32(seed ^ hash_u32(static_cast<uint32_t>(a) * 73856093u)
                               ^ hash_u32(static_cast<uint32_t>(b) * 19349663u)
                               ^ hash_u32(static_cast<uint32_t>(c) * 83492791u));
    return static_cast<float>(h & 0x00FFFFFFu) / 16777215.f;
}

// يدعم e0 > e1 (النسخة الأصلية كانت تتحول لخطوة حادة عند e1 < e0)
inline float smoothstep(float e0, float e1, float x) {
    float d = e1 - e0;
    if (std::fabs(d) < 1e-6f) d = (d < 0.f) ? -1e-6f : 1e-6f;
    float t = std::clamp((x - e0) / d, 0.f, 1.f);
    return t * t * (3.f - 2.f * t);
}

inline YIQ to_yiq(const RGB& c) {
    return { 0.299f * c.r + 0.587f * c.g + 0.114f * c.b,
             0.596f * c.r - 0.274f * c.g - 0.322f * c.b,
             0.211f * c.r - 0.523f * c.g + 0.312f * c.b };
}

inline RGB to_rgb(const YIQ& c) {
    return { std::clamp(c.y + 0.956f * c.i + 0.621f * c.q, 0.f, 1.f),
             std::clamp(c.y - 0.272f * c.i - 0.647f * c.q, 0.f, 1.f),
             std::clamp(c.y - 1.106f * c.i + 1.703f * c.q, 0.f, 1.f) };
}

// ----------------------------------------------------------------------------
// Parameter validation / normalisation
// ----------------------------------------------------------------------------
inline TrackingParams sanitize_params(TrackingParams p) {
    auto cl = [](float& v, float lo, float hi) { v = std::isfinite(v) ? std::clamp(v, lo, hi) : lo; };
    auto ci = [](int& v, int lo, int hi) { v = std::clamp(v, lo, hi); };

    cl(p.band_top_y, 0.f, 0.8f);
    cl(p.band_bottom_y, 0.1f, 1.0f);
    if (p.band_bottom_y < p.band_top_y + 0.05f) p.band_bottom_y = std::min(1.0f, p.band_top_y + 0.05f);
    cl(p.band_feather, 0.005f, 0.3f);
    cl(p.position_x, -1.f, 1.f);
    cl(p.position_y, -1.f, 1.f);
    cl(p.tracking_chaos, 0.f, 1.f);
    cl(p.max_row_shear_px, 0.f, 512.f);
    cl(p.head_switch_skew_px, 0.f, 256.f);

    cl(p.row_correlation, 0.f, 0.95f);
    cl(p.row_contrast, 0.f, 1.f);
    ci(p.max_bursts_per_row, 0, kMaxSeg);
    cl(p.burst_len_min, 0.005f, 0.9f);
    cl(p.burst_len_max, 0.005f, 0.95f);
    if (p.burst_len_max < p.burst_len_min) std::swap(p.burst_len_max, p.burst_len_min);
    cl(p.spark_density, 0.f, 1.f);
    cl(p.spark_chroma_gain, 0.f, 4.f);
    cl(p.comb_freq_x, 0.f, 3.14f);
    cl(p.black_streak_density, 0.f, 1.f);
    cl(p.grain_bed, 0.f, 1.f);

    cl(p.dropout_x, 0.f, 1.f);
    cl(p.dropout_y, 0.f, 1.f);
    cl(p.dropout_w, 0.02f, 0.5f);
    cl(p.dropout_h, 0.02f, 0.5f);
    cl(p.dropout_strength, 0.f, 1.f);
    cl(p.dropout_erosion, 0.f, 1.f);
    cl(p.dropout_soft_px, 1.f, 64.f);
    cl(p.dropout_chroma_lag_px, 1.f, 400.f);
    cl(p.osd_protect, 0.f, 0.9f);

    cl(p.chroma_smear_px, 0.f, 128.f);
    cl(p.luma_lag_px, 0.f, 16.f);
    cl(p.green_bias_i, -0.6f, 0.6f);
    cl(p.green_bias_q, -0.6f, 0.6f);
    cl(p.global_jitter_x, 0.f, 64.f);
    cl(p.global_jitter_y, 0.f, 64.f);
    cl(p.jitter_hz, 0.f, 120.f);
    cl(p.luma_noise, 0.f, 0.3f);

    cl(p.feedback_decay, 0.f, 0.85f);
    cl(p.row_attack, 0.05f, 1.f);
    cl(p.row_release, 0.02f, 1.f);
    cl(p.schmitt_on, 0.05f, 0.95f);
    cl(p.schmitt_off, 0.01f, 0.9f);
    if (p.schmitt_off >= p.schmitt_on) p.schmitt_off = p.schmitt_on * 0.6f;
    ci(p.min_lock_frames, 0, 30);
    ci(p.hold_frames, 1, 16);

    cl(p.fps, 1.f, 240.f);
    cl(p.reference_width, 64.f, 8192.f);
    ci(p.replay_frames, 1, 64);
    return p;
}

inline OSDStamp sanitize_osd(OSDStamp o) {
    o.norm_x = std::isfinite(o.norm_x) ? std::clamp(o.norm_x, 0.f, 1.f) : 0.5f;
    o.norm_y = std::isfinite(o.norm_y) ? std::clamp(o.norm_y, 0.f, 1.f) : 0.74f;
    o.scale  = std::isfinite(o.scale)  ? std::clamp(o.scale, 0.25f, 6.f) : 1.f;
    return o;
}

// ----------------------------------------------------------------------------
// Per-row data
// ----------------------------------------------------------------------------
struct Burst  { int x0 = 0, x1 = 0; float di = 0.f, dq = 0.f, rot_c = 1.f, rot_s = 0.f, amp = 0.f; };
struct Streak { int x0 = 0, x1 = 0; float depth = 0.f; };
struct NotchRow { bool active = false; float xl = 0.f, xr = 0.f, soft = 1.f, vfall = 0.f; };

struct RowParams {
    float t = 0.f;       // قوة الانهيار النهائية للسطر
    float shift = 0.f;   // إزاحة أفقية (px)
    float gain = 1.f;    // كسب اللوما (dY/dy)
    float lock = 1.f;    // قفل Chroma PLL (1 = سليم)
    int   nb = 0, ns = 0;
    std::array<Burst, kMaxSeg>  bursts{};
    std::array<Streak, kMaxSeg> streaks{};
    NotchRow notch{};
};

struct RowState {           // ذاكرة السطر عبر الفريمات (hysteresis)
    float energy = 0.f;     // طاقة مُنعَّمة (attack/release)
    float gate   = 0.f;     // بوابة Schmitt منعّمة
    float a      = 0.f;     // قيمة AR(1) الحالية (تُعاد كل فريم)
    int   hold   = 0;
    bool  locked = false;
};

struct EngineState {
    int  width = 0, height = 0, last_frame = -1;
    bool prev_valid = false;
    std::vector<float> Y, I, Q, A, M;   // مصدر planar
    std::vector<float> pY, pI, pQ;      // الفريم السابق (feedback)
    std::vector<RowState>  rows;
    std::vector<RowParams> rp;

    void ensure(int W, int H) {
        if (W == width && H == height) return;
        width = W; height = H;
        const size_t n = static_cast<size_t>(W) * static_cast<size_t>(H);
        for (auto* v : {&Y, &I, &Q, &A, &M, &pY, &pI, &pQ}) v->assign(n, 0.f);
        rows.assign(static_cast<size_t>(H), RowState{});
        rp.assign(static_cast<size_t>(H), RowParams{});
        last_frame = -1;
        prev_valid = false;
    }
    void reset() { width = height = 0; last_frame = -1; prev_valid = false; }
};

struct Geom { float top, bot, drift, time; int held; };

inline Geom make_geom(const TrackingParams& p, int frame_idx) {
    Geom g;
    g.time  = static_cast<float>(frame_idx) / p.fps;
    g.held  = frame_idx / std::max(1, p.hold_frames);
    g.drift = 0.045f * std::sin(g.time * 1.35f);
    const bool full_frame_band = p.band_top_y <= 0.0001f
        && p.band_bottom_y >= 0.9999f && std::fabs(p.position_y) <= 0.0001f;
    // A 300% Height Stretch is a true full-frame band, not a drifting band
    // whose upper edge occasionally leaves the first scanlines untouched.
    g.top   = full_frame_band ? 0.0f
        : std::clamp(p.band_top_y + g.drift * 0.4f + p.position_y, 0.f, 0.8f);
    g.bot   = full_frame_band ? 1.0f
        : std::clamp(p.band_bottom_y + g.drift + p.position_y, 0.1f, 1.0f);
    return g;
}

// ----------------------------------------------------------------------------
// Row hysteresis: AR(1) coherent noise -> attack/release -> Schmitt trigger
// ----------------------------------------------------------------------------
inline void advance_rows(std::vector<RowState>& rs, int H, const TrackingParams& p, const Geom& g) {
    const float rho   = p.row_correlation;
    const float innov = std::sqrt(std::max(0.f, 1.f - rho * rho));
    float a = 0.f;
    for (int y = 0; y < H; ++y) {
        const float ny      = static_cast<float>(y) / static_cast<float>(std::max(1, H - 1));
        const float in_top  = smoothstep(g.top - p.band_feather, g.top + 0.01f, ny);
        const float out_bot = 1.f - smoothstep(g.bot - p.band_feather, g.bot + p.band_feather, ny);
        const float base    = in_top * out_bot;

        // ضجيج وحدوي التباين (uniform*sqrt(12)) داخل AR(1) => سطور متجاورة مترابطة
        const float z = (rand01(p.seed + 19, y, g.held, 1) - 0.5f) * 3.4641f;
        a = rho * a + innov * z;
        const float jag    = a * 0.12f * p.tracking_chaos;
        const float target = std::clamp(base + jag * std::sqrt(base), 0.f, 1.f);

        RowState& r = rs[static_cast<size_t>(y)];
        r.a = a;
        const float k = (target > r.energy) ? p.row_attack : p.row_release;
        r.energy += k * (target - r.energy);
        if (rand01(p.seed + 31, y / 2, g.held, 2) > 0.76f) r.energy = std::max(r.energy, target);  // نبضة مفاجئة

        if (!r.locked) {
            if (r.energy > p.schmitt_on) { r.locked = true; r.hold = p.min_lock_frames; }
        } else {
            if (r.hold > 0) --r.hold;
            else if (r.energy < p.schmitt_off) r.locked = false;
        }
        r.gate += ((r.locked ? 1.f : 0.f) - r.gate) * 0.5f;
    }
}


// ----------------------------------------------------------------------------
// Per-row parameter generation (bursts, streaks, shear, gain, notch)
// ----------------------------------------------------------------------------
inline void build_row_params(const std::vector<RowState>& rs, std::vector<RowParams>& out,
                             const Geom& g, const TrackingParams& p, int W, int H) {
    const float sx = static_cast<float>(W) / p.reference_width;
    const float cx = std::clamp(p.dropout_x + p.position_x, 0.f, 1.f);
    const float cy = std::clamp(p.dropout_y + g.drift, 0.f, 1.f);

    for (int y = 0; y < H; ++y) {
        const RowState& st = rs[static_cast<size_t>(y)];
        RowParams& rp = out[static_cast<size_t>(y)];
        rp = RowParams{};

        const float ny = static_cast<float>(y) / static_cast<float>(std::max(1, H - 1));
        const float t  = std::clamp(st.energy * (0.55f + 0.45f * st.gate) * (0.15f + p.tracking_chaos), 0.f, 1.f);
        rp.t = t;

        // --- إزاحة السطر: مجموعة 3 سطور مشتركة + مكوّن فردي + اهتزاز ناعم
        {
            const float r_a = rand01(p.seed + 43, y / 3, g.held, 3);
            const float r_b = rand01(p.seed + 44, y, g.held, 3);
            const float r   = (0.6f * r_a + 0.4f * r_b - 0.5f) * 2.f;
            const float fine = std::sin(static_cast<float>(y) * 1.85f + g.time * 27.f) * 0.25f;
            rp.shift = (r + fine) * p.max_row_shear_px * sx * t;

            // head-switch skew: انحناء متصاعد قبل خط التمزق ثم قفزة
            const float zone = smoothstep(g.bot - 0.10f, g.bot, ny) * (1.f - smoothstep(g.bot, g.bot + 0.02f, ny));
            rp.shift += p.head_switch_skew_px * sx * zone * t * (0.6f + 0.8f * rand01(p.seed + 47, g.held, 0, 0));
        }

        // --- تباين dY/dy بين سطور متجاورة + فقدان قفل الكروما
        {
            const float a01 = std::clamp(0.5f + st.a * 0.25f, 0.f, 1.f);
            const float n   = rand01(p.seed + 53, y, g.held, 4);
            const float mix = 0.5f * a01 + 0.5f * n;
            rp.gain = 1.f - std::clamp(t * p.row_contrast * (0.2f + 0.9f * mix), 0.f, 0.95f);
            rp.lock = 1.f - smoothstep(0.25f, 0.8f, t);
        }

        // --- حزم شرارات RGB/YIQ (row-coherent: مواضع مشتركة بين كل سطرين)
        if (t > 0.04f && p.max_bursts_per_row > 0) {
            const float nb_f = t * static_cast<float>(p.max_bursts_per_row) * (0.35f + 2.2f * p.spark_density);
            const int   nb   = std::min({kMaxSeg, p.max_bursts_per_row, static_cast<int>(nb_f + rand01(p.seed + 59, y, g.held, 5))});
            for (int k = 0; k < nb; ++k) {
                const uint32_t ks = static_cast<uint32_t>(k);
                const float start = rand01(p.seed + 71u + ks, y >> 1, g.held, 5);
                const float lr    = rand01(p.seed + 83u + ks, y >> 1, g.held, 6);
                const float len   = p.burst_len_min + (p.burst_len_max - p.burst_len_min) * lr * lr;
                int x0 = static_cast<int>(start * W + p.position_x * W + (rand01(p.seed + 89u + ks, y, g.held, 7) - 0.5f) * 0.03f * W);
                int x1 = x0 + static_cast<int>(len * W);
                x0 = std::clamp(x0, 0, W - 1);
                x1 = std::clamp(x1, 0, W - 1);
                if (x1 <= x0) continue;
                Burst b;
                b.x0 = x0; b.x1 = x1;
                const float chroma_i = (rand01(p.seed + 97u + ks, y, g.held, 8) - 0.5f) * 1.6f;
                const float chroma_q = (rand01(p.seed + 99u + ks, y, g.held, 8) - 0.5f) * 1.6f;
                b.di = chroma_i; b.dq = chroma_q;
                const float dph = (rand01(p.seed + 101u + ks, y, g.held, 9) - 0.5f) * 0.5f;
                b.rot_c = std::cos(dph); b.rot_s = std::sin(dph);
                b.amp = (0.45f + 0.55f * rand01(p.seed + 103u + ks, y, g.held, 10)) * p.spark_chroma_gain * (0.5f + 0.5f * t);
                rp.bursts[static_cast<size_t>(rp.nb++)] = b;
            }
        }

        // --- قيعان سوداء (sync-tip streaks)
        if (t > 0.04f && p.black_streak_density > 0.f) {
            const float ns_f = t * p.black_streak_density * 4.f * (rand01(p.seed + 107, y, g.held, 11) + 0.5f);
            const int   ns   = std::min(kMaxSeg, static_cast<int>(ns_f));
            for (int k = 0; k < ns; ++k) {
                const uint32_t ks = static_cast<uint32_t>(k);
                const float start = rand01(p.seed + 109u + ks, y >> 1, g.held, 12);
                const float len   = 0.04f + 0.31f * rand01(p.seed + 113u + ks, y >> 1, g.held, 13);
                Streak s;
                s.x0 = std::clamp(static_cast<int>(start * W), 0, W - 1);
                s.x1 = std::clamp(s.x0 + static_cast<int>(len * W), 0, W - 1);
                s.depth = 0.55f + 0.45f * rand01(p.seed + 117u + ks, y, g.held, 14);
                if (s.x1 > s.x0) rp.streaks[static_cast<size_t>(rp.ns++)] = s;
            }
        }

        // --- Dropout notch: حواف متشظية (أسنان) لكل سطر + نعومة
        {
            const float dy = (ny - cy) / std::max(0.02f, p.dropout_h);
            if (std::fabs(dy) < 1.f) {
                const float half = p.dropout_w * std::sqrt(std::max(0.f, 1.f - dy * dy));
                const float tl = (0.5f * rand01(p.seed + 121, y >> 1, g.held, 15) + 0.5f * rand01(p.seed + 122, y, g.held, 15) - 0.5f) * 2.f * p.dropout_erosion * p.dropout_w;
                const float tr = (0.5f * rand01(p.seed + 123, y >> 1, g.held, 16) + 0.5f * rand01(p.seed + 124, y, g.held, 16) - 0.5f) * 2.f * p.dropout_erosion * p.dropout_w * 1.6f;
                rp.notch.xl    = (cx - half + tl) * static_cast<float>(W);
                rp.notch.xr    = (cx + half + tr) * static_cast<float>(W);
                rp.notch.soft  = std::max(2.f, p.dropout_soft_px * sx);
                rp.notch.vfall = smoothstep(1.f, 0.35f, std::fabs(dy));
                rp.notch.active = (rp.notch.xr - rp.notch.xl > 2.f) && rp.notch.vfall > 0.01f;
            }
        }
    }
}

// ----------------------------------------------------------------------------
// OSD: 5x7 bitmap font rasterised directly into the YIQ planes (pre-DSP)
// ----------------------------------------------------------------------------
inline const uint8_t* glyph_for(char c) {
    static const uint8_t G[14][7] = {
        {0b01110,0b10001,0b10011,0b10101,0b11001,0b10001,0b01110},  // 0
        {0b00100,0b01100,0b00100,0b00100,0b00100,0b00100,0b01110},  // 1
        {0b01110,0b10001,0b00001,0b00010,0b00100,0b01000,0b11111},  // 2
        {0b11110,0b00001,0b00001,0b01110,0b00001,0b00001,0b11110},  // 3
        {0b00010,0b00110,0b01010,0b10010,0b11111,0b00010,0b00010},  // 4
        {0b11111,0b10000,0b11110,0b00001,0b00001,0b10001,0b01110},  // 5
        {0b00110,0b01000,0b10000,0b11110,0b10001,0b10001,0b01110},  // 6
        {0b11111,0b00001,0b00010,0b00100,0b01000,0b01000,0b01000},  // 7
        {0b01110,0b10001,0b10001,0b01110,0b10001,0b10001,0b01110},  // 8
        {0b01110,0b10001,0b10001,0b01111,0b00001,0b00010,0b01100},  // 9
        {0b00000,0b00100,0b00100,0b00000,0b00100,0b00100,0b00000},  // :
        {0b00000,0b00000,0b00000,0b00000,0b00000,0b01100,0b01100},  // .
        {0b00001,0b00010,0b00010,0b00100,0b01000,0b01000,0b10000},  // /
        {0b00000,0b00000,0b00000,0b11111,0b00000,0b00000,0b00000}   // -
    };
    if (c >= '0' && c <= '9') return G[c - '0'];
    switch (c) {
        case ':': return G[10];
        case '.': return G[11];
        case '/': return G[12];
        case '-': return G[13];
        default:  return nullptr;
    }
}

inline void render_osd_planes(std::vector<float>& Y, std::vector<float>& I, std::vector<float>& Q,
                              std::vector<float>& M, int W, int H, const OSDStamp& osd) {
    if (!osd.enabled) return;
    const float ps     = std::max(1.f, 1.7f * osd.scale * static_cast<float>(W) / 640.f);
    const int   x0     = static_cast<int>(osd.norm_x * W);
    const int   y0     = static_cast<int>(osd.norm_y * H);
    const int   line_h = static_cast<int>(9.f * ps);
    const int   r      = std::max(1, static_cast<int>(ps * 0.7f));
    auto idx = [&](int x, int y) { return static_cast<size_t>(y) * W + x; };

    auto draw = [&](const std::string& s, int by) {
        for (size_t ci = 0; ci < s.size(); ++ci) {
            const uint8_t* gl = glyph_for(s[ci]);
            if (!gl) continue;
            const float gx0 = static_cast<float>(x0) + static_cast<float>(ci) * 6.f * ps;
            for (int row = 0; row < 7; ++row)
                for (int col = 0; col < 5; ++col) {
                    if (!(gl[row] & (1u << (4 - col)))) continue;
                    const int xa = std::max(0, static_cast<int>(gx0 + col * ps));
                    const int xb = std::min(W, static_cast<int>(gx0 + (col + 1) * ps));
                    const int ya = std::max(0, static_cast<int>(by + row * ps));
                    const int yb = std::min(H, static_cast<int>(by + (row + 1) * ps));
                    for (int yy = ya; yy < yb; ++yy)
                        for (int xx = xa; xx < xb; ++xx) M[idx(xx, yy)] = 1.f;
                }
        }
    };
    draw(osd.time_str, y0);
    draw(osd.date_str, y0 + line_h);

    const size_t maxlen = std::max(osd.time_str.size(), osd.date_str.size());
    const int bx0 = std::max(0, x0 - r - 1);
    const int bx1 = std::min(W - 1, x0 + static_cast<int>(static_cast<float>(maxlen) * 6.f * ps) + r + 1);
    const int by0 = std::max(0, y0 - r - 1);
    const int by1 = std::min(H - 1, y0 + line_h + static_cast<int>(7.f * ps) + r + 1);

    for (int y = by0; y <= by1; ++y)
        for (int x = bx0; x <= bx1; ++x) {
            const size_t i = idx(x, y);
            if (M[i] > 0.5f) { Y[i] = 0.93f; I[i] = 0.f; Q[i] = 0.f; continue; }
            bool near_glyph = false;
            for (int dy = -r; dy <= r && !near_glyph; ++dy)
                for (int dx = -r; dx <= r; ++dx) {
                    const int xx = x + dx, yy = y + dy;
                    if (xx < 0 || yy < 0 || xx >= W || yy >= H) continue;
                    if (M[idx(xx, yy)] > 0.5f) { near_glyph = true; break; }
                }
            if (near_glyph) { Y[i] *= 0.35f; I[i] *= 0.35f; Q[i] *= 0.35f; }
        }
}

// ----------------------------------------------------------------------------
// Pixel format conversion (8 / 16 / 32f)
// ----------------------------------------------------------------------------
struct Layout { int nch, a, r, g, b; float scale; };

inline Layout layout_of(const ImageView& v) {
    switch (v.format) {
        case PixelFormat::U8_ARGB:  return {4, 0, 1, 2, 3, 255.f};
        case PixelFormat::U16_ARGB: return {4, 0, 1, 2, 3, v.u16_max};
        case PixelFormat::F32_ARGB: return {4, 0, 1, 2, 3, 1.f};
        default:                    return {3, -1, 0, 1, 2, 1.f};
    }
}

template <class T>
inline void load_row_t(const void* rowp, int W, const Layout& L, float* Y, float* I, float* Q, float* A) {
    const T*  s   = static_cast<const T*>(rowp);
    const float inv = 1.f / L.scale;
    for (int x = 0; x < W; ++x, s += L.nch) {
        const YIQ c = to_yiq({static_cast<float>(s[L.r]) * inv, static_cast<float>(s[L.g]) * inv, static_cast<float>(s[L.b]) * inv});
        Y[x] = c.y; I[x] = c.i; Q[x] = c.q;
        A[x] = (L.a >= 0) ? static_cast<float>(s[L.a]) * inv : 1.f;
    }
}

template <class T>
inline T to_chan(float v, float maxv) {
    if constexpr (std::is_integral<T>::value) return static_cast<T>(std::clamp(v, 0.f, maxv) + 0.5f);
    else return static_cast<T>(v);
}

template <class T>
inline void store_row_t(void* rowp, int W, const Layout& L, const float* R, const float* G, const float* B, const float* A) {
    T* d = static_cast<T*>(rowp);
    for (int x = 0; x < W; ++x, d += L.nch) {
        d[L.r] = to_chan<T>(R[x] * L.scale, L.scale);
        d[L.g] = to_chan<T>(G[x] * L.scale, L.scale);
        d[L.b] = to_chan<T>(B[x] * L.scale, L.scale);
        if (L.a >= 0) d[L.a] = to_chan<T>(A[x] * L.scale, L.scale);
    }
}

inline const void* row_ptr(const ImageView& v, int y) {
    return static_cast<const char*>(v.data) + static_cast<std::ptrdiff_t>(y) * v.row_bytes;
}
inline void* row_ptr_mut(const ImageView& v, int y) {
    return static_cast<char*>(v.data) + static_cast<std::ptrdiff_t>(y) * v.row_bytes;
}

inline void load_row(const ImageView& v, int y, float* Y, float* I, float* Q, float* A) {
    const Layout L = layout_of(v);
    const void* r = row_ptr(v, y);
    switch (v.format) {
        case PixelFormat::U8_ARGB:  load_row_t<uint8_t>(r, v.width, L, Y, I, Q, A);  break;
        case PixelFormat::U16_ARGB: load_row_t<uint16_t>(r, v.width, L, Y, I, Q, A); break;
        default:                    load_row_t<float>(r, v.width, L, Y, I, Q, A);    break;
    }
}

inline void store_row(const ImageView& v, int y, const float* R, const float* G, const float* B, const float* A) {
    const Layout L = layout_of(v);
    void* r = row_ptr_mut(v, y);
    switch (v.format) {
        case PixelFormat::U8_ARGB:  store_row_t<uint8_t>(r, v.width, L, R, G, B, A);  break;
        case PixelFormat::U16_ARGB: store_row_t<uint16_t>(r, v.width, L, R, G, B, A); break;
        default:                    store_row_t<float>(r, v.width, L, R, G, B, A);    break;
    }
}

struct LineBuf {
    std::vector<float> sY, sI, sQ, sM, oY, oI, oQ, R, G, B;
    explicit LineBuf(int W)
        : sY(W), sI(W), sQ(W), sM(W), oY(W), oI(W), oQ(W), R(W), G(W), B(W) {}
};

// ----------------------------------------------------------------------------
// Main entry point.  `in` and `out` may alias (in-place) .
// frame_idx: الفريم الحالي (AE: current_time / time_step).
// ----------------------------------------------------------------------------
inline void render_tracking_noise_frame(const ImageView& in, const ImageView& out, EngineState& st,
                                        const TrackingParams& params, const OSDStamp& osd_in, int frame_idx) {
    const TrackingParams p   = sanitize_params(params);
    const OSDStamp       osd = sanitize_osd(osd_in);
    const int W = in.width, H = in.height;
    if (W <= 0 || H <= 0 || !in.data || !out.data || out.width != W || out.height != H) return;

    st.ensure(W, H);
    const bool sequential = (st.last_frame >= 0 && frame_idx == st.last_frame + 1);
    const Geom g = make_geom(p, frame_idx);
    const float sx = static_cast<float>(W) / p.reference_width;
    const bool  mt = p.use_openmp;
    (void)mt;

    // ---- 1) تحميل planar ----
#ifdef _OPENMP
#pragma omp parallel for schedule(static) if (mt)
#endif
    for (int y = 0; y < H; ++y) {
        const size_t o = static_cast<size_t>(y) * W;
        load_row(in, y, &st.Y[o], &st.I[o], &st.Q[o], &st.A[o]);
    }

    // ---- 2) OSD قبل الـ DSP ----
    std::fill(st.M.begin(), st.M.end(), 0.f);
    render_osd_planes(st.Y, st.I, st.Q, st.M, W, H, osd);

    // ---- 3) حالة السطور (hysteresis) ----
    if (sequential && !p.stateless_rows) {
        advance_rows(st.rows, H, p, g);
    } else {  // وصول عشوائي / إعادة رندر: أعد تشغيل آخر N فريم لنتيجة حتمية
        std::vector<RowState> tmp(static_cast<size_t>(H));
        for (int f = std::max(0, frame_idx - p.replay_frames + 1); f <= frame_idx; ++f)
            advance_rows(tmp, H, p, make_geom(p, f));
        st.rows.swap(tmp);
    }
    build_row_params(st.rows, st.rp, g, p, W, H);

    const bool have_prev = st.prev_valid && sequential;
    const int  j_step = static_cast<int>(g.time * p.jitter_hz);
    const int  jx = static_cast<int>((rand01(p.seed + 3, j_step, 1, 0) - 0.5f) * 2.f * p.global_jitter_x * sx);
    const int  jy = static_cast<int>((rand01(p.seed + 7, j_step, 2, 0) - 0.5f) * 2.f * p.global_jitter_y * sx);
    const float tail_px = p.dropout_chroma_lag_px * sx;

    // ---- 4) معالجة سطر واحد ----
    auto do_row = [&](int y, LineBuf& lb) {
        const RowParams& rp = st.rp[static_cast<size_t>(y)];
        const float t = rp.t;
        const int   sy = std::clamp(y + jy, 0, H - 1);
        const size_t so = static_cast<size_t>(sy) * W;
        const float *pY = &st.Y[so], *pI = &st.I[so], *pQ = &st.Q[so], *pM = &st.M[so];

        // 4a) أخذ عينات بإزاحة جزئية (sub-pixel) مع التفاف
        {
            const float off = static_cast<float>(jx) + rp.shift;
            const float fl  = std::floor(off);
            const float fr  = off - fl;
            const int base  = ((static_cast<int>(fl) % W) + W) % W;
            for (int x = 0; x < W; ++x) {
                int a = x + base; if (a >= W) a -= W;
                int b = a + 1;    if (b >= W) b = 0;
                lb.sY[x] = pY[a] + (pY[b] - pY[a]) * fr;
                lb.sI[x] = pI[a] + (pI[b] - pI[a]) * fr;
                lb.sQ[x] = pQ[a] + (pQ[b] - pQ[a]) * fr;
                lb.sM[x] = pM[a] + (pM[b] - pM[a]) * fr;
            }
        }

        // 4b) one-pole lag (chroma smear يمتد على الحروف) + انحياز أخضر + كسب السطر
        {
            const float kc = 1.f / (1.f + p.chroma_smear_px * sx * (1.6f * t));
            const float ky = 1.f / (1.f + p.luma_lag_px * sx * t);
            const float clk = 0.35f + 0.65f * rp.lock;
            const float bias_k = 1.f - 0.6f * t;
            float ly = lb.sY[0], li = lb.sI[0], lq = lb.sQ[0];
            for (int x = 0; x < W; ++x) {
                ly += ky * (lb.sY[x] - ly);
                li += kc * (lb.sI[x] - li);
                lq += kc * (lb.sQ[x] - lq);
                const float lw = smoothstep(0.05f, 0.5f, ly);  // لا انحياز على السواد
                lb.oY[x] = ly * rp.gain;
                lb.oI[x] = li * clk + p.green_bias_i * bias_k * lw;
                lb.oQ[x] = lq * clk + p.green_bias_q * bias_k * lw;
            }
        }

        // 4c) حبيبات سوداء داخل منطقة الانهيار
        if (t > 0.10f && p.grain_bed > 0.f) {
            const float k = 0.6f * t * p.grain_bed;
            for (int x = 0; x < W; ++x) {
                const float nz = rand01(p.seed + 61, x >> 1, y, g.held);
                lb.oY[x] *= 1.f - k * nz * nz;
            }
        }

        // 4d) قيعان سوداء
        for (int k = 0; k < rp.ns; ++k) {
            const Streak& s = rp.streaks[static_cast<size_t>(k)];
            const float m = 1.f - s.depth;
            for (int x = s.x0; x <= s.x1; ++x) { lb.oY[x] *= m; lb.oI[x] *= m; lb.oQ[x] *= m; }
        }

        // 4e) حزم شرارات الكروما (مرتبطة بالسطر، تدور بالطور تدريجياً)
        for (int k = 0; k < rp.nb; ++k) {
            const Burst& b = rp.bursts[static_cast<size_t>(k)];
            float ci = b.di, cq = b.dq;
            for (int x = b.x0; x <= b.x1; ++x) {
                const float gate = rand01(p.seed + 79, x >> 1, y, g.held);
                const float comb = std::fabs(std::sin(static_cast<float>(x) * p.comb_freq_x + static_cast<float>(y) * 2.1f + g.time * 39.f));
                const float edge = std::clamp(static_cast<float>(std::min(x - b.x0, b.x1 - x)) * 0.5f, 0.f, 1.f);
                const float cov  = (gate < 0.78f ? 1.f : 0.35f) * edge;
                lb.oY[x] = std::clamp(lb.oY[x] + 0.35f * comb * cov, 0.f, 1.f);
                lb.oI[x] += (ci * b.amp - lb.oI[x]) * cov;
                lb.oQ[x] += (cq * b.amp - lb.oQ[x]) * cov;
                const float ni = ci * b.rot_c - cq * b.rot_s;
                const float nq = ci * b.rot_s + cq * b.rot_c;
                ci = ni; cq = nq;
            }
        }

        // 4f) Dropout notch: حواف مشطية + ذيل استعادة الكروما + حماية OSD
        if (rp.notch.active) {
            const NotchRow& n = rp.notch;
            const int   xs = std::max(0, static_cast<int>(n.xl - n.soft) - 1);
            const float tail_decay = std::exp(-1.f / std::max(1.f, tail_px));
            float tail = 0.f;
            for (int x = xs; x < W; ++x) {
                float d = std::min(static_cast<float>(x) - n.xl, n.xr - static_cast<float>(x)) / n.soft;
                if (d > -1.f && d < 1.5f)
                    d += (rand01(p.seed + 127, x >> 2, y, g.held) - 0.5f) * p.dropout_erosion * 2.f;
                const float amt  = smoothstep(0.f, 1.f, d) * n.vfall * p.dropout_strength;
                tail = std::max(amt, tail * tail_decay);
                const float prot = 1.f - p.osd_protect * lb.sM[x];
                const float ck = std::max(amt * 0.85f, tail * 0.70f) * prot;   // كروما
                const float lk = std::max(amt * 0.94f, tail * 0.30f) * prot;   // لوما
                lb.oY[x] *= 1.f - lk;
                lb.oI[x] *= 1.f - ck;
                lb.oQ[x] *= 1.f - ck;
                if (static_cast<float>(x) > n.xr && tail < 0.01f) break;
            }
        }

        // 4g) حبيبات أساسية + ذاكرة زمنية (تخزين قبل scanline لتجنب التراكم) + تحويل
        {
            const float fbm  = have_prev ? std::min(0.85f, p.feedback_decay * (0.25f + 0.55f * t)) : 0.f;
            const float scan = 1.f - 0.24f * (((y & 1) == 0) ? 0.85f : 0.15f) * t;
            const size_t ro  = static_cast<size_t>(y) * W;
            float *qY = &st.pY[ro], *qI = &st.pI[ro], *qQ = &st.pQ[ro];
            for (int x = 0; x < W; ++x) {
                float yv = lb.oY[x], iv = lb.oI[x], qv = lb.oQ[x];
                if (p.luma_noise > 0.f)
                    yv += (rand01(p.seed + 131, x, y, frame_idx) - 0.5f) * p.luma_noise * (1.f + 2.f * t);
                if (fbm > 0.f) {
                    yv += (qY[x] - yv) * fbm;
                    iv += (qI[x] - iv) * fbm;
                    qv += (qQ[x] - qv) * fbm;
                }
                qY[x] = yv; qI[x] = iv; qQ[x] = qv;
                const RGB c = to_rgb({yv * scan, iv, qv});
                lb.R[x] = c.r; lb.G[x] = c.g; lb.B[x] = c.b;
            }
        }
        store_row(out, y, lb.R.data(), lb.G.data(), lb.B.data(), &st.A[static_cast<size_t>(y) * W]);
    };

#ifdef _OPENMP
#pragma omp parallel if (mt)
#endif
    {
        LineBuf lb(W);
#ifdef _OPENMP
#pragma omp for schedule(static)
#endif
        for (int y = 0; y < H; ++y) do_row(y, lb);
    }

    st.prev_valid = true;
    st.last_frame = frame_idx;
}

// واجهة قديمة متوافقة مع FrameBuffer (float RGB) ، time_sec يُشتق من frame_idx/fps
inline void render_tracking_noise_frame(FrameBuffer& io, EngineState& state, const TrackingParams& p,
                                        const OSDStamp& osd, int frame_idx) {
    const ImageView v = view_of(io);
    render_tracking_noise_frame(v, v, state, p, osd, frame_idx);
}

}  // namespace vhs_tracking_dsp

/* ============================================================================
   AE glue (SmartRender / Render) — sketch
   ----------------------------------------------------------------------------
   static EngineState per-instance (sequence_data), NOT a global.

   ImageView in, out;
   in.data = input_world->data;  in.row_bytes = input_world->rowbytes;
   in.width = input_world->width; in.height = input_world->height;
   // 8-bit:  PF_Pixel8     -> U8_ARGB
   // 16-bit: PF_Pixel16    -> U16_ARGB (u16_max = 32768)
   // float:  PF_PixelFloat -> F32_ARGB
   out = same for output_world;
   int frame_idx = (int)std::lround(in_data->current_time / (double)in_data->time_step);
   params.fps = (float)in_data->time_scale / (float)in_data->local_time_step;
   render_tracking_noise_frame(in, out, state, params, osd, frame_idx);

   - المحرك يعالج الفريم كاملاً بنفسه: لا تستدعيه من داخل PF_Iterate (سطر لكل
     استدعاء). استدعِه مرة واحدة من Render/SmartRender، وPF_Iterate اختياري فقط
     لمراحل التحويل. اترك use_openmp=true أو false حسب ما يفضّله الـ host.
   - AE قد يرندر الفريمات بترتيب عشوائي: المحرك يكتشف ذلك تلقائياً ويعيد تشغيل
     replay_frames لحالة السطور، ويعطّل feedback البكسلي لذلك الفريم.
   - stateless_rows=true => نتيجة حتمية 100% لنفس الفريم (للرندر الموزّع).
   ============================================================================ */