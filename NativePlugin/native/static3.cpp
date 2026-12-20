// Static Noise 3 — native port of the user-supplied CRT static generator.
// All effect constants are intentionally internal; AE exposes only Screen Type,
// Screen Opacity and the existing shared Damage Strength control.
#include <algorithm>
#include <cmath>
#include <cstdint>

namespace {
inline float fractf(float value) {
    return value - std::floor(value);
}

inline float clampf(float value, float low, float high) {
    return std::max(low, std::min(value, high));
}

inline float hash21(float x, float y) {
    x = fractf(x * 123.34f);
    y = fractf(y * 456.21f);
    const float d = x * (x + 45.32f) + y * (y + 45.32f);
    return fractf((x + d) * (y + d));
}

inline void hue_to_rgb(float hue, float& r, float& g, float& b) {
    hue = fractf(hue) * 6.0f;
    r = clampf(std::fabs(hue - 3.0f) - 1.0f, 0.0f, 1.0f);
    g = clampf(2.0f - std::fabs(hue - 2.0f), 0.0f, 1.0f);
    b = clampf(2.0f - std::fabs(hue - 4.0f), 0.0f, 1.0f);
}

inline std::uint32_t static_noise_three_pixel(
    int x_pixel, int y_pixel, int width, int height, int frame, float time_seconds) {
    constexpr float kNoiseIntensity = 0.90f;
    constexpr float kRainbowIntensity = 0.85f;
    constexpr float kCurvature = 0.15f;
    constexpr float kScanlineStrength = 0.30f;
    constexpr float kVignetteStrength = 0.50f;
    constexpr float kPi = 3.14159265f;

    float u = static_cast<float>(x_pixel) / static_cast<float>(width);
    float v = static_cast<float>(y_pixel) / static_cast<float>(height);

    // CRT barrel distortion, matching the supplied formula.
    float cx = u * 2.0f - 1.0f;
    float cy = v * 2.0f - 1.0f;
    const float radius_squared = cx * cx + cy * cy;
    const float factor = 1.0f + kCurvature * radius_squared;
    cx *= factor;
    cy *= factor;
    u = cx * 0.5f + 0.5f;
    v = cy * 0.5f + 0.5f;

    if (u < 0.0f || u > 1.0f || v < 0.0f || v > 1.0f) return 0U;

    // Two animated hash scales are retained from the supplied code.
    const float anim_seed = std::floor(time_seconds * 24.0f);
    const float n1 = hash21(
        std::floor(u * static_cast<float>(width) * 0.5f) + anim_seed * 13.7f,
        std::floor(v * static_cast<float>(height) * 0.5f) + anim_seed * 7.3f);
    const float n2 = hash21(
        std::floor(u * static_cast<float>(width)) + anim_seed * 31.1f,
        std::floor(v * static_cast<float>(height)) + anim_seed * 19.9f);
    float static_noise = (n1 * 0.65f + n2 * 0.35f) * kNoiseIntensity;
    static_noise = clampf((static_noise - 0.15f) * 1.45f, 0.0f, 1.0f);

    float out_r = static_noise;
    float out_g = static_noise;
    float out_b = static_noise;

    // Smooth rainbow hue concentrated toward the left and right edges.
    const float edge_mask = std::pow(std::fabs(u * 2.0f - 1.0f), 1.8f);
    const float rainbow_hue = (v * 2.2f) + (u * 0.45f) - (time_seconds * 0.25f);
    float band_r = 0.0f, band_g = 0.0f, band_b = 0.0f;
    hue_to_rgb(rainbow_hue, band_r, band_g, band_b);
    const float rainbow_weight = edge_mask * kRainbowIntensity * (0.4f + 0.6f * static_noise);
    out_r = clampf(out_r + (band_r - out_r) * rainbow_weight, 0.0f, 1.0f);
    out_g = clampf(out_g + (band_g - out_g) * rainbow_weight, 0.0f, 1.0f);
    out_b = clampf(out_b + (band_b - out_b) * rainbow_weight, 0.0f, 1.0f);

    // Horizontal scanlines and CRT vignette.
    const float scanline = 1.0f - kScanlineStrength *
        (0.5f + 0.5f * std::sin(v * static_cast<float>(height) * kPi));
    const float dx = u * 2.0f - 1.0f;
    const float dy = v * 2.0f - 1.0f;
    const float vignette = clampf(
        1.0f - kVignetteStrength * (dx * dx + dy * dy) * 0.55f, 0.0f, 1.0f);
    out_r = clampf(out_r * scanline * vignette, 0.0f, 1.0f);
    out_g = clampf(out_g * scanline * vignette, 0.0f, 1.0f);
    out_b = clampf(out_b * scanline * vignette, 0.0f, 1.0f);

    const auto red = static_cast<std::uint32_t>(std::lround(out_r * 255.0f));
    const auto green = static_cast<std::uint32_t>(std::lround(out_g * 255.0f));
    const auto blue = static_cast<std::uint32_t>(std::lround(out_b * 255.0f));
    return ((red & 0xffU) << 16) | ((green & 0xffU) << 8) | (blue & 0xffU);
}
}

extern "C" std::uint32_t vhs_native_static3_sample(
    int x, int y, int width, int height, int frame, float seconds) {
    (void)frame; // The reference animation is time-based at 24 noise updates/sec.
    if (width <= 0 || height <= 0) return 0U;
    return static_noise_three_pixel(x, y, width, height, frame, seconds);
}
