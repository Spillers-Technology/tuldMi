fn main() {
    // Apply to the final JNI library even when the Android CLI rewrites RUSTFLAGS.
    println!("cargo:rustc-link-arg-cdylib=-Wl,-z,max-page-size=16384");
    tauri_build::build()
}
