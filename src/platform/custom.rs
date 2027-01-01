use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::{env, fs};

use anyhow::{Context, Result, ensure};
use device_core::{Appearance, DeviceImage};
use serde::{Deserialize, Serialize};

use super::save_json;

const FILE: &str = "devices.json";

pub fn directory() -> Result<PathBuf> {
    Ok(env::home_dir()
        .context("无法获取用户主目录")?
        .join(".periph")
        .join("custom"))
}

#[derive(Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Customizations {
    pub mouse:    Appearance,
    pub keyboard: Appearance,
}

impl Customizations {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join(FILE);
        match path.metadata() {
            Ok(info) => ensure!(info.len() <= 8192, "设备自定义配置过大"),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        }
        let data: Self = serde_json::from_slice(&fs::read(path)?)?;
        data.mouse.validate()?;
        data.keyboard.validate()?;
        Ok(data)
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        self.mouse.validate()?;
        self.keyboard.validate()?;
        save_json(dir.join(FILE), self)
    }
}

pub fn image_path(dir: &Path, image: &DeviceImage) -> Option<PathBuf> {
    image.valid_file().then(|| dir.join(&image.file))
}
