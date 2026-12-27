# Source from the repository root on the Linux builder.
export TULDMI_ANDROID_TARGET="${TULDMI_ANDROID_TARGET:-aarch64}"
case "$TULDMI_ANDROID_TARGET" in
    aarch64)
        export TULDMI_ANDROID_ABI=arm64-v8a
        export GGML_CPU_ARM_ARCH=armv8-a
        cargo_target=AARCH64_LINUX_ANDROID
        ;;
    x86_64)
        export TULDMI_ANDROID_ABI=x86_64
        unset GGML_CPU_ARM_ARCH
        cargo_target=X86_64_LINUX_ANDROID
        ;;
    *)
        echo "TULDMI_ANDROID_TARGET must be aarch64 or x86_64." >&2
        return 1
        ;;
esac
export ANDROID_HOME="${ANDROID_HOME:?Set ANDROID_HOME}"
export NDK_HOME="$ANDROID_HOME/ndk/27.2.12479018"
export RUSTUP_TOOLCHAIN=1.101.0
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}"
llvm="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64"
cc_target="${TULDMI_ANDROID_TARGET}_linux_android"
clang_target="$TULDMI_ANDROID_TARGET-linux-android29"
compiler="$llvm/bin/$clang_target-clang"
export "CC_$cc_target=$compiler"
export "CXX_$cc_target=$compiler++"
export "AR_$cc_target=$llvm/bin/llvm-ar"
export "CARGO_TARGET_${cargo_target}_LINKER=$compiler"
export "CARGO_TARGET_${cargo_target}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384"
export "BINDGEN_EXTRA_CLANG_ARGS_$cc_target=--sysroot=$llvm/sysroot --target=$clang_target"
export CMAKE_TOOLCHAIN_FILE="$PWD/mobile/android.cmake"
export LIBCLANG_PATH="${LIBCLANG_PATH:-/usr/lib/llvm-14/lib}"
export GGML_NATIVE=OFF GGML_OPENMP=OFF
