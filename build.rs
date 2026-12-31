fn main() {
    println!("cargo::rerun-if-changed=branding/icon.ico");
    println!("cargo::rerun-if-changed=build.rs");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut res = winresource::WindowsResource::new();
    res.set_icon("branding/icon.ico");
    res.set("ProductName", "PS5MX");
    res.set("FileDescription", "PS5MX — nexHEN PKG и FTP для PlayStation 5");
    res.set("CompanyName", "Максимов Д.А.");
    res.set("LegalCopyright", "MIT License");
    res.set("OriginalFilename", "PS5MX.exe");
    res.set("InternalName", "ps5mx");

    if let Err(e) = res.compile() {
        if cfg!(windows) {
            panic!("не удалось встроить иконку Windows: {e}");
        } else {
            println!("cargo::warning=пропуск ресурсов Windows на не-Windows хосте: {e}");
        }
    }
}