# VHS.M / NTSCRT port status

Last checkpoint: 2026-12-16 (UTC)
Target branch: `native-aex`
Upstream source: https://github.com/finnmckenty/NTSCRT
Pinned upstream revision: `252d2c93c8fd9b032219638834dd107e0fa4283b`

## Source preservation

- `NativeCore/engine` was copied from upstream `port/engine`.
- `NativeCore/codec` was copied from upstream `port/codec`.
- `Presets` contains the original preset JSON files byte-for-byte.
- The engine/codec algorithm source files have not been rewritten. The only engine manifest adjustment is a dev-dependency on `image` for upstream visual-reference examples.
- The original Swift effect sources are retained under `Reference/OriginalSwift`; 14 media import/export/playback utilities (including MP4/GIF export and video playback helpers) are intentionally excluded from that reference copy.
- The AE integration examples and visual comparison tools are copied from upstream, not replacement effect algorithms.
- `Reference/VisualTests/NTSCRT/glitch` contains the original input, 16 argument fixtures, and 16 Mac reference outputs.
- `Reference/VisualTests/NTSCRT/looks` contains 9 original Mac full-look references and the original `TestAssets/testpattern.png`.

## After Effects wrapper

- Plugin crate: `NativePlugin`; output filename: `VHS.M.aex`.
- Current UI is the 46 supported non-Screen-Loop presets; default is `Medium VHS`.
- The five Screen Loop presets are excluded because they depend on live camera/TV feedback rather than a single input-layer effect.
- MP4/GIF import/export UI and app playback controls are not part of the AE effect.
- The wrapper preserves input alpha and transparent-pixel RGB, uses per-effect-instance sequence state (not one global codec stream), calculates SmartPreRender bounds using the upstream downsample geometry, and checks in SmartRender layer pixels on all normal/error exits.
- Current pixel path is 8-bpc ARGB32 only. No float-color-aware flag is advertised.

## Build and comparison

- The first full Windows AEX build succeeded in run `49871696079`. Its artifact contained a Windows x64 PE AEX (17,820,672 bytes), `EffectMain`, `PluginDataEntryFunction2`, and a PiPL resource. That artifact predates the later alpha/per-instance-state hardening; do not treat it as the current test build.
- Windows workflow verifies x64 PE format, AE entry-point exports, and PiPL; packages the AEX beside the required `shaders` folder and NTSCRT/third-party license notices. Linux visual job runs the upstream renderer/comparator against 16 glitch fixtures and 9 static full-look Mac references.
- Windows-hosted visual rendering failed because GitHub's Microsoft Basic Render Driver lost its D3D12 device. The visual parity job has been moved to Ubuntu + Mesa lavapipe/Vulkan, separate from the Windows AEX build.
- Latest full workflow: https://github.com/vamprieieuu/VHS.M/actions/runs/49879661287. Windows native-engine build and source-port regression tests passed; visual-parity job passed; the final AEX plugin compile and PE/PiPL packaging checks were still running at the latest check.

## DRAGON build comparison

- DRAGON's known-good native AEX uses its CMake/MSVC + bundled Adobe SDK/PiPLtool route.
- VHS.M uses the upstream-compatible Rust `after-effects` binding and `pipl` build helper because the NTSCRT engine is Rust. This avoids rewriting the engine into C++.
- The first VHS.M AEX was independently inspected as x64 PE32+, with `EffectMain`, `PluginDataEntryFunction2`, and PiPL. DRAGON's successful artifact has the same essential PE/entrypoint/PiPL contract.
- First VHS.M AEX size was about 17.8 MB versus DRAGON about 7.3 MB; VHS.M also requires its sibling `shaders` directory at runtime. The current Windows workflow repeats the PE, export, and PiPL checks.

## Visual comparison results (Linux Mesa lavapipe/Vulkan)

Run `49879661287` visual-parity job completed successfully.

- 16 original glitch/VCR fixtures rendered and compared. Mean RGB error ranged from 0.000 to 0.016; `roll` was exact. The largest isolated outliers were in `vcr-wrecked` (max 89, 0.02% of pixels above 2) and a few RF cases; mean errors remained near zero.
- 9 original full-look references rendered and compared. Mean RGB error ranged from 0.509 to 0.656, PSNR from 40.0 to 45.0 dB, with 4.12%–9.07% of pixels above a difference of 2.
- These are engine-vs-Mac-reference comparisons on Mesa software Vulkan, not an After Effects host test and not the user's Intel UHD 620 GPU. The CRT shader differences need a separate investigation before claiming pixel-exact parity.

## Known fidelity gaps to resolve before claiming full NTSCRT parity

1. `Look::render_settings` currently supplies the first keyframe. The existing upstream `timeline::Evaluator` should be wired to AE time so animated presets follow their original timeline.
2. `Engine::render` calls the digital codec with `earlier=None`, which is correct for a still image (the same picture stands in for prior frames) but does not reproduce a changing video's earlier-frame history after random seeks. AE SmartPreRender checkouts need to be wired to the engine's `FrameVisitor` for full digital-video parity.
3. The Rust codec port itself documents a small capture-resampling difference from the Mac implementation. Preserve that upstream behavior; do not invent a replacement algorithm. Report measured image differences.
4. The nine full-look visual references cover static supported looks; animated, Digital, Crop, and Screen Loop cases need separate coverage/implementation.

## Next steps

1. Finish run `49879224114`; inspect both the Windows AEX job and the Linux pixel-comparison metrics.
2. Download and inspect the newest artifact; verify AEX exports/PiPL and required runtime files.
3. Resolve timeline evaluation and Digital previous-frame checkouts using the existing upstream evaluator/codec APIs, without changing their algorithms.
4. Have the user install the packaged folder in After Effects 23 on the target Intel UHD 620 machine and report load/render behavior.
5. Only after visual and AE host checks pass, mark stage one complete.
