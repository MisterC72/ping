use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=native/audio_native.cpp");
    println!("cargo:rerun-if-changed=build.rs");

    let sdk_lib = Path::new(r"C:\Program Files (x86)\Windows Kits\10\Lib");
    if let Ok(versions) = std::fs::read_dir(sdk_lib) {
        let mut versions: Vec<_> = versions.flatten().collect();
        versions.sort_by_key(|entry| entry.file_name());
        if let Some(version) = versions.last() {
            println!(
                "cargo:rustc-link-search=native={}",
                version.path().join("um").join("x64").display()
            );
            println!(
                "cargo:rustc-link-search=native={}",
                version.path().join("ucrt").join("x64").display()
            );
        }
    }

    println!("cargo:rustc-link-lib=ole32");
    println!("cargo:rustc-link-lib=oleaut32");
    println!("cargo:rustc-link-lib=propsys");
    println!("cargo:rustc-link-lib=uuid");
    println!("cargo:rustc-link-lib=version");

    #[cfg(windows)]
    {
        let sdk = Path::new(r"C:\Program Files (x86)\Windows Kits\10\Include");
        if let Ok(versions) = std::fs::read_dir(sdk) {
            let mut versions: Vec<_> = versions.flatten().collect();
            versions.sort_by_key(|entry| entry.file_name());
            if let Some(version) = versions.iter().rev().find(|v| v.path().join("um").exists()) {
                let root = version.path();
                cc::Build::new()
                    .cpp(true)
                    .file("native/audio_native.cpp")
                    .include(root.join("um"))
                    .include(root.join("shared"))
                    .include(root.join("winrt"))
                    .flag_if_supported("/std:c++17")
                    .flag_if_supported("/DWINVER=0x0A00")
                    .flag_if_supported("/D_WIN32_WINNT=0x0A00")
                    .flag_if_supported("/DNTDDI_VERSION=0x0A000000")
                    .flag_if_supported("/DUNICODE")
                    .flag_if_supported("/D_UNICODE")
                    .compile("audio_native");
            }
        }
    }
}
