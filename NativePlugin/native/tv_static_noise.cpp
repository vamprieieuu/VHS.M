// Native dispatcher for Static Noise 1, 2 and 3.
// Each source shader lives in its own C++ translation unit so the ports stay
// independently testable and maintainable. One call per frame; no per-pixel FFI.
#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>

extern "C" float vhs_native_static1_sample(
    int x, int y, int width, int height, int frame, float seconds);
extern "C" float vhs_native_static2_sample(float pixel_x, float pixel_y, float evolve);
extern "C" std::uint32_t vhs_native_static3_sample(
    int x, int y, int width, int height, int frame, float seconds);

extern "C" void vhs_native_static_noise(
    std::uint8_t* rgba, int width, int height, int frame,
    float time_seconds, int mode, float opacity, float strength) {
    (void)strength; // Neither reference shader exposes a strength uniform.
    if (!rgba || width <= 0 || height <= 0 || (mode != 5 && mode != 6 && mode != 7)) return;
    const float alpha = std::clamp(opacity, 0.0f, 1.0f);
    if (alpha <= 0.0001f) return;
    for (int y = 0; y < height; ++y) {
        for (int x = 0; x < width; ++x) {
            float screen_rgb[3];
            if (mode == 5) {
                const float sample = vhs_native_static1_sample(x, y, width, height, frame, time_seconds);
                const auto gray = static_cast<float>(
                    std::lround(std::clamp(sample, 0.0f, 1.0f) * 255.0f));
                screen_rgb[0] = screen_rgb[1] = screen_rgb[2] = gray;
            } else if (mode == 6) {
                // WebGL gl_FragCoord uses a bottom-left origin and pixel centers.
                const float gl_x = static_cast<float>(x) + 0.5f;
                const float gl_y = static_cast<float>(height - y) - 0.5f;
                const float sample = vhs_native_static2_sample(gl_x, gl_y, time_seconds);
                const auto gray = static_cast<float>(
                    std::lround(std::clamp(sample, 0.0f, 1.0f) * 255.0f));
                screen_rgb[0] = screen_rgb[1] = screen_rgb[2] = gray;
            } else {
                // Static Noise 3 is a self-contained RGB CRT screen generator.
                // Its internal shader constants are fixed; no extra AE controls are exposed.
                const std::uint32_t packed = vhs_native_static3_sample(
                    x, y, width, height, frame, time_seconds);
                screen_rgb[0] = static_cast<float>((packed >> 16) & 0xffU);
                screen_rgb[1] = static_cast<float>((packed >> 8) & 0xffU);
                screen_rgb[2] = static_cast<float>(packed & 0xffU);
            }
            const std::size_t index = (static_cast<std::size_t>(y) * width + x) * 4;
            for (int channel = 0; channel < 3; ++channel) {
                const float original = static_cast<float>(rgba[index + channel]);
                const float output = original + (screen_rgb[channel] - original) * alpha;
                rgba[index + channel] = static_cast<std::uint8_t>(
                    std::clamp(std::lround(output), 0L, 255L));
            }
            // Preserve source alpha exactly.
        }
    }
}
