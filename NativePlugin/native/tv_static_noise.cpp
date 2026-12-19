// VHS-style Static 1 / Static 2 renderer.
// The original source shader samples remain the base texture. This native
// damage pass adds moving tracking tears, broad black dropouts, hard cuts,
// chroma bursts and block breakup, with Damage Strength controlling intensity.
// One call per frame, no per-pixel FFI, and source alpha is preserved.
#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>

extern "C" float vhs_native_static1_sample(
    int x, int y, int width, int height, int frame, float seconds);
extern "C" float vhs_native_static2_sample(float pixel_x, float pixel_y, float evolve);

namespace {

inline std::uint32_t mix32(std::uint32_t x) {
    x ^= x >> 16;
    x *= 0x7feb352dU;
    x ^= x >> 15;
    x *= 0x846ca68bU;
    x ^= x >> 16;
    return x;
}

inline float random01(std::uint32_t seed) {
    return static_cast<float>(mix32(seed) >> 8) / 16777215.0f;
}

struct DamageBand {
    int y;
    int thickness;
    int left;
    int right;
    int kind;
    float slope;
    std::uint32_t seed;
};

struct DamageBlock {
    int left;
    int top;
    int right;
    int bottom;
    int kind;
    std::uint32_t seed;
};

struct Rgb {
    float r;
    float g;
    float b;
};

inline Rgb palette_color(std::uint32_t seed, float intensity) {
    // CRT/VHS chroma failures: cyan, magenta, amber, green and violet.
    static const float colors[5][3] = {
        {0.08f, 0.92f, 1.00f},
        {1.00f, 0.08f, 0.72f},
        {1.00f, 0.72f, 0.06f},
        {0.10f, 1.00f, 0.24f},
        {0.54f, 0.16f, 1.00f}
    };
    const int index = static_cast<int>(mix32(seed) % 5U);
    const float scale = std::clamp(intensity, 0.0f, 1.5f) * 255.0f;
    return {colors[index][0] * scale, colors[index][1] * scale, colors[index][2] * scale};
}

inline bool in_band(const DamageBand& band, int x, int y, int width) {
    if (x < band.left || x >= band.right) return false;
    const int segment_width = std::max(1, width / 48);
    const int segment = (x - band.left) / segment_width;
    const float jag = (random01(band.seed ^ (static_cast<std::uint32_t>(segment) * 0x9e3779b9U)) - 0.5f)
        * static_cast<float>(std::max(2, band.thickness * 3));
    const int center = band.y
        + static_cast<int>(std::lround(static_cast<float>(x - band.left) * band.slope + jag));
    return std::abs(y - center) <= band.thickness;
}

} // namespace

