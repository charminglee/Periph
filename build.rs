fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=assets/periph.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/periph.ico")
        .set_language(0x0804)
        .set("ProductName", "外设中心")
        .set("FileDescription", "外设中心")
        .compile()
}
