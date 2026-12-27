# Handed to every CMake build in the workspace (CMAKE_TOOLCHAIN_FILE in .cargo/config.toml).
# On Windows the workspace links the static C runtime (+crt-static, needed by sherpa-onnx's /MT
# libraries). Projects that pick the runtime through CMake rather than cmake-rs's -MT flag must
# be told too, or their objects import the DLL runtime (LNK4217) into a static-runtime binary:
#   - CMAKE_MSVC_RUNTIME_LIBRARY, for projects with policy CMP0091 NEW;
#   - OPUS_STATIC_RUNTIME, libopus's own switch (opusic-sys), which otherwise forces /MD.
# Elsewhere this file does nothing.
if(CMAKE_HOST_WIN32 OR CMAKE_HOST_SYSTEM_NAME STREQUAL "Windows")
  set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded" CACHE STRING "Static C runtime, matching +crt-static")
  set(OPUS_STATIC_RUNTIME ON CACHE BOOL "Static C runtime, matching +crt-static")

  # FindSIMD in ggml otherwise compiles Whisper for the CI machine, including
  # AVX-512 on some runners. This also affects Vulkan's CPU fallback. Override
  # cached feature probes when reconfiguring an existing Windows target.
  set(GGML_NATIVE OFF CACHE BOOL "Do not probe the builder's CPU" FORCE)
  set(GGML_AVX2 ON CACHE BOOL "Windows x64 transcription baseline" FORCE)
  foreach(feature AVX512 AVX512_VBMI AVX512_VNNI AVX512_BF16 AVX_VNNI AMX_TILE AMX_INT8 AMX_BF16)
    set(GGML_${feature} OFF CACHE BOOL "Keep Whisper compatible with AVX2" FORCE)
  endforeach()
endif()
