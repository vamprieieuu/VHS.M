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

extern "C" {

void* vhs_native_create() {
    try { return new VhsNativeState(); }
    catch (...) { return nullptr; }
}

void vhs_native_destroy(void* opaque) {
    delete static_cast<VhsNativeState*>(opaque);
}

void vhs_native_tracking(void* opaque, std::uint8_t* rgba, int width, int height,
                         int frame, float tracking_height, float coverage, float position_x, float position_y,
                         float wave, float snow, float stretch, float intensity, float shadow, int mode, int direction) {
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
    const float safe_height = std::clamp(tracking_height, 0.0f, 0.90f);
    const float safe_coverage = std::clamp(coverage, 0.0f, 3.0f);
    const float safe_shadow = std::clamp(shadow, 0.0f, 1.0f);
    const float safe_wave = std::clamp(wave, 0.0f, 1.0f);
    const float safe_snow = std::clamp(snow, 0.0f, 1.0f);
    const float safe_stretch = std::clamp(stretch, 0.0f, 3.0f);
    const float safe_intensity = std::clamp(intensity, 0.0f, 5.0f);
    params.position_x = std::clamp(position_x, -1.0f, 1.0f);
    params.position_y = std::clamp(position_y, -1.0f, 1.0f);
    params.max_bursts_per_row = static_cast<int>(std::round(16.0f * safe_intensity));
    params.black_streak_density = 0.0f; // Avoid isolated black sync-tip spots in the tracking band.
    params.dropout_strength = 0.0f; // Tracking Error 2 must not add a separate black dropout patch.
    params.grain_bed = 0.0f;
    params.hold_frames = 1;
    params.replay_frames = 1;

    // Both Tracking Error profiles use the supplied analog tracking DSP,
    // with neutral monochrome signal failures and no artificial hue overlays.
    params.green_bias_i = 0.0f;
    params.green_bias_q = 0.0f;
    params.spark_chroma_gain = 0.0f;
    params.band_top_y = 0.0f;
    params.band_bottom_y = safe_coverage;
    params.band_feather = 0.035f;
    params.tracking_chaos = 0.68f * safe_wave;
    params.max_row_shear_px = 72.0f * safe_wave;
    params.head_switch_skew_px = 24.0f * safe_wave;
    params.row_correlation = 0.72f;
    params.row_contrast = 0.58f;
    params.spark_density = 0.25f + 0.30f * safe_wave;
    params.luma_noise = 0.0f; // DCP Snow is composited separately with the tracking-band mask.
    params.burst_len_min = std::clamp(0.02f * safe_stretch, 0.005f, 0.90f);
    params.burst_len_max = std::clamp(0.18f * safe_stretch, 0.005f, 0.95f);
    params.chroma_smear_px = 10.0f * safe_stretch;
    params.luma_lag_px = 0.55f;

    if (mode == 1) {
        // Legacy internal mode retained for old project compatibility; neutral output.
        params.green_bias_i = 0.0f;
        params.green_bias_q = 0.0f;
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
        params.global_jitter_x = 0.0f; // Keep wave motion confined to the tracking band.
        params.global_jitter_y = 0.0f;
        params.jitter_hz = 12.0f;
    } else if (mode == 3) {
        // Tracking Error 2: compact lower-edge sync failure with faster line flutter.
        params.green_bias_i = 0.0f;
        params.green_bias_q = 0.0f;
        params.band_top_y = 0.72f;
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
        params.luma_noise = 0.0f; // DCP Snow is composited separately with the tracking-band mask.
        params.global_jitter_x = 0.0f; // Keep wave motion confined to the tracking band.
        params.global_jitter_y = 0.0f;
        params.jitter_hz = 18.0f;
    }
    // Tracking Error is intentionally monochrome: prevent colored RF spark
    // scanlines in every direction (LTR, RTL, vertical and reverse vertical).
    params.spark_chroma_gain = 0.0f;

    // Height Stretch expands the active tracking band down and up together.
    // At 100 the original Tracking Error 2 band is preserved; at 300 it
    // reaches the complete frame (0..1). Do not clamp the lower edge to 0.995:
    // that leaves the final scanlines outside the effect and makes the
    // advertised full-frame stretch impossible.
    const float profile_top = params.band_top_y;
    const float profile_span = std::max(0.05f, params.band_bottom_y - profile_top);
    const float expand = std::clamp((safe_coverage - 1.0f) / 2.0f, 0.0f, 1.0f);
    params.band_top_y = profile_top * (1.0f - expand);
    params.band_bottom_y = profile_top + profile_span
        + (1.0f - (profile_top + profile_span)) * expand;
    params.band_top_y = std::max(params.band_top_y, safe_height * (1.0f - expand));
    params.band_top_y = std::clamp(params.band_top_y, 0.0f, 0.93f);
    params.band_bottom_y = std::clamp(params.band_bottom_y,
        params.band_top_y + 0.05f, 1.0f);
    params.reference_width = 720.0f;
    params.use_openmp = false;
    params.stateless_rows = true;
    params.hold_frames = 1;
    params.replay_frames = 1;

    vhs_tracking_dsp::OSDStamp osd;
    osd.enabled = false;
    // Generate deterministic RF snow first, confined to the same vertical
    // tracking-error band. The tracking DSP is rendered afterward over it.
    if (safe_snow > 0.0f) {
        const auto geom = vhs_tracking_dsp::make_geom(params, frame);
        for (int y = 0; y < oh; ++y) {
            const float ny = static_cast<float>(y) / static_cast<float>(std::max(1, oh - 1));
            const float band_in = vhs_tracking_dsp::smoothstep(
                geom.top - params.band_feather, geom.top + 0.01f, ny);
            const float band_out = 1.0f - vhs_tracking_dsp::smoothstep(
                geom.bot - params.band_feather, geom.bot + params.band_feather, ny);
            const float band_mask = std::clamp(band_in * band_out, 0.0f, 1.0f);
            if (band_mask <= 0.001f) continue;
            for (int x = 0; x < ow; ++x) {
                const int snow_x = (x - static_cast<int>(std::round(params.position_x * static_cast<float>(ow))) + ow) % ow;
                const int snow_y = (y - static_cast<int>(std::round(params.position_y * static_cast<float>(oh))) + oh) % oh;
                const std::uint32_t seed = static_cast<std::uint32_t>(frame) * 0x9E3779B9u
                    ^ static_cast<std::uint32_t>(snow_x) * 0x85EBCA6Bu
                    ^ static_cast<std::uint32_t>(snow_y) * 0xC2B2AE35u;
                std::uint32_t h = seed;
                h ^= h >> 16; h *= 0x7FEB352Du;
                h ^= h >> 15; h *= 0x846CA68Bu;
                h ^= h >> 16;
                const float grain = static_cast<float>(h & 0x00FFFFFFu) / 16777215.0f;
                const float mix = safe_snow * band_mask * (0.18f + 0.62f * grain);
                const std::size_t at = (static_cast<std::size_t>(y) * ow + x) * 4;
                for (int c = 1; c <= 3; ++c) {
                    const float src = static_cast<float>(oriented[at + c]);
                    oriented[at + c] = static_cast<std::uint8_t>(
                        std::clamp(src + (255.0f - src) * mix, 0.0f, 255.0f));
                }
            }
        }
    }

    // Render tracking over the pre-generated snow, preserving the requested
    // compositing order: RF snow underneath the tracking-error distortion.
    vhs_tracking_dsp::render_tracking_noise_frame(view, view, state.tracking, params, osd, frame);

    // A subtle one-row drop shadow follows every generated tracking segment.
    // It is composited from the DSP's own per-row burst geometry, so it tracks
    // Position X/Y, direction and Height Stretch rather than becoming a frame overlay.
    if (safe_shadow > 0.0f) {
        const auto& rows = state.tracking.rp;
        const float shadow_gain = safe_shadow * 0.32f;
        for (int y = 1; y < oh; ++y) {
            const auto& source_row = rows[static_cast<std::size_t>(y - 1)];
            for (int k = 0; k < source_row.nb; ++k) {
                const auto& burst = source_row.bursts[static_cast<std::size_t>(k)];
                for (int x = burst.x0; x <= burst.x1; ++x) {
                    const float edge = std::min({1.0f, static_cast<float>(x - burst.x0 + 1) / 3.0f,
                        static_cast<float>(burst.x1 - x + 1) / 3.0f});
                    const float amount = shadow_gain * edge;
                    const std::size_t at = (static_cast<std::size_t>(y) * ow + x) * 4;
                    for (int channel = 1; channel <= 3; ++channel) {
                        oriented[at + channel] = static_cast<std::uint8_t>(
                            std::clamp(static_cast<float>(oriented[at + channel]) * (1.0f - amount), 0.0f, 255.0f));
                    }
                }
            }
        }
    }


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
