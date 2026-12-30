use std::fmt;

use anyhow::{Context, Result, bail, ensure};
use device_core::{
    Dpi,
    buttons::{Action, Bindings, Board, Button},
    macros::{Playback, Shortcut},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

use crate::Mouse;

#[derive(Debug)]
pub struct HeldButton(Button);

impl fmt::Display for HeldButton {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "请先松开{}对应的按键再切换映射", self.0.label())
    }
}

impl std::error::Error for HeldButton {}

const MODIFIER_KEYS: [VIRTUAL_KEY; 8] = [
    VK_LCONTROL,
    VK_LSHIFT,
    VK_LMENU,
    VK_LWIN,
    VK_RCONTROL,
    VK_RSHIFT,
    VK_RMENU,
    VK_RWIN,
];

pub fn virtual_key(usage: u8) -> VIRTUAL_KEY {
    match usage {
        4..=29 => VK_A + u16::from(usage - 4),
        30..=38 => VK_1 + u16::from(usage - 30),
        39 => VK_0,
        40 => VK_RETURN,
        41 => VK_ESCAPE,
        42 => VK_BACK,
        43 => VK_TAB,
        44 => VK_SPACE,
        45 => VK_OEM_MINUS,
        46 => VK_OEM_PLUS,
        47 => VK_OEM_4,
        48 => VK_OEM_6,
        49 | 50 => VK_OEM_5,
        51 => VK_OEM_1,
        52 => VK_OEM_7,
        53 => VK_OEM_3,
        54 => VK_OEM_COMMA,
        55 => VK_OEM_PERIOD,
        56 => VK_OEM_2,
        57 => VK_CAPITAL,
        58..=69 => VK_F1 + u16::from(usage - 58),
        70 => VK_SNAPSHOT,
        71 => VK_SCROLL,
        72 => VK_PAUSE,
        73 => VK_INSERT,
        74 => VK_HOME,
        75 => VK_PRIOR,
        76 => VK_DELETE,
        77 => VK_END,
        78 => VK_NEXT,
        79 => VK_RIGHT,
        80 => VK_LEFT,
        81 => VK_DOWN,
        82 => VK_UP,
        83 => VK_NUMLOCK,
        84 => VK_DIVIDE,
        85 => VK_MULTIPLY,
        86 => VK_SUBTRACT,
        87 => VK_ADD,
        88 => VK_RETURN,
        89..=97 => VK_NUMPAD1 + u16::from(usage - 89),
        98 => VK_NUMPAD0,
        99 => VK_DECIMAL,
        100 => VK_OEM_102,
        101 => VK_APPS,
        103 => VK_OEM_NEC_EQUAL,
        104..=115 => VK_F13 + u16::from(usage - 104),
        0xE0..=0xE7 => MODIFIER_KEYS[usize::from(usage - 0xE0)],
        _ => 0,
    }
}

fn held(action: Action, down: impl Fn(VIRTUAL_KEY) -> bool) -> bool {
    match action {
        Action::Mouse(Button::Left) => down(VK_LBUTTON),
        Action::Mouse(Button::Right) => down(VK_RBUTTON),
        Action::Mouse(Button::Middle) => down(VK_MBUTTON),
        Action::Mouse(Button::Back) => down(VK_XBUTTON1),
        Action::Mouse(Button::Forward) => down(VK_XBUTTON2),
        Action::Keyboard(shortcut) => {
            let key = virtual_key(shortcut.key);
            (key != 0 && down(key))
                || MODIFIER_KEYS
                    .iter()
                    .enumerate()
                    .any(|(i, &vk)| shortcut.modifiers & (1 << i) != 0 && down(vk))
        },
        Action::VolumeUp => down(VK_VOLUME_UP),
        Action::VolumeDown => down(VK_VOLUME_DOWN),
        Action::Mute => down(VK_VOLUME_MUTE),
        Action::PlayPause => down(VK_MEDIA_PLAY_PAUSE),
        Action::Previous => down(VK_MEDIA_PREV_TRACK),
        Action::Next => down(VK_MEDIA_NEXT_TRACK),
        _ => false,
    }
}

