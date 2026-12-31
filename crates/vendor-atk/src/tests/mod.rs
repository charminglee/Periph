use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use device_core::keyboard::{Layer, LightZone, MacroMode, MacroStep};
use hidapi::HidError;
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_DEVICE_NOT_CONNECTED};

use super::*;

#[test]
fn path_requires_complete_device_components() {
    assert!(matches_input(r"\\?\HID#VID_373b&PID_12aE&MI_00&Col05#1234"));
    assert!(matches_input(r"HID\VID_373B&PID_12AE"));
    for invalid in [
        "vid_373b&pid_12ae0",
        "vid_373b1&pid_12ae",
        "xvid_373b&pid_12ae",
        "vid_373b&pid_12af",
    ] {
        assert!(!matches_input(invalid));
    }
}

struct Board {
    fields: BTreeMap<u8, Vec<u8>>,
    keymap: [u8; 308],
    defaults: [u8; 308],
    backlight: [u8; 8],
    lighting: [[u8; 7]; 7],
    colors: [u8; 216],
    capacity: u16,
    data: Vec<u8>,
    modes: [[u8; 2]; 8],
    writes: Vec<Vec<u8>>,
    ignore_writes: bool,
    change_slot_after: Option<usize>,
}

impl Board {
    fn exchange(&mut self, packet: &[u8]) -> Result<[u8; 384]> {
        let mut reply: [u8; 384] = packet.try_into()?;
        if matches!(packet[0], 3 | 5 | 7 | 15 | 32) {
            self.writes.push(packet.to_vec());
            if self.ignore_writes {
                return Ok(reply);
            }
        }
        match packet {
            [2, 0x96, 0x53, id, ..] => {
                reply[10] = *id;
                let index = if *id == 0xF0 { 6 } else { usize::from(*id) };
                reply[3..10].copy_from_slice(&self.lighting[index]);
            },
            [3, 0x96, 0x53, ..] => {
                let id = packet[10];
                let index = if id == 0xF0 { 6 } else { usize::from(id) };
                self.lighting[index].copy_from_slice(&packet[3..10]);
            },
            [2, 0x96, 0x4D, index, ..] => reply[4..6].copy_from_slice(&self.modes[usize::from(*index)]),
            [3, 0x96, 0x4D, index, ..] => self.modes[usize::from(*index)].copy_from_slice(&packet[4..6]),
            [cmd @ (2 | 3), 0x96, field @ (13 | 14), 0, 0, 0, offset, count, ..] => {
                let width = if *field == 13 { 2 } else { 5 };
                let start = usize::from(*offset) * width;
                let field = self.fields.get_mut(field).unwrap();
                let len = (usize::from(*count) * width).min(field.len() - start);
                if *cmd == 2 {
                    reply[8..8 + len].copy_from_slice(&field[start..start + len]);
                } else {
                    field[start..start + len].copy_from_slice(&packet[9..9 + len]);
                }
            },
            [2, 0x96, index, ..] => {
                if *index == 0x23 && self.change_slot_after == Some(self.writes.len()) {
                    self.fields.insert(0x23, vec![2]);
                }
                let field = &self.fields[index];
                reply[3..3 + field.len()].copy_from_slice(field);
            },
            [3, 0x96, 0x12, ..] => {},
            [3, 0x96, index, ..] => {
                let field = self.fields.get_mut(index).unwrap();
                let count = if *index == 0x11 { 5 } else { field.len() };
                field[..count].copy_from_slice(&packet[3..3 + count]);
            },
            [5, layer, row, col, ..] => {
                let offset = (usize::from(*layer) * 75 + usize::from(*row) * 15 + usize::from(*col)) * 2;
                self.keymap[offset..offset + 2].copy_from_slice(&packet[4..6]);
            },
            [7, 0x41, ..] => self.backlight.copy_from_slice(&packet[2..10]),
            [8, 0x41, ..] => reply[2..10].copy_from_slice(&self.backlight),
            [13, ..] => reply[1..3].copy_from_slice(&self.capacity.to_be_bytes()),
            [id @ (14 | 15 | 18 | 30), hi, lo, len, ..] => {
                let offset = usize::from(u16::from_be_bytes([*hi, *lo]));
                let n = usize::from(*len);
                let range = offset..offset + n;
                match id {
                    14 => reply[4..4 + n].copy_from_slice(&self.data[range]),
                    15 => self.data[range].copy_from_slice(&packet[4..4 + n]),
                    18 => reply[4..4 + n].copy_from_slice(&self.keymap[range]),
                    _ => reply[4..4 + n].copy_from_slice(&self.defaults[range]),
                }
            },
            [32, 0, 0, 0, 72, ..] => self.colors.copy_from_slice(&packet[5..221]),
            [33, 0, 0, 0, 72, ..] => reply[5..221].copy_from_slice(&self.colors),
            _ => panic!("未预期的命令 {:02X?}", &packet[..12]),
        }
        Ok(reply)
    }
}

