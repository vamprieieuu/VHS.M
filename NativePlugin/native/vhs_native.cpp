#include "vhs_tracking_dsp.hpp"
#include "vhs_engine.hpp"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <vector>

struct VhsNativeState {
    vhs_tracking_dsp::EngineState tracking;
    vhs::EngineState engine;
    int tracking_direction = -1;
    int tracking_mode = -1;
};

namespace {
constexpr int kVhsNoiseWidth = 320;
constexpr int kVhsNoiseHeight = 240;

struct VhsNoiseRgb {
    float r, g, b;
};

inline float vhs_noise_fract(float value) {
    return value - std::floor(value);
}

// Direct C++ translation of pass_1.frag and pass_2.frag.
// Keep the source constants, random function, thresholds, directional
// weights, iteration count, and 320x240 source raster unchanged.
inline float vhs_noise_rand(float x, float y, float time) {
    const float dot = x * 12.9898f + y * 78.233f + time * 37.719f;
    return vhs_noise_fract(std::sin(dot) * 143758.5453f);
}

inline std::uint8_t vhs_noise_unorm8(float value) {
    return static_cast<std::uint8_t>(
        std::lround(std::clamp(value, 0.0f, 1.0f) * 255.0f));
}

inline int vhs_noise_wrap_x(int x) {
    x %= kVhsNoiseWidth;
    return x < 0 ? x + kVhsNoiseWidth : x;
}

inline VhsNoiseRgb vhs_noise_texel(const std::vector<VhsNoiseRgb>& image, int x, int y) {
    x = vhs_noise_wrap_x(x); // OpenGL's default GL_REPEAT horizontal wrap.
    y = std::clamp(y, 0, kVhsNoiseHeight - 1);
    return image[static_cast<std::size_t>(y) * kVhsNoiseWidth + x];
}
}

