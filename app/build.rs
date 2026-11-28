fn main() {
    // The GPU backend (WebGPU / Dawn) is a shared library shipped next to the executable (and in the .app's
    // Frameworks folder, /usr/lib/photosift on Linux): tell the loader where.
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => {
            println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path");
            println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path/../Frameworks");
        }
        Ok("linux") => {
            println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN");
            println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN/../lib/photosift-app");
        }
        _ => {} // Windows looks next to the executable
    }
}