fn replay() -> (Keyboard, Rc<RefCell<Board>>) {
    let mut keymap = [0; 308];
    keymap[140..142].copy_from_slice(&[0x52, 33]);
    keymap[148..152].copy_from_slice(&[0, 79, 0x7E, 64]);
    let mut travel = 1500u16.to_be_bytes().repeat(75);
    travel[82..84].fill(0xEF);
    let mut rt = [0, 1, 244, 1, 244].repeat(75);
    rt[205..210].fill(0xCD);
    let board = Rc::new(RefCell::new(Board {
        fields: BTreeMap::from([
            (0x11, vec![1, 1, 0, 0, 1, 1]),
            (0x1D, vec![0]),
            (0x25, vec![0]),
            (0x23, vec![0]),
            (0x46, vec![3]),
            (0x26, vec![0]),
            (0x24, vec![12, 128, 0, 100, 0, 5, 12, 128, 0, 10, 0, 5]),
            (0x0B, vec![0, 160, 0, 160]),
            (0x0D, travel),
            (0x0E, rt),
        ]),
        keymap,
        defaults: keymap,
        backlight: [2, 0, 128, 255, 255, 255, 50, 0],
        lighting: [[3, 0, 50, 50, 255, 255, 255]; 7],
        colors: std::array::from_fn(|i| i as u8),
        capacity: 1810,
        data: vec![0; 1820],
        modes: [[1, 1]; 8],
        writes: vec![],
        ignore_writes: false,
        change_slot_after: None,
    }));
    let io = board.clone();
    let keyboard = Keyboard {
        transport:      Transport::Replay(Box::new(move |request| io.borrow_mut().exchange(request))),
        firmware:       "2.12".into(),
        slave_firmware: ["1.20".into(), "1.20".into()],
    };
    (keyboard, board)
}

fn state(k: &Keyboard) -> Result<KeyboardState> {
    Ok(KeyboardState {
        active_slot: k.active_slot()?,
        params:      k.params()?,
        actuation:   k.actuation()?,
        lighting:    k.lighting()?,
        base:        k.keymap(Layer::Base)?,
        function:    k.keymap(Layer::Fn)?,
        macros:      k.macros()?,
    })
}

#[test]
fn params_preserve_other_feature_bits_and_change_only_requested_values() -> Result<()> {
    let (k, b) = replay();
    let old = state(&k)?;
    k.apply(&old, &KeyboardCommand::SetParams(old.params))?;
    assert!(b.borrow().writes.is_empty());
    let desired = Params {
        win_lock: true,
        anti_mistouch: true,
        ai_match: false,
        nkro: Rollover::AllKeys,
        sleep_minutes: Some(30),
        polling_hz: 4000,
        ..old.params
    };
    k.apply(&old, &KeyboardCommand::SetParams(desired))?;
    assert_eq!(k.params()?, desired);
    assert_eq!(b.borrow().fields[&0x11], [1, 1, 0, 1, 2, 1]);
    assert_eq!(b.borrow().fields[&0x25], [1]);
    assert_eq!(b.borrow().fields[&0x46], [1]);
    let before = b.borrow().writes.len();
    assert!(k.apply(&old, &KeyboardCommand::SetParams(old.params)).is_err());
    assert_eq!(b.borrow().writes.len(), before);
    k.apply(&state(&k)?, &KeyboardCommand::SelectSlot(4))?;
    assert_eq!(k.active_slot()?, 4);
    assert!(k.apply(&old, &KeyboardCommand::SelectSlot(2)).is_err());
    assert_eq!(k.active_slot()?, 4);
    Ok(())
}