extern "C" void vhs_native_static_noise(
    std::uint8_t* rgba, int width, int height, int frame,
    float time_seconds, int mode, float opacity, float strength) {
    if (!rgba || width <= 0 || height <= 0 || (mode != 5 && mode != 6)) return;

    const float alpha = std::clamp(opacity, 0.0f, 1.0f);
    const float damage = std::clamp(strength, 0.0f, 1.0f);
    if (alpha <= 0.0001f) return;

    // Static 1 keeps more of its animated interference character.
    // Static 2 is deliberately harsher: more dropouts, cuts and block damage.
    const bool static_two = (mode == 6);
    const std::uint32_t frame_seed =
        mix32(static_cast<std::uint32_t>(std::max(0, frame)) ^ (static_two ? 0x6d2b79f5U : 0x1b873593U));

    DamageBand bands[20]{};
    DamageBlock blocks[18]{};
    int band_count = 0;
    int block_count = 0;

    if (damage > 0.001f) {
        band_count = std::clamp(
            static_cast<int>(std::lround((static_two ? 5.0f : 3.0f) + damage * (static_two ? 10.0f : 7.0f))),
            1, 18);
        for (int i = 0; i < band_count; ++i) {
            const std::uint32_t seed = mix32(frame_seed ^ (static_cast<std::uint32_t>(i) * 0x85ebca6bU));
            const float ry = random01(seed ^ 0x12345U);
            const float rx = random01(seed ^ 0x8f31U);
            const float rw = random01(seed ^ 0x73a9U);
            const float rt = random01(seed ^ 0x91e1U);
            const float height_scale = static_two ? 0.052f : 0.038f;
            const int thickness = std::max(1, static_cast<int>(std::lround(
                static_cast<float>(height) * (0.004f + rt * height_scale) * (0.45f + damage))));
            const int left = (i % 3 == 0 && static_two)
                ? 0
                : static_cast<int>(rx * static_cast<float>(width) * 0.72f);
            const int span = std::max(1, static_cast<int>(std::lround(
                static_cast<float>(width) * (0.24f + rw * (i % 3 == 0 ? 0.76f : 0.58f)))));
            const int right = std::min(width, left + span);
            int kind;
            if (i == 0) kind = 0;              // Always create a strong black dropout.
            else if (i == 1) kind = 2;         // Ensure visible chroma breakup.
            else {
                const float pick = random01(seed ^ 0xa5a5U);
                kind = pick < (static_two ? 0.62f : 0.50f) ? 0
                    : pick < 0.79f ? 1
                    : pick < 0.94f ? 2 : 3;
            }
            bands[i] = {
                std::min(height - 1, static_cast<int>(ry * static_cast<float>(height))),
                thickness,
                left,
                std::max(left + 1, right),
                kind,
                (random01(seed ^ 0x5511U) - 0.5f) * (static_two ? 0.10f : 0.065f),
                seed
            };
        }

        block_count = std::clamp(
            static_cast<int>(std::lround((static_two ? 3.0f : 2.0f) + damage * (static_two ? 10.0f : 6.0f))),
            1, 16);
        for (int i = 0; i < block_count; ++i) {
            const std::uint32_t seed = mix32(frame_seed ^ (0x27d4eb2dU + static_cast<std::uint32_t>(i) * 0x165667b1U));
            const float rx = random01(seed ^ 0x1111U);
            const float ry = random01(seed ^ 0x2222U);
            const float rw = random01(seed ^ 0x3333U);
            const float rh = random01(seed ^ 0x4444U);
            const int left = static_cast<int>(rx * static_cast<float>(width));
            const int top = static_cast<int>(ry * static_cast<float>(height));
            const int bw = std::max(2, static_cast<int>(std::lround(
                static_cast<float>(width) * (0.018f + rw * (static_two ? 0.24f : 0.15f)))));
            const int bh = std::max(1, static_cast<int>(std::lround(
                static_cast<float>(height) * (0.012f + rh * (static_two ? 0.085f : 0.055f)))));
            const float pick = random01(seed ^ 0x9999U);
            blocks[i] = {
                left, top, std::min(width, left + bw), std::min(height, top + bh),
                (i == 0 || pick < 0.54f) ? 0 : (pick < 0.82f ? 1 : 2), seed
            };
        }
    }

    for (int y = 0; y < height; ++y) {
        for (int x = 0; x < width; ++x) {
            float sample;
            if (!static_two) {
                sample = vhs_native_static1_sample(x, y, width, height, frame, time_seconds);
            } else {
                // WebGL gl_FragCoord uses a bottom-left origin and pixel centers.
                const float gl_x = static_cast<float>(x) + 0.5f;
                const float gl_y = static_cast<float>(height - y) - 0.5f;
                sample = vhs_native_static2_sample(gl_x, gl_y, time_seconds);
            }

            float luma = std::clamp(sample, 0.0f, 1.0f) * 255.0f;
            Rgb color{luma, luma, luma};

            // Fine horizontal sync lines make the field read as an analogue signal.
            if (damage > 0.05f) {
                const int scan_period = static_two ? 3 : 4;
                if (((y + frame) % scan_period) == 0) {
                    const float scan_gain = 1.0f - damage * (static_two ? 0.28f : 0.18f);
                    color.r *= scan_gain;
                    color.g *= scan_gain;
                    color.b *= scan_gain;
                }
            }

            for (int i = 0; i < band_count; ++i) {
                const DamageBand& band = bands[i];
                if (!in_band(band, x, y, width)) continue;

                switch (band.kind) {
                    case 0: { // Deep black tracking dropout.
                        const float remnant = 0.012f + random01(band.seed ^ static_cast<std::uint32_t>(x + y * 31)) * 0.035f;
                        color.r *= remnant;
                        color.g *= remnant;
                        color.b *= remnant;
                        break;
                    }
                    case 1: { // White, torn sync burst.
                        const float burst = 0.66f + random01(band.seed ^ static_cast<std::uint32_t>(x * 7 + y)) * 0.34f;
                        color.r = std::max(color.r, 255.0f * burst);
                        color.g = std::max(color.g, 255.0f * burst);
                        color.b = std::max(color.b, 255.0f * burst);
                        break;
                    }
                    case 2: { // Strong chroma streaks and color-carrier breakup.
                        const Rgb tint = palette_color(band.seed ^ static_cast<std::uint32_t>(x / std::max(1, width / 32)),
                            0.72f + random01(band.seed ^ static_cast<std::uint32_t>(x + y)) * 0.40f);
                        const float mix = static_two ? 0.88f : 0.72f;
                        color.r = color.r * (1.0f - mix) + tint.r * mix;
                        color.g = color.g * (1.0f - mix) + tint.g * mix;
                        color.b = color.b * (1.0f - mix) + tint.b * mix;
                        break;
                    }
                    default: { // Hard binary cut: black gaps mixed with clipped white noise.
                        const bool dark_cut = random01(band.seed ^ static_cast<std::uint32_t>(x * 13 + y * 3)) < 0.62f;
                        const float v = dark_cut ? 2.0f : 246.0f;
                        color = {v, v, v};
                        break;
                    }
                }
            }

            for (int i = 0; i < block_count; ++i) {
                const DamageBlock& block = blocks[i];
                if (x < block.left || x >= block.right || y < block.top || y >= block.bottom) continue;
                const int cell = std::max(1, width / 64);
                const int edge_jitter = static_cast<int>(mix32(block.seed ^ static_cast<std::uint32_t>((x / cell) * 97 + y / 2)) % 5U);
                if ((x + y + edge_jitter) % 7 == 0 && block.kind != 0) continue;
                if (block.kind == 0) {
                    color = {1.0f, 1.0f, 1.0f};
                } else if (block.kind == 1) {
                    const Rgb tint = palette_color(block.seed ^ static_cast<std::uint32_t>(x / cell), 0.86f);
                    color = {tint.r, tint.g, tint.b};
                } else {
                    const float white = 180.0f + random01(block.seed ^ static_cast<std::uint32_t>(x + y * 11)) * 75.0f;
                    color = {white, white, white};
                }
            }

            // Sparse colored specks break up the otherwise monochrome static field.
            if (damage > 0.10f) {
                const std::uint32_t pixel_seed = mix32(frame_seed ^
                    (static_cast<std::uint32_t>(x) * 374761393U) ^
                    (static_cast<std::uint32_t>(y) * 668265263U));
                const float threshold = damage * (static_two ? 0.075f : 0.045f);
                if (random01(pixel_seed) < threshold) {
                    const Rgb tint = palette_color(pixel_seed, 0.48f + random01(pixel_seed ^ 0x55aaU) * 0.55f);
                    color.r = color.r * 0.28f + tint.r * 0.72f;
                    color.g = color.g * 0.28f + tint.g * 0.72f;
                    color.b = color.b * 0.28f + tint.b * 0.72f;
                }
            }

            const std::size_t index = (static_cast<std::size_t>(y) * static_cast<std::size_t>(width)
                + static_cast<std::size_t>(x)) * 4U;
            const float out[3] = {color.r, color.g, color.b};
            for (int channel = 0; channel < 3; ++channel) {
                const float original = static_cast<float>(rgba[index + channel]);
                const float processed = std::clamp(out[channel], 0.0f, 255.0f);
                const float blended = original + (processed - original) * alpha;
                rgba[index + channel] = static_cast<std::uint8_t>(
                    std::clamp(std::lround(blended), 0L, 255L));
            }
            // Alpha is intentionally untouched.
        }
    }
}
