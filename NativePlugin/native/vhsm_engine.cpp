// Imported VHSNoiseEngine: standalone adapter for the VHS.M Screen Type pipeline.
// The procedural math and per-pixel equations are ported from the supplied
// VHSNoiseEngine_Math.cpp / VHSNoiseEngine_Render.cpp. Only the AE-specific
// Iterate8 callback wrapper is replaced with this RGBA-buffer C ABI.
#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>

namespace {
using Fp = double;

inline Fp vhsm_hash21(Fp x, Fp y) {
    const Fp h = x * 127.1 + y * 311.7;
    const Fp s = std::sin(h) * 43758.5453123;
    return s - std::floor(s);
}

inline Fp vhsm_value_noise(Fp x, Fp y) {
    const Fp xi = std::floor(x), yi = std::floor(y);
    const Fp xf = x - xi, yf = y - yi;
    const Fp v00 = vhsm_hash21(xi, yi);
    const Fp v10 = vhsm_hash21(xi + 1.0, yi);
    const Fp v01 = vhsm_hash21(xi, yi + 1.0);
    const Fp v11 = vhsm_hash21(xi + 1.0, yi + 1.0);
    const Fp ux = xf * xf * (3.0 - 2.0 * xf);
    const Fp uy = yf * yf * (3.0 - 2.0 * yf);
    const Fp x1 = v00 + (v10 - v00) * ux;
    const Fp x2 = v01 + (v11 - v01) * ux;
    return x1 + (x2 - x1) * uy;
}

inline Fp vhsm_fbm(Fp x, Fp y, int octaves) {
    Fp total = 0.0, amplitude = 0.5, frequency = 1.0, max_value = 0.0;
    for (int i = 0; i < octaves; ++i) {
        total += vhsm_value_noise(x * frequency, y * frequency) * amplitude;
        max_value += amplitude;
        amplitude *= 0.5;
        frequency *= 2.0;
    }
    return total / max_value;
}

inline Fp vhsm_tracking_wave(Fp y_norm, Fp t, Fp amplitude) {
    const Fp carrier = std::sin(y_norm * 6.2831853 * 2.0 + t * 1.3);
    const Fp wobble = std::sin(y_norm * 6.2831853 * 7.0 - t * 2.7) * 0.25;
    return (carrier + wobble) * amplitude;
}

inline Fp vhsm_channel_sample(Fp x, Fp y, Fp seed, Fp channel_offset, Fp t) {
    const Fp nx = (x + channel_offset) * 0.015 + seed * 97.0;
    const Fp ny = y * 0.08 + t * 11.0;
    return vhsm_fbm(nx, ny, 4);
}

inline std::uint8_t clamp_u8(Fp value) {
    if (value < 0.0) return 0;
    if (value > 255.0) return 255;
    return static_cast<std::uint8_t>(value + 0.5);
}
}

extern "C" void vhs_native_vhsm_engine(
    std::uint8_t* rgba, int width, int height, int frame,
    float time_seconds, float opacity, float intensity) {
    (void)frame; // The supplied engine animates from composition time.
    if (!rgba || width <= 0 || height <= 0) return;
    const Fp blend = std::clamp(static_cast<Fp>(opacity), 0.0, 1.0);
    const Fp amp = std::clamp(static_cast<Fp>(intensity), 0.0, 1.0);
    if (blend <= 0.0001 || amp <= 0.0001) return;

    const Fp w = static_cast<Fp>(width);
    const Fp h = static_cast<Fp>(height);
    const Fp t = static_cast<Fp>(time_seconds);
    constexpr Fp seed = 0.0;
    constexpr Fp drift = 0.20;
    constexpr Fp distortion = 0.35;

    for (int y = 0; y < height; ++y) {
        const Fp y_norm = h > 0.0 ? static_cast<Fp>(y) / h : 0.0;
        const Fp drift_y = static_cast<Fp>(y) + t * drift * 180.0;
        const Fp wave = vhsm_tracking_wave(y_norm, t, distortion * 60.0);
        constexpr Fp eps = 0.001;
        const Fp wave_hi = vhsm_tracking_wave(y_norm + eps, t, distortion * 60.0);
        const Fp slope = (wave_hi - wave) / eps;
        const Fp aberration = std::fabs(slope) * 0.6;
        const Fp scanline_mul = ((y & 1) == 0) ? 1.0 : 0.82;

        for (int x = 0; x < width; ++x) {
            Fp r = 0.0, g = 0.0, b = 0.0;
            const Fp taps[3] = {0.0, -3.0, -6.0};
            const Fp tap_w[3] = {0.5, 0.3, 0.2};
            for (int i = 0; i < 3; ++i) {
                const Fp sx = static_cast<Fp>(x) + wave + taps[i];
                r += vhsm_channel_sample(sx - aberration, drift_y, seed, 0.0, t) * tap_w[i];
                g += vhsm_channel_sample(sx, drift_y, seed, 31.0, t) * tap_w[i];
                b += vhsm_channel_sample(sx + aberration, drift_y, seed, 67.0, t) * tap_w[i];
            }
            const Fp gen_r = clamp_u8(r * 255.0 * amp * scanline_mul);
            const Fp gen_g = clamp_u8(g * 255.0 * amp * scanline_mul);
            const Fp gen_b = clamp_u8(b * 255.0 * amp * scanline_mul);
            const std::size_t index = (static_cast<std::size_t>(y) * static_cast<std::size_t>(width)
                + static_cast<std::size_t>(x)) * 4;
            rgba[index + 0] = clamp_u8(gen_r * blend + rgba[index + 0] * (1.0 - blend));
            rgba[index + 1] = clamp_u8(gen_g * blend + rgba[index + 1] * (1.0 - blend));
            rgba[index + 2] = clamp_u8(gen_b * blend + rgba[index + 2] * (1.0 - blend));
            // Preserve the source alpha exactly.
        }
    }
}
