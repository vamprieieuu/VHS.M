#include "vhs_tracking_dsp.hpp"
#include "vhs_engine.hpp"

#include <algorithm>
#include <cstdint>
#include <vector>

struct VhsNativeState {
    vhs_tracking_dsp::EngineState tracking;
    vhs::EngineState engine;
    int tracking_direction = -1;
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
                         int frame, float coverage, float wave, float snow, int direction) {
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
    if (state.tracking_direction != direction) {
        state.tracking.reset();
        state.tracking_direction = direction;
    }
    const int ow = direction >= 2 ? height : width;
    const int oh = direction >= 2 ? width : height;
    std::vector<std::uint8_t> oriented(count * 4);
    for (int y = 0; y < height; ++y) {
        for (int x = 0; x < width; ++x) {
            int ox = x, oy = y;
            if (direction == 1) { oy = height - 1 - y; }
            else if (direction == 2) { ox = y; oy = width - 1 - x; }
            else if (direction == 3) { ox = height - 1 - y; oy = x; }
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
    params.green_bias_i = 0.0f;
    params.green_bias_q = 0.0f;
    params.band_top_y = 0.0f;
    params.band_bottom_y = std::clamp(coverage, 0.10f, 0.98f);
    params.band_feather = 0.045f;
    params.tracking_chaos = std::clamp(wave, 0.0f, 1.0f);
    params.max_row_shear_px = 256.0f * std::clamp(wave, 0.0f, 1.0f);
    params.head_switch_skew_px = 64.0f * std::clamp(wave, 0.0f, 1.0f);
    params.spark_density = 0.18f + 0.62f * std::clamp(wave, 0.0f, 1.0f);
    params.grain_bed = std::clamp(snow, 0.0f, 1.0f);
    params.luma_noise = 0.30f * std::clamp(snow, 0.0f, 1.0f);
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
