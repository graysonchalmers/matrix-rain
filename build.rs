fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "MatrixRain");
        res.set("FileDescription", "MatrixRain screensaver");
        res.set("OriginalFilename", "MatrixRain.scr");
        res.set("InternalName", "MatrixRain");
        res.set("CompanyName", "Grayson Chalmers");
        res.set("LegalCopyright", "Copyright (c) 2026 Grayson Chalmers");
        res.set("Comments", "Fast GPU-instanced Matrix rain screensaver");
        res.set_version_info(winresource::VersionInfo::FILEVERSION, 0x0003_0000_0000_0000);
        res.set_version_info(winresource::VersionInfo::PRODUCTVERSION, 0x0003_0000_0000_0000);
        if let Err(e) = res.compile() {
            println!("cargo:warning=winresource failed: {e}");
        }
    }
}
