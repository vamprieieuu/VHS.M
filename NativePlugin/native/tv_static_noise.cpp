// Native C++ ports of two TV static shader equations.
// Static Noise 1 mathematical reference: https://github.com/raphaklaus/tv-static-shader
// Static Noise 2 mathematical reference: https://github.com/michaelkolesidis/tv-static-noise
//
// The shader equations and animation data are translated to a deterministic,
// frame-addressable native renderer for After Effects. This keeps the render
// independent from Godot/WebGL and avoids any per-pixel FFI overhead.

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>

namespace {

inline float fractf(float value) {
    return value - std::floor(value);
}

inline std::uint32_t mix32(std::uint32_t x) {
    x ^= x >> 16;
    x *= 0x7feb352dU;
    x ^= x >> 15;
    x *= 0x846ca68bU;
    x ^= x >> 16;
    return x;
}

inline float frame_random(std::uint32_t frame, std::uint32_t salt) {
    return static_cast<float>(mix32(frame ^ salt)) / 4294967295.0f;
}

inline float cubic_track(const float* times, const float* values, int count, float time, float duration) {
    time = std::fmod(time, duration);
    if (time < 0.0f) time += duration;
    int left = 0;
    while (left + 1 < count && time >= times[left + 1]) ++left;
    const int right = (left + 1) % count;
    const float t0 = times[left];
    const float t1 = (right == 0) ? duration : times[right];
    const float p0 = values[left];
    const float p1 = values[right];
    const float span = std::max(1.0e-6f, t1 - t0);
    const float u = std::clamp((time - t0) / span, 0.0f, 1.0f);
    const int previous = (left + count - 1) % count;
    const int next = (right + 1) % count;
    const float previous_time = (left == 0) ? times[count - 1] - duration : times[previous];
    const float next_time = (right == 0) ? times[0] + duration : times[next];
    const float m0 = (p1 - values[previous]) / std::max(1.0e-6f, t1 - previous_time) * span;
    const float m1 = (values[next] - p0) / std::max(1.0e-6f, next_time - t0) * span;
    const float u2 = u * u;
    const float u3 = u2 * u;
    const float h00 = 2.0f*u3 - 3.0f*u2 + 1.0f;
    const float h10 = u3 - 2.0f*u2 + u;
    const float h01 = -2.0f*u3 + 3.0f*u2;
    const float h11 = u3 - u2;
    return h00*p0 + h10*m0 + h01*p1 + h11*m1;
}

inline float shader_one(float time, float st_x, float st_y, float vsync,
                        float mouse_x, float mouse_y) {
    const float scaled_x = st_x * vsync;
    const float scaled_y = st_y * vsync;
    const float dot_value =
        scaled_x * (time * mouse_x) +
        scaled_y * (time * 13352.0f * mouse_y);
    return fractf(std::sin(dot_value) * 8282.0f);
}

inline float shader_two(float pixel_x, float pixel_y, float evolve) {
    // Direct float translation of the WebGL fragment-shader noise expression.
    const float e = fractf(evolve * 0.01f);
    const float cx = pixel_x * e;
    const float cy = pixel_y * e;
    if (std::fabs(cy) < 1.0e-12f) return 0.0f;

    const float first = fractf(
        (cx * 2.4f / cy * 23.0f) +
        std::pow(std::fabs(cy / 22.4f), 3.3f));
    const float second = fractf(
        cx * evolve / std::pow(std::fabs(cy), 0.050f));
    const float product = fractf(first * second);
    if (std::fabs(product) < 1.0e-12f || !std::isfinite(product)) return 0.0f;
    const float nested = fractf(2.0f / product);
    const float result = fractf(23.0f * nested);
    return std::isfinite(result) ? result : 0.0f;
}

inline float static_one_pixel(int x, int y, int width, int height, int frame, float seconds) {
    // Godot AnimationPlayer's 10-second loop: interference and vsync_issues tracks.
    static const float track_time[8] = {0.0f,0.2f,2.0f,2.2f,4.0f,6.1f,7.9f,10.0f};
    static const float interference_x[8] = {-30.0f,20.0f,80.0f,500.0f,1000.0f,-99.0f,10.0f,30.0f};
    static const float interference_y[8] = {-500.0f,40.0f,120.0f,800.0f,200.0f,33.0f,967.0f,20.0f};
    static const float vsync_time[8] = {0.0f,0.4f,1.5f,4.7f,5.2f,7.8f,9.1f,10.0f};
    static const float vsync_value[8] = {0.0f,50.0f,0.0f,322.0f,1.0f,-200.0f,1.0f,0.0f};

    // AE composition time may begin at exactly zero, while the original live
    // Godot scene has already advanced by the time its first frame is displayed.
    // Start at the smallest meaningful shader time instead of emitting an all-black frame.
    const float t = std::fmod(std::max(0.001f, seconds), 10.0f);
    const float ix = cubic_track(track_time, interference_x, 8, t, 10.0f);
    const float iy = cubic_track(track_time, interference_y, 8, t, 10.0f);
    const float vsync = cubic_track(vsync_time, vsync_value, 8, t, 10.0f);

    const std::uint32_t f = static_cast<std::uint32_t>(std::max(0, frame));
    const float mouse_x = ix * (1.045f + (2.23f - 1.045f) * frame_random(f, 0x51f15e5dU));
    const float mouse_y = iy * (-1.01f + (4.3f + 1.01f) * frame_random(f, 0x9e3779b9U));
    const float animated_vsync = vsync * (-1.01f + (2.37f + 1.01f) * frame_random(f, 0x7f4a7c15U));

    // Godot shader: UV divided by (1 / SCREEN_PIXEL_SIZE), i.e. by resolution.
    const float st_x = (static_cast<float>(x) + 0.5f) /
        (static_cast<float>(width) * static_cast<float>(width));
    const float st_y = (static_cast<float>(y) + 0.5f) /
        (static_cast<float>(height) * static_cast<float>(height));
    return shader_one(t, st_x, st_y, animated_vsync, mouse_x, mouse_y);
}

} // namespace