fn key_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
}

pub fn check_released(current: &Bindings, target: &Bindings) -> Result<()> {

    if target
        .iter()
        .any(|(button, action)| current.get(button) != Some(action))
    {

        check_outputs(current, target, key_down)?;
    }

    Ok(())
}

fn check_outputs(current: &Bindings, target: &Bindings, down: impl Fn(VIRTUAL_KEY) -> bool) -> Result<()> {

    // 切换期间，未改绑的按键和已写入的新映射也可能被按下。
    for (&button, &action) in current.iter().chain(target) {

        ensure!(!held(action, &down), HeldButton(button));
    }
    Ok(())
}

type Report = [u8; 10];
// 驱动模式会屏蔽板载按键。普通模式下用接收器 MI_01 的 Consumer Control 报告传递切换信号。
const PROFILE_USAGE: u16 = 0x03ff;
// 物理切槽可能早于后台轮询，触发信号中同时携带槽位和按键。
const MACRO_USAGE_BASE: u16 = 0x0380;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalKey {
    Profile,
    Macro(u8, Button),
    Released,
}

fn local_key(usage: u16) -> Option<LocalKey> {
    match usage {
        PROFILE_USAGE => Some(LocalKey::Profile),
        0 => Some(LocalKey::Released),
        0x0390..=0x03EF => {
            let slot = ((usage - MACRO_USAGE_BASE) >> 4) as u8;
            let button = *Button::ALL.get(usize::from(usage & 0xF))?;
            (button != Button::Left).then_some(LocalKey::Macro(slot, button))
        },
        _ => None,
    }
}

fn input(button: Button) -> u8 {
    use Button::*;
    match button {
        Left => 1,
        Right => 2,
        Middle => 3,
        Back => 4,
        Forward => 5,
        WheelUp => 9,
        WheelDown => 10,
        Profile => 14,
        Clutch => 15,
        TiltLeft => 52,
        TiltRight => 53,
        Dpi => 96,
        ScrollMode => 106,
    }
}

fn output(button: Button) -> u8 {
    match button {
        Button::TiltLeft => 104,
        Button::TiltRight => 105,
        _ => input(button),
    }
}

fn encode(slot: u8, button: Button, action: Action) -> Result<Report> {
    use Action::*;
    action.validate(button)?;
    let mut data = [slot, input(button), 0, 0, 0, 0, 0, 0, 0, 0];
    let code = match action {
        Disabled => [0; 7],
        Mouse(b) => [1, 1, output(b), 0, 0, 0, 0],
        Keyboard(k) if k.key == 0 && k.modifiers.is_power_of_two() => {
            [2, 2, 0, 0xe0 + k.modifiers.trailing_zeros() as u8, 0, 0, 0]
        }
        Keyboard(k) => [2, 2, k.modifiers, k.key, 0, 0, 0],
        RepeatTilt(b, ms) => {
            let [hi, lo] = ms.to_be_bytes();
            [14, 3, output(b), hi, lo, 0, 0]
        }
        DoubleClick => [11, 1, 1, 0, 0, 0, 0],
        DpiUp => [6, 1, 1, 0, 0, 0, 0],
        DpiDown => [6, 1, 2, 0, 0, 0, 0],
        CycleDpi => [6, 1, 6, 0, 0, 0, 0],
        CycleDpiBack => [6, 1, 7, 0, 0, 0, 0],
        Clutch(dpi) => {
            let [a, b] = dpi.x.to_be_bytes();
            let [c, d] = dpi.y.to_be_bytes();
            [6, 5, 5, a, b, c, d]
        }
        ScrollMode => [18, 1, 1, 0, 0, 0, 0],
        CycleProfile => [7, 1, 4, 0, 0, 0, 0],
        CycleLocalBack => {
            let [hi, lo] = PROFILE_USAGE.to_be_bytes();
            [10, 2, hi, lo, 0, 0, 0]
        },
        MacroTrigger => {
            ensure!((1..=6).contains(&slot), "板载配置编号无效");
            let [hi, lo] = (MACRO_USAGE_BASE + (u16::from(slot) << 4) + button as u16).to_be_bytes();
            [10, 2, hi, lo, 0, 0, 0]
        }
        VolumeUp => [10, 2, 0, 0xe9, 0, 0, 0],
        VolumeDown => [10, 2, 0, 0xea, 0, 0, 0],
        Mute => [10, 2, 0, 0xe2, 0, 0, 0],
        PlayPause => [10, 2, 0, 0xcd, 0, 0, 0],
        Previous => [10, 2, 0, 0xb6, 0, 0, 0],
        Next => [10, 2, 0, 0xb5, 0, 0, 0],
        OnboardMacro(id, playback) => {
            let [hi, lo] = id.to_be_bytes();
            match playback {
                Playback::Once => [3, 3, hi, lo, 1, 0, 0],
                Playback::Repeat(n) => [3, 3, hi, lo, n, 0, 0],
                Playback::Hold => [4, 2, hi, lo, 0, 0, 0],
                Playback::Toggle => [5, 2, hi, lo, 0, 0, 0],
            }
        }
        Macro(_) | Unknown => bail!("需要先准备板载宏或选择支持的功能"),
    };
    data[3..].copy_from_slice(&code);
    Ok(data)
}

