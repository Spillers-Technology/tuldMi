# Use the same ABI/API for both audiopus and whisper.cpp.
set(ANDROID_ABI "$ENV{TULDMI_ANDROID_ABI}")
set(ANDROID_PLATFORM android-29)
set(ANDROID_STL c++_static)
set(ANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES ON)
include("$ENV{NDK_HOME}/build/cmake/android.toolchain.cmake")
