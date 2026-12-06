fn main() {
    let mut config = slint_build::CompilerConfiguration::new();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        config = config
            .embed_resources(slint_build::EmbedResourcesKind::EmbedForSoftwareRenderer)
            .with_sdf_fonts(true);
    }
    slint_build::compile_with_config("ui/app.slint", config)
        .expect("Failed to compile ui/app.slint");

    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("../src-tauri/icons/icon.ico");
        res.set("ProductName", "DinoDisk");
        res.set("FileDescription", "DinoDisk — Pure Native Rust Drive Health & Space Analyzer");
        let _ = res.compile();
    }
}