fn decode(data: &Report) -> Action {
    use Action::*;
    let [_, _, _, id, len, a, b, c, d, e] = *data;
    let action = match (id, len, a) {
        (0, 0, _) => Disabled,
        (1, 1, 1 | 2 | 3 | 4 | 5 | 9 | 10 | 104 | 105) => Button::ALL
            .into_iter()
            .find(|&key| output(key) == a)
            .map_or(Unknown, Mouse),
        (14, 3, 104 | 105) => RepeatTilt(
            if a == 104 {
                Button::TiltLeft
            } else {
                Button::TiltRight
            },
            u16::from_be_bytes([b, c]),
        ),
        (2, 2, 0) if (0xe0..=0xe7).contains(&b) => Keyboard(Shortcut {
            modifiers: 1 << (b - 0xe0),
            key: 0,
        }),
        (2, 2, _) => Keyboard(Shortcut {
            modifiers: a,
            key: b,
        }),
        (11, 1, 1) => DoubleClick,
        (6, 1, 1) => DpiUp,
        (6, 1, 2) => DpiDown,
        (6, 1, 6) => CycleDpi,
        (6, 1, 7) => CycleDpiBack,
        (6, 5, 5) => Clutch(Dpi {
            x: u16::from_be_bytes([b, c]),
            y: u16::from_be_bytes([d, e]),
        }),
        (18, 1, 1) => ScrollMode,
        (7, 1, 4) => CycleProfile,
        (17, 1, 84) if data[1] == input(Button::ScrollMode) => return CycleLocalBack,
        (10, 2, _)
            if data[1] == input(Button::ScrollMode)
                && u16::from_be_bytes([a, b]) == PROFILE_USAGE =>
        {
            return CycleLocalBack;
        }
        (10, 2, _)
            if matches!(local_key(u16::from_be_bytes([a, b])), Some(LocalKey::Macro(slot, button))
                if slot == data[0] && input(button) == data[1]) =>
        {
            MacroTrigger
        },
        (10, 2, 0) => match b {
            0xe9 => VolumeUp,
            0xea => VolumeDown,
            0xe2 => Mute,
            0xcd => PlayPause,
            0xb6 => Previous,
            0xb5 => Next,
            _ => Unknown,
        },
        (3, 3, _) | (4 | 5, 2, _) => OnboardMacro(
            u16::from_be_bytes([a, b]),
            match id {
                4 => Playback::Hold,
                5 => Playback::Toggle,
                _ if c == 1 => Playback::Once,
                _ => Playback::Repeat(c),
            },
        ),
        _ => Unknown,
    };
    if action.validate(Button::Back).is_ok() {
        action
    } else {
        Unknown
    }
}

fn list(data: &[u8]) -> Result<&[u8]> {
    let (&len, data) = data.split_first().context("设备列表为空")?;
    let ids = data.get(..len as usize).context("设备列表长度错误")?;
    ensure!(
        ids.iter().enumerate().all(|(i, id)| !ids[..i].contains(id)),
        "设备编号重复"
    );
    Ok(ids)
}