extern "C" {

void* vhs_native_create() {
    try { return new VhsNativeState(); }
    catch (...) { return nullptr; }
}

void vhs_native_destroy(void* opaque) {
    delete static_cast<VhsNativeState*>(opaque);
}

void vhs_native_tracking(void* opaque, std::uint8_t* rgba, int width, int height,
                         int frame, float coverage, float wave, float snow, float stretch,
                         int mode, int direction) {
    if (!opaque || !rgba || width < 2 || height < 2) return;
    auto& state = *static_cast<VhsNativeState*>(opaque);
    const std::size_t count = static_cast<std::size_t>(width) * static_cast<std::size_t>(height);
    std::vector<std::uint8_t> argb(count * 4);
    for (std::size_t i = 0; i < count; ++i) {
        argb[i * 4 + 0] = rgba[i * 4 + 3];
        argb[i * 4 + 1] = rgba[i * 4 + 0];
        argb[i * 4 + 2] = rgba[i * 4 + 1];
        argb[i * 4 + 3] = rgba[i * 4 + 2];
    }

    direction = std::clamp(direction, 0, 3);
    mode = std::clamp(mode, 1, 3);
    if (state.tracking_direction != direction || state.tracking_mode != mode) {
        state.tracking.reset();
        state.tracking_direction = direction;
        state.tracking_mode = mode;
    }
    const int ow = direction >= 2 ? height : width;
    const int oh = direction >= 2 ? width : height;
    std::vector<std::uint8_t> oriented(count * 4);
    for (int y = 0; y < height; ++y) {
        for (int x = 0; x < width; ++x) {
            int ox = x, oy = y;
            if (direction == 1) { oy = height - 1 - y; }
            else if (direction == 2) { ox = height - 1 - y; oy = x; }
            else if (direction == 3) { ox = y; oy = width - 1 - x; }
            const std::size_t from = (static_cast<std::size_t>(y) * width + x) * 4;
            const std::size_t to = (static_cast<std::size_t>(oy) * ow + ox) * 4;
            std::copy_n(argb.data() + from, 4, oriented.data() + to);
        }
    }

    vhs_tracking_dsp::ImageView view;
    view.data = oriented.data();
    view.width = ow;
    view.height = oh;
    view.row_bytes = static_cast<std::ptrdiff_t>(ow) * 4;
    view.format = vhs_tracking_dsp::PixelFormat::U8_ARGB;

    vhs_tracking_dsp::TrackingParams params;
    const float safe_coverage = std::clamp(coverage, 0.10f, 0.98f);
    const float safe_wave = std::clamp(wave, 0.0f, 1.0f);
    const float safe_snow = std::clamp(snow, 0.0f, 1.0f);
    const float safe_stretch = std::clamp(stretch, 0.25f, 3.0f);

    // Preserve the three distinct analog profiles without painting black
    // dropout blobs over the source. The first profile restores the original
    // VHS tracking chroma bias; the other two use separate, restrained RF hues.
    params.green_bias_i = 0.0f;
    params.green_bias_q = 0.0f;
    params.black_streak_density = 0.0f;
    params.dropout_strength = 0.0f;
    params.grain_bed = 0.0f;
    params.spark_chroma_gain = 1.85f;
    params.band_top_y = 0.0f;
    params.band_bottom_y = safe_coverage;
    params.band_feather = 0.035f;
    params.tracking_chaos = 0.68f * safe_wave;
    params.max_row_shear_px = 72.0f * safe_wave;
    params.head_switch_skew_px = 24.0f * safe_wave;
    params.row_correlation = 0.72f;
    params.row_contrast = 0.58f;
    params.spark_density = 0.25f + 0.30f * safe_wave;
    params.luma_noise = 0.08f * safe_snow;
    params.burst_len_min = std::clamp(0.02f * safe_stretch, 0.005f, 0.90f);
    params.burst_len_max = std::clamp(0.18f * safe_stretch, 0.005f, 0.95f);
    params.chroma_smear_px = 10.0f * safe_stretch;
    params.luma_lag_px = 0.55f;

    if (mode == 1) {
        // Original VHS Tracking: restore the chroma character of the first
        // tracking treatment while keeping the source image and band motion.
        params.green_bias_i = -0.18f * safe_wave;
        params.green_bias_q = 0.12f * safe_wave;
        params.spark_chroma_gain = 2.05f;
        // Downward Tracking Sweep: a coherent, image-derived RF band travels
        // from the top to the bottom over a seamless two-second cycle.
        const float phase = std::fmod(static_cast<float>(std::max(0, frame)), 48.0f) / 47.0f;
        params.band_top_y = phase * (1.0f - safe_coverage);
        params.band_bottom_y = params.band_top_y + safe_coverage;
        params.band_feather = 0.035f;
        params.tracking_chaos = 0.68f * safe_wave;
        params.max_row_shear_px = 72.0f * safe_wave;
        params.head_switch_skew_px = 22.0f * safe_wave;
        params.row_correlation = 0.78f;
        params.row_contrast = 0.58f;
        params.spark_density = 0.25f + 0.28f * safe_wave;
        params.burst_len_min = std::clamp(0.02f * safe_stretch, 0.005f, 0.90f);
        params.burst_len_max = std::clamp(0.20f * safe_stretch, 0.005f, 0.95f);
        params.global_jitter_x = 2.0f * safe_wave;
        params.global_jitter_y = 0.8f * safe_wave;
        params.jitter_hz = 12.0f;
    } else if (mode == 2) {
        // Wide RF Head Drift: a soft cyan/green RF curtain with long,
        // correlated line displacement; no opaque dropout overlay.
        params.green_bias_i = 0.16f * safe_wave;
        params.green_bias_q = -0.11f * safe_wave;
        params.spark_chroma_gain = 2.25f;
        // Broad horizontal displacement and coherent tracking bands.
        params.band_top_y = 0.02f;
        params.band_bottom_y = std::clamp(0.08f + safe_coverage * 0.92f, 0.22f, 0.72f);
        params.band_feather = 0.028f;
        params.tracking_chaos = 0.72f * safe_wave;
        params.max_row_shear_px = 112.0f * safe_wave;
        params.head_switch_skew_px = 36.0f * safe_wave;
        params.row_correlation = 0.90f;
        params.row_contrast = 0.64f;
        params.spark_density = 0.36f + 0.24f * safe_wave;
        params.burst_len_min = std::clamp(0.055f * safe_stretch, 0.005f, 0.90f);
        params.burst_len_max = std::clamp(0.38f * safe_stretch, 0.005f, 0.95f);
        params.chroma_smear_px = 16.0f * safe_stretch;
        params.luma_lag_px = 0.95f;
        params.luma_noise = 0.04f * safe_snow;
        params.global_jitter_x = 3.0f * safe_wave;
        params.global_jitter_y = 1.2f * safe_wave;
        params.jitter_hz = 4.5f;
    } else if (mode == 3) {
        // Tape Edge Flutter: a distinct warm magenta/red chroma tear at the
        // lower edge, with short bursts and fast vertical flutter.
        params.green_bias_i = -0.18f * safe_wave;
        params.green_bias_q = 0.15f * safe_wave;
        params.spark_chroma_gain = 2.10f;
        params.band_top_y = std::clamp(1.0f - safe_coverage * 0.25f, 0.72f, 0.94f);
        params.band_bottom_y = 0.995f;
        params.band_feather = 0.018f;
        params.tracking_chaos = 0.70f * safe_wave;
        params.max_row_shear_px = 96.0f * safe_wave;
        params.head_switch_skew_px = 28.0f * safe_wave;
        params.row_correlation = 0.35f;
        params.row_contrast = 0.66f;
        params.burst_len_min = std::clamp(0.012f * safe_stretch, 0.005f, 0.90f);
        params.burst_len_max = std::clamp(0.09f * safe_stretch, 0.005f, 0.95f);
        params.spark_density = 0.38f + 0.25f * safe_wave;
        params.chroma_smear_px = 9.0f * safe_stretch;
        params.luma_lag_px = 0.35f;
        params.luma_noise = 0.02f * safe_snow;
        params.global_jitter_x = 1.5f * safe_wave;
        params.global_jitter_y = 2.0f * safe_wave;
        params.jitter_hz = 18.0f;
    }
    params.reference_width = 720.0f;
    params.use_openmp = false;
    params.stateless_rows = true;

    vhs_tracking_dsp::OSDStamp osd;
    osd.enabled = false;
    vhs_tracking_dsp::render_tracking_noise_frame(view, view, state.tracking, params, osd, frame);

    for (int y = 0; y < height; ++y) {
        for (int x = 0; x < width; ++x) {
            int ox = x, oy = y;
            if (direction == 1) { oy = height - 1 - y; }
            else if (direction == 2) { ox = height - 1 - y; oy = x; }
            else if (direction == 3) { ox = y; oy = width - 1 - x; }
            const std::size_t from = (static_cast<std::size_t>(oy) * ow + ox) * 4;
            const std::size_t to = (static_cast<std::size_t>(y) * width + x) * 4;
            argb[to + 0] = oriented[from + 0];
            argb[to + 1] = oriented[from + 1];
            argb[to + 2] = oriented[from + 2];
            argb[to + 3] = oriented[from + 3];
        }
    }
    for (std::size_t i = 0; i < count; ++i) {
        rgba[i * 4 + 0] = argb[i * 4 + 1];
        rgba[i * 4 + 1] = argb[i * 4 + 2];
        rgba[i * 4 + 2] = argb[i * 4 + 3];
        rgba[i * 4 + 3] = argb[i * 4 + 0];
    }
}



void vhs_native_noise(std::uint8_t* rgba, int width, int height, int frame,
                     float overall_noise, float bottom_noise) {
    if (!rgba || width < 1 || height < 1) return;

    const float param_x = std::clamp(overall_noise, 0.75f, 1.0f);
    const float param_y = std::clamp(bottom_noise, 0.0f, 0.5f);
    // noise.c sends glfwGetTime() * 0.001 as time.y. A deterministic
    // frame-time equivalent makes AE renders repeatable and scrubbable.
    const float time = static_cast<float>(std::max(0, frame)) * (1.0f / 24.0f) * 0.001f;

    std::vector<VhsNoiseRgb> pass1(
        static_cast<std::size_t>(kVhsNoiseWidth) * kVhsNoiseHeight);
    std::vector<VhsNoiseRgb> pass2(pass1.size());

    // Original pass_1.frag at its exact fixed 320x240 resolution.
    for (int y = 0; y < kVhsNoiseHeight; ++y) {
        const float uv_y = 1.0f - (static_cast<float>(y) + 0.5f) / kVhsNoiseHeight;
        for (int x = 0; x < kVhsNoiseWidth; ++x) {
            const float uv_x = (static_cast<float>(x) + 0.5f) / kVhsNoiseWidth;
            const float noise = vhs_noise_rand(5.0f * uv_x, 5.0f * uv_y, time);
            const float nfx = 0.6f * vhs_noise_rand(noise, uv_x, time) + 0.7f;
            const float nfy = 0.6f * vhs_noise_rand(noise, uv_y, time) + 0.7f;
            const float nfz = 0.6f * vhs_noise_rand(nfx, nfy, time) + 0.7f;
            const float edge = std::pow(1.0125f - uv_y, 8.0f);
            const float threshold = std::min(param_x, 1.0f - param_y * std::sin(3.14159265359f * edge));
            const float value = noise >= threshold ? 1.0f : 0.0f;
            const std::size_t at = static_cast<std::size_t>(y) * kVhsNoiseWidth + x;
            // The source creates an RGB8 texture between the two passes.
            pass1[at] = {
                vhs_noise_unorm8(value * nfx) / 255.0f,
                vhs_noise_unorm8(value * nfy) / 255.0f,
                vhs_noise_unorm8(value * nfz) / 255.0f
            };
        }
    }

    // Original pass_2.frag: same random seeds, 4 + ceil(8*fx) taps,
    // and asymmetric 16x / 32x horizontal streak weights.
    for (int y = 0; y < kVhsNoiseHeight; ++y) {
        const float uv_y = 1.0f - (static_cast<float>(y) + 0.5f) / kVhsNoiseHeight;
        for (int x = 0; x < kVhsNoiseWidth; ++x) {
            const float uv_x = (static_cast<float>(x) + 0.5f) / kVhsNoiseWidth;
            const float fx = vhs_noise_rand(uv_x, uv_y, time);
            const float fy = vhs_noise_rand(fx, uv_x, time);
            const float fz = vhs_noise_rand(fx, uv_y, time);
            const int fsteps = 4 + static_cast<int>(std::ceil(8.0f * fx));
            VhsNoiseRgb color = vhs_noise_texel(pass1, x, y);
            for (int tap = 0; tap < fsteps; ++tap) {
                const float i = static_cast<float>(tap) + 0.1f;
                const VhsNoiseRgb right = vhs_noise_texel(pass1, x + tap, y);
                const VhsNoiseRgb left = vhs_noise_texel(pass1, x - tap, y);
                const float right_weight = 16.0f * fy / i;
                const float left_weight = 32.0f * fz / i;
                color.r += right.r * right_weight + left.r * left_weight;
                color.g += right.g * right_weight + left.g * left_weight;
                color.b += right.b * right_weight + left.b * left_weight;
            }
            const std::size_t at = static_cast<std::size_t>(y) * kVhsNoiseWidth + x;
            // The second pass also writes to a normalized RGB8 framebuffer.
            pass2[at] = {
                vhs_noise_unorm8(color.r / fsteps) / 255.0f,
                vhs_noise_unorm8(color.g / fsteps) / 255.0f,
                vhs_noise_unorm8(color.b / fsteps) / 255.0f
            };
        }
    }

    // noise.c linearly blits the 320x240 second pass to the window. Match
    // that scaling, then screen the black-backed noise over the AE picture.
    for (int y = 0; y < height; ++y) {
        const float sy = std::clamp(
            (static_cast<float>(y) + 0.5f) * kVhsNoiseHeight / height - 0.5f,
            0.0f, static_cast<float>(kVhsNoiseHeight - 1));
        const int y0 = static_cast<int>(std::floor(sy));
        const int y1 = std::min(y0 + 1, kVhsNoiseHeight - 1);
        const float fy = sy - y0;
        for (int x = 0; x < width; ++x) {
            const float sx = std::clamp(
                (static_cast<float>(x) + 0.5f) * kVhsNoiseWidth / width - 0.5f,
                0.0f, static_cast<float>(kVhsNoiseWidth - 1));
            const int x0 = static_cast<int>(std::floor(sx));
            const int x1 = std::min(x0 + 1, kVhsNoiseWidth - 1);
            const float fx = sx - x0;
            const auto p00 = pass2[static_cast<std::size_t>(y0) * kVhsNoiseWidth + x0];
            const auto p10 = pass2[static_cast<std::size_t>(y0) * kVhsNoiseWidth + x1];
            const auto p01 = pass2[static_cast<std::size_t>(y1) * kVhsNoiseWidth + x0];
            const auto p11 = pass2[static_cast<std::size_t>(y1) * kVhsNoiseWidth + x1];
            const auto bilinear = [&](float VhsNoiseRgb::*channel) {
                const float top = p00.*channel * (1.0f - fx) + p10.*channel * fx;
                const float bottom = p01.*channel * (1.0f - fx) + p11.*channel * fx;
                return top * (1.0f - fy) + bottom * fy;
            };
            const std::size_t at = (static_cast<std::size_t>(y) * width + x) * 4;
            rgba[at + 0] = vhs_noise_unorm8(rgba[at + 0] / 255.0f + bilinear(&VhsNoiseRgb::r));
            rgba[at + 1] = vhs_noise_unorm8(rgba[at + 1] / 255.0f + bilinear(&VhsNoiseRgb::g));
            rgba[at + 2] = vhs_noise_unorm8(rgba[at + 2] / 255.0f + bilinear(&VhsNoiseRgb::b));
            // Keep the source alpha exactly as it was.
        }
    }
}

void vhs_native_engine(void* opaque, std::uint8_t* rgba, int width, int height, int frame, const float* values) {
    if (!opaque || !rgba || width < 2 || height < 2) return;
    auto& state = *static_cast<VhsNativeState*>(opaque);
    vhs::ImageView view;
    view.data = rgba;
    view.width = width;
    view.height = height;
    view.row_bytes = static_cast<std::size_t>(width) * 4;
    view.fmt = vhs::Format::U8;
    view.order = vhs::Order::RGBA;
    vhs::Params params;
    params.threads = 1;
    if (values) {
        params.black_lift = values[0]; params.white_ceiling = values[1]; params.knee = values[2];
        params.saturation = values[3]; params.bias_i = values[4]; params.bias_q = values[5];
        params.luma_soft_px = values[6]; params.edge_amount = values[7]; params.edge_radius_px = values[8];
        params.chroma_soft_px = values[9]; params.chroma_shift_px = values[10]; params.chroma_vblur = values[11];
        params.luma_noise = values[12]; params.chroma_noise = values[13]; params.grain_len_px = values[14];
        params.scanline_depth = values[15]; params.jitter_px = values[16]; params.track_band = values[17];
        params.track_amount_px = values[18]; params.dropout_rate = values[19]; params.feedback = values[20];
        params.mix = values[21];
    }
    vhs::Engine::process(state.engine, view, view, params, frame);
}

}
