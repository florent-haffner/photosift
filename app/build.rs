fn main() {
    // The GPU backend (WebGPU / Dawn) is a shared library shipped next to the app: tell the loader where.
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        // tauri-build already adds @executable_path/../Frameworks, where the bundle puts it
        Ok("macos") => println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path"),
        Ok("linux") => {
            println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN/../lib/PhotoSift");
            println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN");
        }
        _ => {} // Windows looks next to the executable
    }
    tauri_build::build()
}