impl Mouse {
    pub fn ensure_profile_key(&self, slot: u8) -> Result<()> {
        ensure!(self.0.has_keys(), "接收器的功能键接口不可用");
        let button = Button::ScrollMode;
        let raw = self.mapping(slot, button, 0)?;
        ensure!(
            decode(&raw) == Action::CycleLocalBack,
            "滚轮模式键已改变，请刷新"
        );
        if raw[3] == 17 {
            let target = encode(slot, button, Action::CycleLocalBack)?;
            ensure!(self.active_slot()? == slot, "板载槽已切换，请刷新");
            if let Err(e) = self.write_mapping(button, &target) {
                self.write_mapping(button, &raw)
                    .context("恢复滚轮模式键失败")?;
                return Err(e);
            }
        }
        Ok(())
    }

    pub fn local_key(&self) -> Result<Option<LocalKey>> {
        while let Some(usage) = self.0.read_keys()? {
            if let Some(key) = local_key(usage) {
                return Ok(Some(key));
            }
        }
        Ok(None)
    }

    fn mapping(&self, slot: u8, button: Button, layer: u8) -> Result<Report> {
        let mut request = [0; 10];
        request[..3].copy_from_slice(&[slot, input(button), layer]);
        let data: Report = self
            .0
            .read(2, 0x8c, &request)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("按键报文长度错误"))?;
        // 第二层未单独设置时，接收器返回默认功能，层标记为 0。
        ensure!(
            data[..2] == request[..2] && data[2] <= layer && data[4] <= 5,
            "按键应答不匹配"
        );
        Ok(data)
    }

    pub fn bindings(&self, slot: u8) -> Result<Bindings> {
        let data = self.0.read(2, 0x84, &[0; 80])?;
        let ids = list(&data)?;
        let mut bindings = Bindings::new();
        for button in Button::ALL {
            if ids.contains(&input(button)) {
                let raw = self
                    .mapping(slot, button, 0)
                    .with_context(|| format!("读取{}", button.label()))?;
                bindings.insert(button, decode(&raw));
            }
        }
        ensure!(!bindings.is_empty(), "未识别出可用的鼠标按键");
        Ok(bindings)
    }

    pub(super) fn bound_macros(&self) -> Result<Vec<u16>> {
        let data = self.0.read(2, 0x84, &[0; 80])?;
        let inputs = list(&data)?;
        ensure!(
            inputs.len() == Button::ALL.len()
                && Button::ALL.iter().all(|&b| inputs.contains(&input(b))),
            "无法核对所有按键，已取消清理"
        );
        let slots = self.slots()?;
        let mut used = Vec::new();
        for &slot in &slots {
            for button in Button::ALL {
                for layer in [0, 1] {
                    let raw = self.mapping(slot, button, layer)?;
                    if matches!(raw[3], 3..=5) {
                        ensure!(raw[4] >= 2, "无法核对板载宏引用，已取消清理");
                        used.push(u16::from_be_bytes([raw[5], raw[6]]));
                    }
                }
            }
        }
        ensure!(slots == self.slots()?, "板载槽列表已改变，已取消清理");
        Ok(used)
    }

    pub fn board(&self) -> Board {
        let mut board = Board::default();
        let result = (|| -> Result<()> {
            let slot = self.active_slot()?;
            board.active = Some(slot);
            board.slots = self.slots()?;
            for &id in &board.slots {
                if id != 1
                    && let Ok((name, managed)) = self.slot_name(id)
                {
                    board.slot_names.insert(id, name);
                    if managed && (3..=6).contains(&id) {
                        board.managed_slots.push(id);
                    }
                }
            }
            board.macro_space = self.macro_space().ok();
            ensure!(board.slots.contains(&slot), "当前配置不在板载槽列表内");
            board.bindings = self.bindings(slot)?;
            ensure!(
                self.active_slot()? == slot,
                "读取过程中板载配置发生变化，请刷新"
            );
            Ok(())
        })();
        if let Err(e) = result {
            board.bindings.clear();
            board.error = Some(format!("{e:#}"));
        }
        board
    }

    fn write_mapping(&self, button: Button, data: &Report) -> Result<()> {
        ensure!(
            button != Button::Left && data[1] == input(button) && data[2] == 0 && data[4] <= 5,
            "拒绝无效的按键写入"
        );
        let sent = self.0.write(2, 0x0c, data);
        let actual = self.mapping(data[0], button, 0)?;
        let end = 5 + data[4] as usize;
        if actual[..end] != data[..end] {
            sent?;
            bail!("{}映射读回与写入不一致", button.label());
        }
        Ok(())
    }

    pub fn set_bindings(
        &self,
        slot: u8,
        expected: &Bindings,
        bindings: &Bindings,
        receiver_down: impl Fn(VIRTUAL_KEY) -> bool,
        mut interrupted: impl FnMut() -> bool,
    ) -> Result<()> {
        let mut changes = Vec::new();
        for (&button, &action) in bindings {
            let old = expected.get(&button).context("设备没有该按键")?;
            if *old == action {
                continue;
            }
            ensure!(
                !matches!(action, Action::CycleLocalBack | Action::MacroTrigger) || self.0.has_keys(),
                "接收器的功能键接口不可用"
            );
            let new = encode(slot, button, action)?;
            let raw = self.mapping(slot, button, 0)?;
            ensure!(
                *old != Action::Unknown && decode(&raw) == *old,
                "{}已变化或无法识别，请刷新",
                button.label()
            );
            changes.push((button, raw, new));
        }
        let active = slot == self.1.get();

        apply_mappings(
            expected,
            bindings,
            changes,
            |vk| active && (receiver_down(vk) || key_down(vk)),
            || active && interrupted(),
            |button, data| self.write_mapping(button, data),
        )
    }
}