#[test]
fn restart_targets_require_the_requested_slot_and_all_writable_parameters() -> Result<()> {
    let old = state(&replay().0)?;
    let mut desired = old.params;
    desired.win_lock = !desired.win_lock;
    assert!(RestartTarget::for_command(&old, &KeyboardCommand::SelectSlot(1)).is_none());
    assert!(RestartTarget::for_command(&old, &KeyboardCommand::SetParams(desired)).is_none());
    desired.polling_hz = 4000;
    let target = RestartTarget::for_command(&old, &KeyboardCommand::SetParams(desired)).unwrap();
    let mut actual = old;
    actual.params.polling_hz = 4000;
    assert!(target.verify(&actual).is_err());
    actual.params.win_lock = desired.win_lock;
    actual.params.nkro_active = !desired.nkro_active;
    target.verify(&actual)?;
    actual.active_slot = 2;
    assert!(target.verify(&actual).is_err());
    Ok(())
}

#[test]
fn only_disconnects_during_restart_writes_or_their_readback_are_recoverable() -> Result<()> {
    let old = state(&replay().0)?;
    let slot = KeyboardCommand::SelectSlot(4);
    let rate = KeyboardCommand::SetParams(Params {
        polling_hz: 4000,
        ..old.params
    });
    let batch = KeyboardCommand::SetParams(Params {
        win_lock: true,
        polling_hz: 4000,
        ..old.params
    });
    let lock = KeyboardCommand::SetParams(Params {
        win_lock: true,
        ..old.params
    });
    for (command, packet, writes, code, interrupted) in [
        (&slot, [3, 0x96, 0x23], 1, ERROR_DEVICE_NOT_CONNECTED, true),
        (&slot, [2, 0x96, 0x23], 1, ERROR_DEVICE_NOT_CONNECTED, true),
        (&rate, [3, 0x96, 0x46], 1, ERROR_DEVICE_NOT_CONNECTED, true),
        (&rate, [2, 0x96, 0x46], 1, ERROR_DEVICE_NOT_CONNECTED, true),
        (&rate, [2, 0x96, 0x23], 1, ERROR_DEVICE_NOT_CONNECTED, true),
        (&slot, [2, 0x96, 0x23], 0, ERROR_DEVICE_NOT_CONNECTED, false),
        (&rate, [2, 0x96, 0x46], 0, ERROR_DEVICE_NOT_CONNECTED, false),
        (&batch, [3, 0x96, 0x11], 1, ERROR_DEVICE_NOT_CONNECTED, false),
        (&batch, [2, 0x96, 0x23], 1, ERROR_DEVICE_NOT_CONNECTED, false),
        (&lock, [2, 0x96, 0x46], 1, ERROR_DEVICE_NOT_CONNECTED, false),
        (&lock, [2, 0x96, 0x23], 1, ERROR_DEVICE_NOT_CONNECTED, false),
        (&rate, [3, 0x96, 0x46], 1, ERROR_ACCESS_DENIED, false),
    ] {
        let (mut k, b) = replay();
        let board = b.clone();
        k.transport = Transport::Replay(Box::new(move |request| {
            let mut board = board.borrow_mut();
            let reply = board.exchange(request)?;
            if board.writes.len() == writes && request.starts_with(&packet) {
                return Err(HidError::from(std::io::Error::from_raw_os_error(code as i32)).into());
            }
            Ok(reply)
        }));
        let error = k.apply(&old, command).unwrap_err();
        assert!(error.is::<HidError>());
        assert_eq!(error.is::<WriteInterrupted>(), interrupted, "{command:?} {packet:02X?}");
        assert_eq!(b.borrow().writes.len(), writes);
    }
    Ok(())
}

