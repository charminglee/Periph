use crate::Mouse;
use anyhow::{Result, bail, ensure};
use device_core::macros::{Input, Macro, Step, parse_sequence};

const MARKER: &[u8; 12] = b"PeriphCenter";
const CHUNK: usize = 72;

fn compile(m: &Macro) -> Result<(Vec<u8>, [u8; 250])> {
    m.playback.validate()?;
    ensure!(
        m.id != 0 && !m.name.is_empty() && m.name.len() <= 96,
        "宏名称或编号无效"
    );
    let steps = parse_sequence(&m.sequence)?;
    let mut name = [0; 250];
    name[..12].copy_from_slice(MARKER);
    name[12..16].copy_from_slice(&m.id.to_le_bytes());
    name[16..20].copy_from_slice(&(steps.len() as u32).to_le_bytes());
    name[20..20 + m.name.len()].copy_from_slice(m.name.as_bytes());

    let mut bytes = Vec::new();
    let mut buttons = 0u8;
    for step in steps {
        match step {
            Step::Down(Input::Key(k)) => bytes.extend([1, k]),
            Step::Up(Input::Key(k)) => bytes.extend([2, k]),
            Step::Down(Input::Mouse(n)) | Step::Up(Input::Mouse(n)) => {
                let bit = 1 << (n - 1);
                if matches!(step, Step::Down(_)) {
                    buttons |= bit
                } else {
                    buttons &= !bit
                }
                bytes.extend([8, buttons]);
            }
            Step::Wheel(ticks) => bytes.extend([10, ticks as u8]),
            Step::Wait(ms) if ms < 256 => bytes.extend([17, ms as u8]),
            Step::Wait(ms) => {
                bytes.push(18);
                bytes.extend(ms.to_be_bytes());
            }
        }
    }
    Ok((bytes, name))
}

fn chunk(id: u16, offset: usize, n: usize) -> Vec<u8> {
    let mut data = vec![0; 7 + n];
    data[..2].copy_from_slice(&id.to_be_bytes());
    data[2..6].copy_from_slice(&(offset as u32).to_be_bytes());
    data[6] = n as u8;
    data
}

impl Mouse {
    fn macro_storage(&self) -> Result<(u16, u32)> {
        let data = self.0.read(6, 0x8e, &[0; 14])?;
        let total = u32::from_be_bytes(data[2..6].try_into()?);
        let free = u32::from_be_bytes(data[6..10].try_into()?);
        ensure!(free <= total && total > 0, "板载宏容量返回异常");
        Ok((u16::from_be_bytes([data[0], data[1]]), free))
    }
    pub fn macro_space(&self) -> Result<u32> {
        Ok(self.macro_storage()?.1)
    }

    pub fn macro_ids(&self) -> Result<Vec<u16>> {
        let data = self.0.read(6, 0x80, &[0; 2])?;
        let count = u16::from_be_bytes([data[0], data[1]]);
        ensure!(count <= 1024, "板载宏数量无效");
        let mut ids = vec![];
        for start in (0..count).step_by(32) {
            let n = usize::from((count - start).min(32));
            let mut args = vec![0; 4 + 2 * n];
            args[..2].copy_from_slice(&start.to_be_bytes());
            let data = self.0.read(6, 0x8b, &args)?;
            let size = u16::from_be_bytes([data[2], data[3]]);
            ensure!(
                data[..2] == args[..2] && (size == count || usize::from(size) == n),
                "板载宏列表偏移或数量不正确"
            );
            for &pair in data[4..].as_chunks::<2>().0 {
                let id = u16::from_be_bytes(pair);
                ensure!(id != 0 && !ids.contains(&id), "板载宏编号重复或无效");
                ids.push(id);
            }
        }
        Ok(ids)
    }

    fn macro_header(&self, id: u16) -> Result<[u8; 20]> {
        let mut args = [0; 26];
        args[..2].copy_from_slice(&id.to_be_bytes());
        let data = self.0.read(6, 0x8c, &args)?;
        ensure!(data[..4] == args[..4], "板载宏信息应答不匹配");
        Ok(data[6..].try_into()?)
    }

