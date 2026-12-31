# Periph

离线管理 Windows 上通过 HyperSpeed 2.4 GHz 接收器连接的 Razer Basilisk V3 Pro 35K 幻影白。鼠标匹配 `1532:00D7`，不依赖雷云。命令行另支持通过 USB 只读诊断 ATK VELOTA NOTHING 68 键盘。

## 使用

打开 `release\periph.exe`。移动到其他目录时，将同目录的 `periph-agent.exe` 和 `periph-cli.exe` 一起复制。首次打开会启动托盘后台，关闭窗口后托盘和后台灯效继续运行。单击托盘图标可重新打开窗口，右键菜单可刷新设备、设置登录自启或完全退出。登录自启默认关闭。窗口位置保存在 `%USERPROFILE%\.periph\window.json`。

从旧版升级时，先在旧版托盘关闭登录自启并选择「完全退出」。首次打开 Periph 前，将原有的 `profiles.json` 和 `settings.json` 移至 `%LOCALAPPDATA%\Periph\`，将 `window.json` 移至 `%USERPROFILE%\.periph\`。目标目录已有配置时请先备份。升级后可在新托盘中重新启用登录自启。

托盘后台 `periph-agent.exe` 以当前用户的管理员权限运行，方便切换配置时向管理员权限的游戏补发松开按键事件。手动启动和登录自启都可能触发 Windows 授权提示。取消后后台不会启动，可在窗口中点「刷新」重试。桌面窗口和命令行可保持普通权限。

- **设备概览**　查看电量和充电状态，快捷切换已启用的 DPI 档位、轮询率及本地配置。点击停用的档位会打开「性能」页。点击电量进入「电源」查看更新时间。侧栏底部的设备菜单可设置登录自启。接收器拔出或鼠标无响应时停止写入。重新接入后从鼠标读取当前值。
- **性能**　点击档位卡片只选中要编辑的档位。用「启用」开关停用或恢复该档，至少保留一档启用。调整 DPI 后点「保存」写入所选档位，可独立设置 X、Y 轴。支持 1～5 档及 100～35000 DPI。停用的档位保存在本机。临时 DPI 不修改档位表。轮询率手动选择 125、500 或 1000 Hz。
- **滚轮**　触觉和自由滚动可手动切换。智能滚动与滚动加速各有独立的开关和五级参数。实体 DPI 与滚轮模式键的变化会在鼠标活跃、窗口打开时同步。两个按键的位置见[雷蛇中文手册第 3 页](https://dl.razerzone.com/master-guides/RazerSynapse3/BASILISKV3PRO35K-00000204-zh-CN.pdf#page=3)。
- **灯光**　选择灯效或调整参数后，整只鼠标的灯效会自动更新。总亮度和无线智能调光单独调整。颜色可点选或输入六位十六进制数。潮汐可选固定双色或随机变色，两个模式都能调整方向和速度。
- **电源**　无线休眠为 1～15 分钟。硬件低能耗阈值为 5%～100%，每次 5%。桌面低电量提醒单独设置，填 0 可关闭。支持充满提醒、闲置熄灯和熄屏同步熄灯。

静态和默认速度光谱循环可由设备执行。呼吸、星光、响应、潮汐、波浪、火焰、音频计等灯效由托盘后台驱动。响应效果使用目标鼠标的 Windows 按键按下事件，音频计读取默认播放设备的峰值。完全退出会停止发帧，并尝试恢复本次连接中接管前的设备预设。重连后读取设备当前设置，并重新匹配前台程序。

闲置熄灯填 0 可关闭。熄屏与闲置熄灯同时生效时，两者都解除才恢复。临时熄灯不改硬件亮度，手动关灯优先。偏好存放在 `%LOCALAPPDATA%\Periph\settings.json`，不记录电量历史。

## 按键和宏

在「按键映射」中先选按键，再点功能。鼠标有 13 个输入，左键固定为主点击。支持鼠标动作、键盘键和组合键、媒体控制、DPI、滚轮模式、板载配置循环、宏和禁用。自定义键盘映射时，点击录制框并按下单键或组合键，再点「绑定按键或组合键」写入。录制中按 Esc 可取消。「恢复默认」恢复所选按键的标准功能。改键后会读回当前槽位的映射，并同步到生效中的本地配置。没有生效的本地配置时，可在「配置文件」里保存当前设置。

在「宏」页点击「新建」或打开已有宏的卡片。填写名称、选择播放方式、编辑步骤后，点击右上角的「保存」将宏存到本机。保存成功后自动返回宏库，保存失败时保留编辑内容。在「按键映射」选中要用的按键，点击宏名即可绑定。绑定和切换本地配置时，鼠标只接收按键触发映射，宏步骤留在本机，由托盘后台执行。

支持单次、重复 2～255 次、按住循环和再次按下停止。滚轮向上和向下不能触发按住循环。本地宏一次播放一个，触发另一个宏、改绑按键、切换配置或退出托盘时，会停止播放并松开宏按下的键。

- 手动输入时用空格或换行分开步骤。比如 `Ctrl+C 150ms Ctrl+V`。单个按键或组合键默认按住 20 毫秒。
- 需要自定按下时长时，可以写 `+Ctrl +C 60ms -C -Ctrl`。每次延时为 1～65535 毫秒，展开后最多 1024 步。
- `M1`～`M5` 依次为左、右、中、后退、前进。滚轮用 `WheelUp` 和 `WheelDown`。
- 「追加录制」只采集录制区域内的按键、点击、滚动和间隔。按 Esc、点击停止或切走窗口都会结束录制，并补齐松开动作。录完可以继续编辑。

修改本地宏后，下次触发即使用新版本。要脱离托盘运行，在「配置文件」中选中本地配置，写入已有板载槽或保存到空槽。只有该配置绑定的宏会随配置写入鼠标，多个按键引用同一宏时共用一份。板载副本保留写入时的版本，更新后需重新写入。删除本地宏前需解除本地配置和按键对它的引用，已写入的板载副本会保留。

## 配置文件

1. 点「以当前设置新建」，再点配置名称旁的铅笔图标修改名称。修改按键映射、轮询率、滚轮、灯光和电源设置后，应用成功的改动会自动保存到标有「生效中」的本地配置。DPI 档位数值点「保存」后才写入，临时 DPI 不保存。只选中另一份配置不会改变自动保存的目标。要把当前设置完整写入选中的副本，可点「用当前设置覆盖」。复制配置时不复制程序关联。
2. 选择本地配置并点「切换」，把差异应用到当前鼠标槽位和全局设置，同时记为手动配置。只点击配置名称可以查看和编辑关联。
3. 滚轮后方的两颗小键中，前一颗是滚轮模式键，可绑定「反向循环本地配置」。托盘后台在鼠标普通模式下接收该键，保留连续横滚、Win 和 DPI 循环等板载功能。旧版的反向循环绑定会在该槽位生效时自动更新。每次松开按键切到列表中的上一份，从第一份回到最后一份，并更新手动配置。要连续循环，请在参与切换的每份配置中保留该绑定。底部配置键仍可单独循环板载槽位。
4. 在「前台程序关联」下每行填一个文件名、完整路径或 `re:` 开头的正则表达式，点「保存关联」。所有本地配置的关联在任意板载槽位都生效。托盘连续两次检测到同一前台程序后，自动切换到匹配的配置。未匹配时保持当前配置。留空保存可解除该配置的关联。配置页会跟随生效的配置更新高亮、名称和关联列表，正在编辑的名称和关联会保留。
5. 「鼠标板载配置」可切换已有槽位、写入指定槽位或保存到空槽。写入板载槽包括按键、绑定的宏、DPI 和亮度。只可删除由本应用创建、当前未选中的用户槽。按程序自动切换和后台灯效需要托盘运行。

要让开始菜单使用默认配置，在该配置的关联中加入 `StartMenuExperienceHost.exe` 或它的完整路径。开始菜单显示时优先匹配这条关联，即使前台窗口仍属于游戏。关闭菜单后重新匹配前台程序。

匹配默认忽略大小写，依次尝试完整路径、正则表达式、文件名。多条正则同时匹配时使用列表中靠前的配置。普通路径直接粘贴即可。正则在 Windows 完整路径上搜索，目录分隔符写成 `\\`，字面量句点写成 `\.`。例如 `re:\\Games\\v\d+\\game\.exe$` 可匹配 `D:\Games\v12\game.exe` 和 `D:\Games\v13\game.exe`。需要限制整条路径时用 `^` 和 `$`。

本地配置和宏保存在 `%LOCALAPPDATA%\Periph\profiles.json`。鼠标断开时仍可管理本地宏、改名、复制和编辑程序关联。

本机已验证两个已有槽位的读取、后退键临时改绑及恢复、F13 板载宏的四种播放与清理，以及前台程序匹配。已实测普通模式下滚轮模式键的短按和长按报告，以及新版后台运行时的左右连续横滚、拇指扳机 Win 按下和松开、DPI 循环。板载槽位的创建、切换、覆写、删除和未用宏批量清理已通过模拟设备测试。

## ATK 键盘只读诊断

支持 `373B:12AE`、固件 `2.12` 的 VELOTA NOTHING 68。键盘命令直接访问独立的 USB 控制接口，无需启动托盘或 ATK HUB。建议先断开网页驱动对键盘的连接，避免同时通信。桌面端和托盘仍只管理鼠标。

```powershell
cargo build --release --locked --no-default-features --bin periph-cli
.\build\release\periph-cli.exe list
.\build\release\periph-cli.exe kbd inspect
.\build\release\periph-cli.exe kbd info
.\build\release\periph-cli.exe kbd params get
.\build\release\periph-cli.exe kbd slot list
.\build\release\periph-cli.exe kbd actuation get W
.\build\release\periph-cli.exe kbd light get
.\build\release\periph-cli.exe kbd keymap get base
.\build\release\periph-cli.exe kbd keymap get fn
.\build\release\periph-cli.exe kbd macro list
.\build\release\periph-cli.exe kbd macro get M1
```

`inspect` 只枚举 HID 集合。其余 `kbd` 查询以 JSON 输出，读取前后会核对当前板载槽。槽号从 1 开始，`sleep_minutes` 为 `null` 表示从不休眠。省略 `actuation get` 后的键名可查看全部 68 键，`_um` 表示微米。宏槽可选 M1～M8，步骤中的延时单独计数。详见[只读协议与实机核对记录](docs/atk-nothing68.md)。

## 本机构建和诊断

桌面端通过 `../NyUI/crates/nyui` 引用 NyUI，构建时请把 `Periph` 和 `NyUI` 放在同一父目录。构建需要 Windows x64、Rust MSVC 工具链、Windows SDK 和 PowerShell 7。双击根目录的 `release.cmd` 或运行 `.\release.cmd`，脚本会编译并将三个可执行文件复制到 `release\`，成功后自动启动该目录下的 `periph.exe`。如果正在使用该目录的程序，请先从托盘选择「完全退出」。

单独构建、测试或检查代码时，在仓库根目录运行以下命令。界面测试依赖 GPUI 的调试选择器，运行测试时请使用默认测试配置。

```powershell
cargo build --release --workspace --locked
cargo test --workspace --locked
cargo clippy --release --workspace --all-targets --locked -- -D warnings
.\build\release\periph.exe
```

构建目标位于 `build\`。只编译后台和命令行可使用 `cargo build --release --locked --no-default-features --bin periph-agent --bin periph-cli`。

```powershell
.\release\periph-cli.exe --help
.\release\periph-cli.exe inspect
.\release\periph-cli.exe info
.\release\periph-cli.exe battery --watch
.\release\periph-cli.exe dpi stages
.\release\periph-cli.exe board
.\release\periph-cli.exe profiles
.\release\periph-cli.exe macros
.\release\periph-cli.exe agent status
```

`board` 显示板载槽和当前按键，`profiles` 显示本地配置与程序关联，`macros` 只列出本地宏名称、编号和播放方式。鼠标命令在后台运行时复用同一队列，未启动后台时可独立读写硬件。需要持续驱动的效果和单区预览需先打开 Periph。CLI 设置档位时使用从 1 开始的序号，JSON 中 `active` 从 0 开始。

首版范围见[需求](docs/首版需求.md)。[技术方案](docs/技术方案.md)保留立项时的候选协议与计划，实际取值和测试范围见[实机验收记录](docs/首版验收记录.md)。
