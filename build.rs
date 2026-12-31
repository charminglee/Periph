fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=assets/periph.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/periph.ico")
        .set_language(0x0804)
        .set("ProductName", "Periph")
        .set("FileDescription", "Periph")
        .compile()
}
