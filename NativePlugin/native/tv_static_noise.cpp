// Native dispatcher for Static Noise 1 and 2.
// Each source shader lives in its own C++ translation unit so the ports stay
// independently testable and maintainable. One call per frame; no per-pixel FFI.
#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>

extern "C" float vhs_native_static1_sample(
    int x, int y, int width, int height, int frame, float seconds);
extern "C" float vhs_native_static2_sample(float pixel_x, float pixel_y, float evolve);

extern "C" void vhs_native_static_noise(
    std::uint8_t* rgba, int width, int height, int frame,
    float time_seconds, int mode, float opacity, float strength) {
    (void)strength; // Neither reference shader exposes a strength uniform.
    if (!rgba || width <= 0 || height <= 0 || (mode != 5 && mode != 6)) return;
    const float alpha = std::clamp(opacity, 0.0f, 1.0f);
    if (alpha <= 0.0001f) return;
    for (int y = 0; y < height; ++y) {
        for (int x = 0; x < width; ++x) {
            float sample;
            if (mode == 5) {
                sample = vhs_native_static1_sample(x, y, width, height, frame, time_seconds);
            } else {
                // WebGL gl_FragCoord uses a bottom-left origin and pixel centers.
                const float gl_x = static_cast<float>(x) + 0.5f;
                const float gl_y = static_cast<float>(height - y) - 0.5f;
                sample = vhs_native_static2_sample(gl_x, gl_y, time_seconds);
            }
            const auto gray = static_cast<float>(
                std::lround(std::clamp(sample, 0.0f, 1.0f) * 255.0f));
            const float screen_rgb[3] = {gray, gray, gray};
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
