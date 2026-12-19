// Static 2 — faithful native port of michaelkolesidis/tv-static-noise.
// The original WebGL fragment equation is retained verbatim in float math.
// AE time zero needs a 100 ms startup phase because the source equation has
// e=fract(u_time*0.01)=0 and is undefined/flat at exactly zero.
#include <algorithm>
#include <cmath>

namespace {
inline float fractf(float value) {
    return value - std::floor(value);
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
}

extern "C" float vhs_native_static2_sample(float pixel_x, float pixel_y, float evolve) {
    return shader_two(pixel_x, pixel_y, std::max(0.1f, evolve));
}
