# Source from the repository root on the Linux builder.
export ANDROID_HOME="${ANDROID_HOME:?Set ANDROID_HOME}"
export NDK_HOME="$ANDROID_HOME/ndk/27.2.12479018"
export RUSTUP_TOOLCHAIN=1.101.0
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
llvm="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64"
export CC_aarch64_linux_android="$llvm/bin/aarch64-linux-android29-clang"
export CXX_aarch64_linux_android="$CC_aarch64_linux_android++"
export AR_aarch64_linux_android="$llvm/bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
export CMAKE_TOOLCHAIN_FILE="$PWD/mobile/android.cmake"
export LIBCLANG_PATH="${LIBCLANG_PATH:-/usr/lib/llvm-14/lib}"
export BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android="--sysroot=$llvm/sysroot --target=aarch64-linux-android29"
export GGML_NATIVE=OFF GGML_OPENMP=OFF GGML_CPU_ARM_ARCH=armv8-a
