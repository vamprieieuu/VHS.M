# Static 1 / Static 2 native ports

Both reference implementations are translated into independent C++ translation units and are dispatched by `tv_static_noise.cpp`.

## Static 1

- Reference: https://github.com/raphaklaus/tv-static-shader
- Native source: `static1.cpp`
- Preserved: the Godot fragment noise equation, 10-second looping AnimationPlayer key tracks, cubic interpolation, and the script's per-frame randomized parameter multipliers.
- Host adaptation: Godot UV/screen-pixel coordinates and animation state are evaluated from the After Effects frame/time inputs. Output is monochrome and alpha is preserved by the dispatcher.

## Static 2

- Reference: https://github.com/michaelkolesidis/tv-static-noise
- Native source: `static2.cpp`
- Preserved: the original WebGL fragment-shader noise equation and bottom-left `gl_FragCoord` pixel-center convention.
- Host adaptation: WebGL uniforms are supplied from AE frame time and image dimensions. The equation is degenerate at exactly zero time because `fract(u_time * 0.01)` is zero; a 100 ms initial phase avoids a flat first frame. Subsequent positive composition times are unchanged.

## Integration

- `tv_static_noise.cpp` is the one-call-per-frame dispatcher and preserves source alpha.
- `build.rs` compiles all three translation units as C++17 on Windows.
- Existing Screen Type numeric IDs remain unchanged: 5 = Static Noise 1, 6 = Static Noise 2, 3 = TV Error Bars, 4 = Signal Damage.
- Rust-side tests cover animation, grayscale output, and alpha preservation.
