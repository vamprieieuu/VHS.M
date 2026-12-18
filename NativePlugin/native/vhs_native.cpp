#include "vhs_tracking_dsp.hpp"
#include "vhs_engine.hpp"

#include <algorithm>
#include <cstdint>
#include <vector>

struct VhsNativeState {
    vhs_tracking_dsp::EngineState tracking;
    vhs::EngineState engine;
    int tracking_direction = -1;
    int tracking_mode = -1;
};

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
    mode = std::clamp(mode, 1, 4);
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
    params.green_bias_i = 0.0f;
    params.green_bias_q = 0.0f;
    params.band_top_y = 0.0f;
    params.band_bottom_y = safe_coverage;
    params.band_feather = 0.045f;
    params.tracking_chaos = safe_wave;
    params.max_row_shear_px = 256.0f * safe_wave;
    params.head_switch_skew_px = 64.0f * safe_wave;
    params.spark_density = 0.18f + 0.62f * safe_wave;
    params.grain_bed = safe_snow;
    params.luma_noise = 0.30f * safe_snow;
    // Stretch lengthens the horizontal RF streaks and chroma tails, reducing
    // the cramped, overlapping appearance without changing the original DSP.
    params.burst_len_min = std::clamp(0.03f * safe_stretch, 0.005f, 0.90f);
    params.burst_len_max = std::clamp(0.28f * safe_stretch, 0.005f, 0.95f);
    params.chroma_smear_px = 14.0f * safe_stretch;
    if (mode == 2) {
        // The reverse sweep is anchored at the lower edge and travels upward.
        params.band_top_y = std::max(0.0f, 1.0f - safe_coverage);
        params.band_bottom_y = 0.98f;
        params.tracking_chaos = 0.92f * safe_wave;
        params.max_row_shear_px = 220.0f * safe_wave;
        params.head_switch_skew_px = 48.0f * safe_wave;
        params.spark_density = 0.22f + 0.55f * safe_wave;
    } else if (mode == 3) {
        // Wide RF head drift: broad row displacement and long, connected bursts.
        params.band_top_y = 0.0f;
        params.band_bottom_y = std::clamp(safe_coverage * 1.20f, 0.15f, 0.98f);
        params.tracking_chaos = safe_wave;
        params.max_row_shear_px = 320.0f * safe_wave;
        params.head_switch_skew_px = 96.0f * safe_wave;
        params.row_correlation = 0.82f;
        params.row_contrast = 0.92f;
        params.burst_len_min = std::clamp(0.06f * safe_stretch, 0.005f, 0.90f);
        params.burst_len_max = std::clamp(0.42f * safe_stretch, 0.005f, 0.95f);
        params.spark_density = 0.35f + 0.55f * safe_wave;
        params.black_streak_density = 0.72f;
        params.dropout_strength = 0.62f;
    } else if (mode == 4) {
        // Tape-edge flutter: narrower band, faster tearing, and more chroma drag.
        params.band_top_y = 0.08f;
        params.band_bottom_y = std::clamp(0.08f + safe_coverage * 0.82f, 0.15f, 0.96f);
        params.tracking_chaos = 0.78f * safe_wave;
        params.max_row_shear_px = 180.0f * safe_wave;
        params.head_switch_skew_px = 54.0f * safe_wave;
        params.row_correlation = 0.70f;
        params.row_contrast = 0.86f;
        params.burst_len_min = std::clamp(0.025f * safe_stretch, 0.005f, 0.90f);
        params.burst_len_max = std::clamp(0.24f * safe_stretch, 0.005f, 0.95f);
        params.spark_density = 0.30f + 0.52f * safe_wave;
        params.chroma_smear_px = 19.0f * safe_stretch;
        params.dropout_strength = 0.78f;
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
