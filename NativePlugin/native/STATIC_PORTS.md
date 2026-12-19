# Static 1 / Static 2 native ports

Both source shaders remain the base noise generators, translated into independent C++ translation units and dispatched by `tv_static_noise.cpp`. A native VHS-damage pass now develops both into full-screen analogue signal failure rather than leaving them as plain monochrome static.

## Static 1

- Reference: https://github.com/raphaklaus/tv-static-shader
- Native source: `static1.cpp`
- Preserved: the Godot fragment noise equation, 10-second looping AnimationPlayer key tracks, cubic interpolation, and per-frame randomized parameter multipliers.
- Character: animated interference and sync variation form the base; the VHS layer adds jagged horizontal tracking tears, thick black dropouts, clipped white sync bursts, chroma streaks and fragmented blocks.

## Static 2

- Reference: https://github.com/michaelkolesidis/tv-static-noise
- Native source: `static2.cpp`
- Preserved: the original WebGL fragment-shader noise equation and bottom-left `gl_FragCoord` pixel-center convention.
- Startup: the source equation is degenerate at exactly zero time because `fract(u_time * 0.01)` is zero; a 100 ms initial phase avoids a flat first frame. Subsequent positive composition times are unchanged.
- Character: deliberately harsher than Static 1, with more frequent deep black tracking dropouts, hard horizontal cuts, chroma-carrier breakup and rectangular signal fragments.

## VHS damage layer and integration

- `tv_static_noise.cpp` applies moving frame-seeded bands and blocks after the source shader sample. The pattern changes with the frame, with jagged tear edges, black gaps, white bursts, cyan/magenta/amber/green/violet chroma and sparse colored specks.
- The existing `Damage Strength` control now drives the amount and severity of these additions for Static 1 and Static 2. At zero, the original monochrome shader texture remains; increasing the control adds more damage.
- The renderer makes one native call per frame, runs the per-pixel work in C++, and preserves source alpha.
- `build.rs` compiles all translation units as C++17 on Windows.
- Existing Screen Type numeric IDs remain unchanged: 5 = Static Noise 1, 6 = Static Noise 2, 3 = TV Error Bars, 4 = Signal Damage.
- Windows tests verify animation, black dropout streaks, chroma breakup, strength response and alpha preservation.
