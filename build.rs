use std::path::PathBuf;
use std::{env, fs};

fn gamepad_thumbnails() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=assets/gamepads");
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("缺少 Cargo 构建目录")?);
    let mut files = fs::read_dir("assets/gamepads")?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?;
    files.sort();
    let mut table = String::from("&[\r\n");
    for path in files {
        if !matches!(path.extension().and_then(|s| s.to_str()), Some("png" | "webp")) {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("无效的手柄图片文件名 {}", path.display()))?;
        let file = format!("{name}-tray.png");
        image::open(&path)?.thumbnail(84, 84).save(out.join(&file))?;
        table.push_str(&format!("    ({name:?}, include_bytes!({file:?})),\r\n"));
    }
    table.push_str("]\r\n");
    fs::write(out.join("gamepad-thumbnails.rs"), table)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    gamepad_thumbnails()?;
    println!("cargo:rerun-if-changed=assets/periph.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/periph.ico")
        .set_language(0x0804)
        .set("ProductName", "Periph")
        .set("FileDescription", "Periph")
        .compile()?;
    Ok(())
}
