fn main() {
    slint_build::compile("ui/app.slint").expect("Slint UI failed to compile");
    let icon = "../src-tauri/icons/icon.ico";
    println!("cargo:rerun-if-changed={icon}");
    if std::path::Path::new(icon).is_file() {
        tauri_winres::WindowsResource::new()
            .set_icon(icon)
            .set("ProductName", "Gliscor")
            .set("FileDescription", "Gliscor")
            .compile()
            .expect("embed application icon");
    }
}