#[test]
fn stale_slot_mid_batch_and_unapplied_writes_are_reported() -> Result<()> {
    let (k, b) = replay();
    let old = state(&k)?;
    b.borrow_mut().ignore_writes = true;
    let error = k.apply(&old, &KeyboardCommand::SelectSlot(4)).unwrap_err();
    assert!(!error.is::<WriteInterrupted>());
    let mut light = old.lighting.logo.clone();
    light.brightness_percent = 77;
    let command = KeyboardCommand::SetLight {
        zone: LightZone::AllAmbient,
        light,
    };
    assert!(k.apply(&old, &command).is_err());
    b.borrow_mut().writes.clear();
    b.borrow_mut().ignore_writes = false;
    b.borrow_mut().change_slot_after = Some(2);
    assert!(k.apply(&old, &command).is_err());
    assert_eq!(b.borrow().writes.len(), 2);
    Ok(())
}

#[test]
fn lights_keep_raw_speed_and_all_untouched_leds() -> Result<()> {
    let (k, b) = replay();
    let old = state(&k)?;
    let mut light = old.lighting.backlight.clone();
    light.rgb = [255, 79, 0];
    k.apply(
        &old,
        &KeyboardCommand::SetLight {
            zone:  LightZone::Backlight,
            light: light.clone(),
        },
    )?;
    assert_eq!(b.borrow().backlight, [2, 0, 128, 255, 79, 0, 50, 0]);
    light.speed_raw = 129;
    k.apply(
        &state(&k)?,
        &KeyboardCommand::SetLight {
            zone:  LightZone::Backlight,
            light: light.clone(),
        },
    )?;
    assert_eq!(b.borrow().backlight[2], 129);
    light.speed_percent = 50;
    k.apply(
        &state(&k)?,
        &KeyboardCommand::SetLight {
            zone:  LightZone::Backlight,
            light: light.clone(),
        },
    )?;
    assert_eq!(b.borrow().backlight[2], 127);
    k.apply(
        &state(&k)?,
        &KeyboardCommand::SetLight {
            zone:  LightZone::Logo,
            light: light.clone(),
        },
    )?;
    k.apply(
        &state(&k)?,
        &KeyboardCommand::SetLight {
            zone:  LightZone::Ambient(5),
            light: light.clone(),
        },
    )?;
    assert_eq!(b.borrow().lighting[5], b.borrow().lighting[6]);
    k.apply(
        &state(&k)?,
        &KeyboardCommand::SetLight {
            zone: LightZone::AllAmbient,
            light,
        },
    )?;
    assert!(
        b.borrow()
            .lighting
            .iter()
            .all(|item| item == &[2, 0, 50, 50, 255, 79, 0])
    );
    let mut colors = b.borrow().colors;
    colors[183..198].copy_from_slice(&[255, 79, 0].repeat(5));
    k.apply(
        &state(&k)?,
        &KeyboardCommand::SetCustomKeyColors(BTreeMap::from([("SPACE".into(), [255, 79, 0])])),
    )?;
    assert_eq!(b.borrow().colors, colors);
    assert_eq!(&b.borrow().writes.last().unwrap()[..3], &[3, 0x96, 0x12]);
    Ok(())
}

