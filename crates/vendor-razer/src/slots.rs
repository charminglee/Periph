use crate::Mouse;
use anyhow::{Context, Result, bail, ensure};
use device_core::{
    buttons::{Action, Button},
    profiles::Profile,
};

const SLOT_TAG: &[u8; 12] = b"PCenter-slot";

impl Mouse {
    pub fn active_slot(&self) -> Result<u8> {
        let slot = self.0.read(5, 0x84, &[0])?[0];
        ensure!((1..=6).contains(&slot), "板载配置编号无效");
        self.1.set(slot);
        Ok(slot)
    }

    pub fn slots(&self) -> Result<Vec<u8>> {
        let count = self.0.read(5, 0x80, &[0])?[0] as usize;
        ensure!((1..=6).contains(&count), "板载配置数量无效");
        // 05/81 首字节并非有效编号数量。两个编号时接收器返回 05 01 02。
        let data = self.0.read(5, 0x81, &[0; 7][..=count])?;
        let ids = &data[1..];
        ensure!(
            ids.iter()
                .enumerate()
                .all(|(i, id)| (1..=6).contains(id) && !ids[..i].contains(id)),
            "板载槽列表无效"
        );
        Ok(ids.to_vec())
    }

    pub fn select_slot(&self, id: u8, release: impl FnOnce() -> Result<()>) -> Result<()> {
        ensure!(self.slots()?.contains(&id), "板载槽不存在");
        let active = self.active_slot()?;
        if active != id {
            let target = self.bindings(id)?;
            ensure!(
                target.get(&Button::Left) == Some(&Action::Mouse(Button::Left)),
                "目标配置未保留主点击"
            );
            let current = self.bindings(active)?;
            ensure!(self.active_slot()? == active, "板载槽已变化，请刷新");
            release()?;
            crate::check_released(&current, &target)?;
            let sent = self.0.write(5, 4, &[id]);
            if self.active_slot()? != id {
                sent?;
                bail!("板载槽切换未生效");
            }
        }
        Ok(())
    }

    pub(super) fn slot_name(&self, slot: u8) -> Result<(String, bool)> {
        let mut info = Vec::new();
        for offset in [0, 64] {
            let mut data = [0; 69];
            data[0] = slot;
            data[2] = offset;
            let response = self.0.read(5, 0x88, &data)?;
            ensure!(
                response[..3] == data[..3] && response[3..5] == [0, 250],
                "板载名称响应无效"
            );
            info.extend_from_slice(&response[5..]);
            if info[16..].contains(&0) {
                break;
            }
        }
        let bytes = &info[16..info.len().min(116)];
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        let name = std::str::from_utf8(&bytes[..end])?;
        ensure!(
            !name.is_empty() && !name.chars().any(char::is_control),
            "板载名称无效"
        );
        Ok((name.to_owned(), info.starts_with(SLOT_TAG)))
    }

    pub fn create_slot(&self, slot: u8, profile: &Profile) -> Result<()> {
        ensure!(
            (3..=6).contains(&slot) && !self.slots()?.contains(&slot),
            "请选择空闲的用户配置槽"
        );
        ensure!(
            !profile.name.is_empty() && profile.name.len() <= 96,
            "板载配置名称无效"
        );
        let mut info = [0; 250];
        info[..12].copy_from_slice(SLOT_TAG);
        info[12..16].copy_from_slice(&profile.id.to_le_bytes());
        info[16..16 + profile.name.len()].copy_from_slice(profile.name.as_bytes());
        self.0.write(5, 2, &[slot])?;
        let result = (|| -> Result<()> {
            ensure!(self.slots()?.contains(&slot), "新槽位未出现在设备列表中");
            for (index, chunk) in info.chunks(64).enumerate() {
                let mut args = vec![slot, 0, (index * 64) as u8, 0, 250];
                args.extend(chunk);
                self.0.write(5, 8, &args)?;
            }
            let (name, ours) = self.slot_name(slot)?;
            ensure!(ours && name == profile.name, "板载名称读回不一致");
            ensure!(
                self.bindings(slot)?.get(&Button::Left) == Some(&Action::Mouse(Button::Left)),
                "新槽位没有有效的主点击"
            );
            Ok(())
        })();
        if let Err(err) = result {
            if self.active_slot()? != slot {
                self.0
                    .write(5, 3, &[slot])
                    .context("未能撤销本次创建的槽位")?;
            }
            return Err(err);
        }
        Ok(())
    }

    pub fn remove_slot(&self, slot: u8) -> Result<()> {
        ensure!(
            (3..=6).contains(&slot) && self.slots()?.contains(&slot) && self.slot_name(slot)?.1,
            "仅可删除由 Periph 创建的用户槽位"
        );
        ensure!(self.active_slot()? != slot, "不能删除当前槽位");
        let sent = self.0.write(5, 3, &[slot]);
        if self.slots()?.contains(&slot) {
            sent?;
            bail!("板载槽位仍然存在")
        }
        Ok(())
    }
}
