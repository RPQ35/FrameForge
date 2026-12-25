fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        if std::path::Path::new("assets/icons/app_icon.ico").exists() {
            res.set_icon("assets/icons/app_icon.ico");
        }
        let _ = res.compile();
    }
}