#[test]
fn ambient_color_accepts_firmware_rounding_but_stale_snapshots_still_block_writes() -> Result<()> {
    let (mut k, b) = replay();
    let board = b.clone();
    k.transport = Transport::Replay(Box::new(move |packet| {
        let mut board = board.borrow_mut();
        let reply = board.exchange(packet)?;
        if let [3, 0x96, 0x53, _, _, _, _, r, g, b, id, ..] = *packet {
            let actual = match [r, g, b] {
                [255, 79, 0] => [255, 78, 0],
                [53, 214, 160] => [53, 214, 159],
                _ => unreachable!(),
            };
            board.lighting[usize::from(id)][4..].copy_from_slice(&actual);
        }
        Ok(reply)
    }));
    for (rgb, actual) in [([255, 79, 0], [255, 78, 0]), ([53, 214, 160], [53, 214, 159])] {
        let old = state(&k)?;
        let mut light = old.lighting.ambient["BR"].clone();
        light.rgb = rgb;
        k.apply(
            &old,
            &KeyboardCommand::SetLight {
                zone: LightZone::AllAmbient,
                light,
            },
        )?;
        assert!(k.lighting()?.ambient.values().all(|zone| zone.rgb == actual));
    }
    assert_eq!(b.borrow().writes.len(), 12);
    let mut stale = state(&k)?;
    stale.lighting.ambient.get_mut("BR").unwrap().rgb[2] += 1;
    let command = KeyboardCommand::SetLight {
        zone:  LightZone::Logo,
        light: stale.lighting.logo.clone(),
    };
    assert!(k.apply(&stale, &command).unwrap_err().to_string().contains("已变更"));
    assert_eq!(b.borrow().writes.len(), 12);
    Ok(())
}

#[test]
fn light_readback_reports_signed_channel_and_parameter_differences() -> Result<()> {
    let (k, b) = replay();
    b.borrow_mut().ignore_writes = true;
    b.borrow_mut().lighting[4] = [3, 0, 50, 50, 255, 78, 0];
    let old = state(&k)?;
    let mut light = old.lighting.ambient["TL"].clone();
    let check = |light: &lighting::Light| {
        let command = KeyboardCommand::SetLight {
            zone:  LightZone::Ambient(4),
            light: light.clone(),
        };
        k.apply(&old, &command)
    };
    light.rgb = [254, 79, 1];
    check(&light)?;
    light.rgb = [0, 80, 255];
    let error = check(&light).unwrap_err().to_string();
    for part in ["环绕灯 TL", "#0050FF", "#FF4E00", "R+255 G-2 B-255"] {
        assert!(error.contains(part), "{error}");
    }
    light.rgb = [255, 80, 0];
    assert!(check(&light).unwrap_err().to_string().contains("G-2"));
    light.rgb = [255, 79, 0];
    light.brightness_percent = 49;
    let error = check(&light).unwrap_err().to_string();
    assert!(
        error.contains("亮度") && error.contains("期望 49，实际 50（差 +1）"),
        "{error}"
    );
    light.brightness_percent = 50;
    light.speed_percent = 51;
    assert!(check(&light).unwrap_err().to_string().contains("速度原值"));
    light.speed_percent = 50;
    light.mode = 2;
    assert!(check(&light).unwrap_err().to_string().contains("模式"));
    light.mode = 3;
    light.colorful = true;
    let error = check(&light).unwrap_err().to_string();
    assert!(error.contains("全彩开关") && error.contains("差 -1"), "{error}");
    Ok(())
}

#[test]
fn custom_light_readback_checks_each_spacebar_led_and_identifies_the_failed_one() -> Result<()> {
    let (k, b) = replay();
    b.borrow_mut().ignore_writes = true;
    b.borrow_mut().colors[183..198].copy_from_slice(&[1, 99, 254].repeat(5));
    let command = KeyboardCommand::SetCustomKeyColors(BTreeMap::from([("SPACE".into(), [0, 100, 255])]));
    k.apply(&state(&k)?, &command)?;
    b.borrow_mut().colors[195] = 2;
    let error = k.apply(&state(&k)?, &command).unwrap_err().to_string();
    assert!(
        error.contains("SPACE 第 5 颗灯") && error.contains("R+2 G-1 B-1"),
        "{error}"
    );
    Ok(())
}