fn apply_mappings(
    current: &Bindings,
    target: &Bindings,
    mut changes: Vec<(Button, Report, Report)>,
    down: impl Fn(VIRTUAL_KEY) -> bool,
    mut interrupted: impl FnMut() -> bool,
    mut write: impl FnMut(Button, &Report) -> Result<()>,
) -> Result<()> {
    // 右击等功能换到另一颗键时，先移走旧映射。互换形成环时保留剩余顺序。
    for i in 0..changes.len() {
        let pending = &mut changes[i..];
        let Some(next) = pending.iter().position(|(button, ..)| {
            let action = target[button];
            !matches!(action, Action::Mouse(_) | Action::Keyboard(_))
                || !pending.iter().any(|(owner, ..)| current[owner] == action)
        }) else {
            break;
        };
        pending[..=next].rotate_right(1);
    }

    let mut attempted = 0;
    for (button, old, new) in &changes {
        let result = (|| -> Result<()> {
            ensure!(!interrupted(), HeldButton(*button));
            check_outputs(current, target, &down)?;
            attempted += 1;
            write(*button, new)?;
            // 在检查和设备确认之间按下了旧功能，需恢复原映射让接收器能发出对应的松开报告。
            ensure!(!held(decode(old), &down), HeldButton(*button));
            Ok(())
        })();
        if let Err(e) = result {
            let mut deferred = false;
            let mut failed = false;
            for (b, old, new) in changes[..attempted].iter().rev() {
                let paused = e.is::<HeldButton>() && interrupted();
                if held(decode(new), &down) || (paused && !held(decode(old), &down)) {
                    // 新映射仍在使用，继续回滚可能让之前的按键也发出同一功能。
                    deferred = true;
                    break;
                } else if write(*b, old).is_err() {
                    failed = true;
                } else if held(decode(new), &down) && !held(decode(old), &down) {
                    // 回写途中才按下新功能，同样保留发出按下报告的映射。
                    deferred = true;
                    failed |= write(*b, new).is_err();
                    break;
                }
            }
            if failed {
                bail!("恢复按键映射失败，请刷新核对。{e:#}");
            }
            if deferred {
                return Err(e.context("检测到按键输入，部分映射暂未还原"));
            }
            return Err(e);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/buttons.rs"]
mod tests;
