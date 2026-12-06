fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("../src-tauri/icons/icon.ico");
        res.set("ProductName", "DinoDisk");
        res.set("FileDescription", "DinoDisk — Drive Health & Space Analyzer");
        res.compile().expect("failed to compile Windows resources");
    }
}