#[test]
fn actuation_writes_keep_holes_and_correct_flash_flags() -> Result<()> {
    let (k, b) = replay();
    let old = state(&k)?;
    let mut desired = old.actuation.clone();
    desired.top_deadzone_um = 200;
    let key = desired.keys.get_mut("RIGHT").unwrap();
    key.travel_um = 3010;
    key.rt = true;
    key.up_um = 10;
    key.down_um = 150;
    k.apply(&old, &KeyboardCommand::SetActuation(desired.clone()))?;
    assert_eq!(k.actuation()?, desired);
    {
        let board = b.borrow();
        assert_eq!(board.writes.len(), 7 + 19 + 1);
        assert_eq!(&board.writes[0][..9], &[3, 0x96, 13, 0, 0, 0, 0, 11, 1]);
        assert_eq!(&board.writes[6][6..9], &[66, 11, 2]);
        assert_eq!(&board.writes[7][6..9], &[0, 4, 1]);
        assert_eq!(&board.writes[25][6..9], &[72, 4, 2]);
        assert_eq!(&board.writes[25][19..24], &[1, 0, 10, 0, 150]);
        assert_eq!(&board.fields[&13][82..84], &[0xEF; 2]);
        assert_eq!(&board.fields[&14][205..210], &[0xCD; 5]);
    }
    k.apply(&state(&k)?, &KeyboardCommand::ResetActuation)?;
    assert_eq!(k.actuation()?, old.actuation);
    Ok(())
}

#[test]
fn keymap_touches_only_real_keys_in_the_selected_layer() -> Result<()> {
    let (k, b) = replay();
    let old = state(&k)?;
    let bind = |layer, key: &str, raw| KeyboardCommand::SetKeyBinding {
        layer,
        key: key.into(),
        raw,
    };
    for raw in [[0x7E, 64], [0x77, 7], [0xFA, 1]] {
        assert!(k.apply(&old, &bind(Layer::Base, "RIGHT", raw)).is_err());
    }
    assert!(k.apply(&old, &bind(Layer::Base, "FN", [0, 0])).is_err());
    assert!(b.borrow().writes.is_empty());
    k.apply(&old, &bind(Layer::Base, "RIGHT", [0, 4]))?;
    k.apply(&state(&k)?, &bind(Layer::Fn, "ESC", [0, 1]))?;
    assert_eq!(&b.borrow().keymap[148..152], &[0, 4, 0, 1]);
    k.apply(&state(&k)?, &KeyboardCommand::ResetKeymapLayer(Layer::Fn))?;
    assert_eq!(&b.borrow().keymap[148..152], &[0, 4, 0x7E, 64]);
    k.apply(
        &state(&k)?,
        &KeyboardCommand::ResetKeyBinding {
            layer: Layer::Base,
            key:   "RIGHT".into(),
        },
    )?;
    assert_eq!(b.borrow().keymap, b.borrow().defaults);
    assert_eq!(b.borrow().writes.len(), 4);
    Ok(())
}

#[test]
fn macros_preserve_unknown_neighbors_and_respect_total_capacity() -> Result<()> {
    let (k, b) = replay();
    b.borrow_mut().data[1..5].copy_from_slice(&[0xFF, 0xEF, 1, 2]);
    let old = state(&k)?;
    let save = |slot, sequence: &str, mode| KeyboardCommand::SaveMacro {
        slot,
        sequence: sequence.into(),
        count: 7,
        mode,
        name: "M".into(),
    };
    let mode = MacroMode::FinishRoundOnNextPress;
    assert!(k.apply(&old, &save(2, "A", mode)).is_err());
    b.borrow_mut().capacity = 39;
    assert!(k.apply(&old, &save(1, "Ctrl+A", mode)).is_err());
    b.borrow_mut().capacity = 40;
    assert!(b.borrow().writes.is_empty());
    k.apply(&old, &save(1, "Ctrl+A", mode))?;
    assert_eq!(b.borrow().writes.len(), 3);
    assert_eq!(&b.borrow().writes[1][..4], &[15, 0, 28, 12]);
    assert_eq!(b.borrow().modes[0], [4, 7]);
    let updated = state(&k)?;
    assert_eq!(updated.macros[0].steps, macros::parse_sequence("Ctrl+A")?);
    assert_eq!(updated.macros[1].steps, [MacroStep::Raw(vec![0xFF, 0xEF, 1, 2])]);
    for (i, mode) in [
        MacroMode::StopOnRelease,
        MacroMode::FinishRoundOnRelease,
        MacroMode::StopOnNextPress,
        MacroMode::FinishRoundOnNextPress,
        MacroMode::Retrigger,
        MacroMode::NoStop,
    ]
    .into_iter()
    .enumerate()
    {
        k.apply(&state(&k)?, &save(1, "Ctrl+A", mode))?;
        assert_eq!(b.borrow().modes[0], [1 + i as u8, 7]);
    }
    k.apply(&state(&k)?, &save(1, "", mode))?;
    assert_eq!(k.macros()?, old.macros);
    Ok(())
}

