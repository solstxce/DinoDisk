fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent-dark".into());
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