extern "C" void vhs_native_static_noise(
    std::uint8_t* rgba, int width, int height, int frame,
    float time_seconds, int mode, float opacity, float strength) {
    (void)strength; // Static Noise 2 has no strength uniform in its reference shader.
    if (!rgba || width <= 0 || height <= 0 || (mode != 5 && mode != 6)) return;

    const float alpha = std::clamp(opacity, 0.0f, 1.0f);
    if (alpha <= 0.0001f) return;
    for (int y = 0; y < height; ++y) {
        for (int x = 0; x < width; ++x) {
            float sample = 0.0f;
            if (mode == 5) {
                sample = static_one_pixel(x, y, width, height, frame, time_seconds);
            } else {
                // WebGL gl_FragCoord uses a bottom-left origin and pixel centers.
                const float gl_x = static_cast<float>(x) + 0.5f;
                const float gl_y = static_cast<float>(height - y) - 0.5f;
                // A zero evolve value makes e=fract(evolve*0.01) equal zero,
                // collapsing the original shader equation at AE's timeline origin.
                // The source shader is mathematically degenerate at u_time=0 (e=0).
                // A 100 ms startup phase avoids a flat first AE frame while leaving
                // the original noise equation and subsequent timeline time unchanged.
                sample = shader_two(gl_x, gl_y, std::max(0.1f, time_seconds));
            }
            const auto gray = static_cast<std::uint8_t>(
                std::lround(std::clamp(sample, 0.0f, 1.0f) * 255.0f));
            const std::size_t index = (static_cast<std::size_t>(y) * width + x) * 4;
            for (int channel = 0; channel < 3; ++channel) {
                const float original = static_cast<float>(rgba[index + channel]);
                const float output = original + (static_cast<float>(gray) - original) * alpha;
                rgba[index + channel] = static_cast<std::uint8_t>(
                    std::clamp(std::lround(output), 0L, 255L));
            }
            // Alpha is intentionally untouched.
        }
    }
}