    fn matches_macro(&self, id: u16, program: &[u8]) -> Result<bool> {
        let mut args = [0; 6];
        args[..2].copy_from_slice(&id.to_be_bytes());
        let data = self.0.read(6, 0x88, &args)?;
        ensure!(data[..2] == args[..2], "板载宏长度应答不匹配");
        if (program.len() as u32).to_be_bytes() != data[2..] {
            return Ok(false);
        }
        for (i, slice) in program.chunks(CHUNK).enumerate() {
            let args = chunk(id, i * CHUNK, slice.len());
            let data = self.0.read(6, 0x89, &args)?;
            ensure!(data[..7] == args[..7], "板载宏步骤应答不匹配");
            if &data[7..] != slice {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn local_macro(&self, id: u16, macros: &[Macro]) -> Result<Option<u32>> {
        let header = self.macro_header(id)?;
        if &header[..12] == MARKER {
            let local = u32::from_le_bytes(header[12..16].try_into()?);
            if let Some(m) = macros.iter().find(|m| m.id == local) {
                let (program, name) = compile(m)?;
                if name[..20] == header && self.matches_macro(id, &program)? {
                    return Ok(Some(local));
                }
            }
        }
        Ok(None)
    }

    pub fn clean_macros(&self, reserved: &[u16]) -> Result<()> {
        let ids = self.macro_ids()?;
        if ids.is_empty() {
            return Ok(());
        }
        let used = self.bound_macros()?;
        let mut unused = Vec::new();
        for &id in &ids {
            if !used.contains(&id)
                && !reserved.contains(&id)
                && self.macro_header(id)?.starts_with(MARKER)
            {
                unused.push(id);
            }
        }
        ensure!(ids == self.macro_ids()?, "板载宏列表已改变，已取消清理");
        for &id in &unused {
            self.0.write(6, 3, &id.to_be_bytes())?;
        }
        let remaining = self.macro_ids()?;
        ensure!(
            ids.iter()
                .all(|id| remaining.contains(id) != unused.contains(id)),
            "板载宏清理后读回不一致，请刷新"
        );
        Ok(())
    }

    pub fn install_macro(&self, m: &Macro) -> Result<u16> {
        let (program, name) = compile(m)?;
        let ids = self.macro_ids()?;
        // 同一宏的不同版本使用不同编号，已有槽位中的宏不可被覆盖。
        let seed = program
            .iter()
            .fold(m.id, |h, &v| h.wrapping_mul(16777619) ^ u32::from(v));
        let (limit, free) = self.macro_storage()?;
        ensure!(limit != 0, "设备未提供可用的板载宏编号");
        let mut id = (seed % u32::from(limit) + 1) as u16;
        let initial = id;
        while ids.contains(&id) {
            if self.macro_header(id)? == name[..20] && self.matches_macro(id, &program)? {
                return Ok(id);
            }
            id = id % limit + 1;
            ensure!(id != initial, "板载宏编号已用完");
        }
        let required = (program.len() + 256).next_multiple_of(256);
        ensure!(free as usize >= required, "板载宏可用空间不足");
        let mut args = [0; 6];
        args[..2].copy_from_slice(&id.to_be_bytes());
        args[2..].copy_from_slice(&(program.len() as u32).to_be_bytes());
        self.0.write(6, 8, &args)?;
        let result = (|| -> Result<()> {
            for (i, part) in name.chunks(64).enumerate() {
                let mut data = vec![];
                data.extend(id.to_be_bytes());
                data.extend(((i * 64) as u16).to_be_bytes());
                data.extend((name.len() as u16).to_be_bytes());
                data.extend(part);
                self.0.write(6, 12, &data)?;
            }
            for (i, part) in program.chunks(CHUNK).enumerate() {
                let mut data = chunk(id, i * CHUNK, part.len());
                data[7..].copy_from_slice(part);
                self.0.write(6, 9, &data)?;
            }
            ensure!(
                self.macro_ids()?.contains(&id)
                    && self.macro_header(id)? == name[..20]
                    && self.matches_macro(id, &program)?,
                "板载宏读回与写入不一致"
            );
            Ok(())
        })();
        if let Err(e) = result {
            if self.0.write(6, 3, &id.to_be_bytes()).is_err() {
                bail!("{e:#}，未能清理本次分配的板载宏 #{id}");
            }
            return Err(e);
        }
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use device_core::macros::Playback;
    #[test]
    fn uses_hid_codes_delays_and_mouse_state_masks() {
        let m = Macro {
            id: 7,
            name: "按住组合".into(),
            playback: Playback::Hold,
            sequence: "Ctrl+C 256ms +M1 +M3 -M1 -M3 WheelUp WheelDown".into(),
        };
        let (data, name) = compile(&m).unwrap();
        assert_eq!(
            data,
            [
                1, 224, 1, 6, 17, 20, 2, 6, 2, 224, 18, 1, 0, 8, 1, 8, 5, 8, 4, 8, 0, 10, 1, 10,
                255
            ]
        );
        assert_eq!(name[16..20], 12u32.to_le_bytes());
        assert_eq!(&name[20..32], m.name.as_bytes());
        assert_eq!(chunk(0x1234, 288, 1), [0x12, 0x34, 0, 0, 1, 32, 1, 0]);
        assert_eq!(chunk(4, 0, CHUNK).len(), 79);
    }
}