#[test]
fn saving_an_empty_slot_rechecks_both_layers_for_new_references() -> Result<()> {
    for offset in [0, 150] {
        let (k, b) = replay();
        let old = state(&k)?;
        b.borrow_mut().keymap[offset..offset + 2].copy_from_slice(&[0x77, 3]);
        let command = KeyboardCommand::SaveMacro {
            slot:     4,
            name:     "组合键".into(),
            mode:     MacroMode::NoStop,
            count:    1,
            sequence: "Ctrl+A".into(),
        };
        assert!(k.apply(&old, &command).unwrap_err().to_string().contains("按键映射"));
        assert!(b.borrow().writes.is_empty());
    }
    Ok(())
}

#[test]
fn malformed_edits_and_unrelated_commands_never_start_writes() -> Result<()> {
    let (k, b) = replay();
    let old = state(&k)?;
    let mut commands = vec![
        KeyboardCommand::Refresh,
        KeyboardCommand::SetDisplayOff(true),
        KeyboardCommand::SelectSlot(0),
        KeyboardCommand::SelectSlot(5),
        KeyboardCommand::SetParams(Params {
            win_lock: true,
            polling_hz: 500,
            ..old.params
        }),
        KeyboardCommand::SetParams(Params {
            sleep_minutes: Some(0),
            ..old.params
        }),
        KeyboardCommand::SetCustomKeyColors(BTreeMap::from([("missing".into(), [1, 2, 3])])),
        KeyboardCommand::SetLight {
            zone:  LightZone::Ambient(6),
            light: old.lighting.logo.clone(),
        },
    ];
    for data in [100, 1651, 3045, 65535] {
        let mut desired = old.actuation.clone();
        desired.keys.get_mut("W").unwrap().travel_um = data;
        commands.push(KeyboardCommand::SetActuation(desired));
    }
    for edit in &commands {
        assert!(k.apply(&old, edit).is_err(), "{edit:?}");
    }
    assert!(k.commit(1, &[vec![3, 0x96, 0x23, 2], vec![3, 0x96, 0x08]]).is_err());
    assert!(b.borrow().writes.is_empty());
    Ok(())
}

#[test]
fn interrupted_layer_reset_installs_the_new_fn_first() -> Result<()> {
    let (k, b) = replay();
    b.borrow_mut().keymap[140..142].copy_from_slice(&[0, 4]);
    b.borrow_mut().keymap[0..2].copy_from_slice(&[0x52, 33]);
    b.borrow_mut().change_slot_after = Some(1);
    assert!(
        k.apply(&state(&k)?, &KeyboardCommand::ResetKeymapLayer(Layer::Base))
            .is_err()
    );
    assert_eq!(&b.borrow().writes[0][..6], &[5, 0, 4, 10, 0x52, 33]);
    assert_eq!(&b.borrow().keymap[..2], &[0x52, 33]);
    Ok(())
}

#[test]
fn slot_checks_do_not_interrupt_flash_transfers() -> Result<()> {
    let (k, b) = replay();
    let mut edit = state(&k)?;
    edit.actuation.keys.get_mut("W").unwrap().travel_um = 1300;
    b.borrow_mut().change_slot_after = Some(1);
    k.apply(&state(&k)?, &KeyboardCommand::SetActuation(edit.actuation))?;
    assert_eq!(b.borrow().writes.len(), 7);
    Ok(())
}
