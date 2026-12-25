// Thin C ABI around the unmodified Analog-NTSC common C++ processor.
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <vector>
#include "rf2/ntsc_processor.h"

extern "C" std::uint32_t vhs_analog_ntsc_param_count() {
  std::size_t count = 0;
  rf2::NtscProcessor::GetParamTable(&count);
  return static_cast<std::uint32_t>(count);
}

extern "C" int vhs_analog_ntsc_process_frame(
    const std::uint8_t* rgb_in,
    std::uint8_t* rgb_out,
    std::uint32_t frame_index,
    const float* param_values,
    std::uint32_t param_count) {
  if (!rgb_in || !rgb_out || !param_values) return 0;
  try {
    std::size_t count = 0;
    const rf2::ParamMeta* table = rf2::NtscProcessor::GetParamTable(&count);
    if (!table || count != param_count) return 0;
    // Match the source plug-in's thread-local processor lifetime. All
    // frame-varying seeds and every exposed parameter are overwritten below.
    static thread_local rf2::NtscProcessor processor;
    for (std::size_t i = 0; i < count; ++i) {
      if (!processor.SetParam(table[i].id, param_values[i])) return 0;
    }
    const std::uint32_t frame_seed = frame_index + 1u;
    processor.effects().controls().random_seed = frame_seed;
    processor.decoder().controls().random_seed = frame_seed;
    processor.encoder().set_frame_index(frame_index);
    std::vector<std::uint8_t> output;
    processor.ProcessFrame(rgb_in, &output);
    constexpr std::size_t kBytes = 720u * 480u * 3u;
    if (output.size() != kBytes) return 0;
    std::memcpy(rgb_out, output.data(), kBytes);
    return 1;
  } catch (...) {
    return 0;
  }
}
