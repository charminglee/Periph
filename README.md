# Periph

在 Windows 上离线管理 Razer Basilisk V3 Pro 35K 幻影白鼠标（HyperSpeed 2.4 GHz，`1532:00D7`）和 ATK VELOTA NOTHING 68 有线磁轴键盘（USB，`373B:12AE`），检测 Xbox 和 DualSense 手柄输入。无需运行雷云或 ATK HUB。

## 使用

打开 `release\periph.exe`。移动到其他目录时，将同目录的 `periph-agent.exe` 和 `periph-cli.exe` 一起复制。首次打开会启动托盘后台，关闭窗口后托盘和后台灯效继续运行。单击托盘图标可重新打开窗口，右键菜单可刷新设备、设置登录自启或完全退出。登录自启默认关闭。窗口位置保存在 `%USERPROFILE%\.periph\window.json`。

本版后台通信使用 IPC v4。升级时先在旧托盘选择「完全退出」，再一起更新三个程序。鼠标、键盘和手柄各有独立的工作线程和热插拔状态。侧栏左下角的菜单可以切换设备，分别保留上次停留的页面。用鼠标侧键可按访问顺序在设备页面间返回、前进。设备菜单打开时，返回只收起菜单。录制宏或快捷键时，侧键不会切页。托盘浮窗列出键鼠和每只手柄，托盘图标仍显示鼠标电量。

配置统一保存在 `%USERPROFILE%\.periph\`。升级前请在托盘选择「完全退出」，将原有的 `settings.json`、`profiles.json`、`keyboard-atk68.json` 和 `gamepads.json` 手动移入该目录，再启动新版。目标目录已有同名文件时请先备份。窗口配置和 `custom\` 目录的位置不变。如果从旧名称的应用迁移，请先关闭旧版登录自启，升级后可在新托盘中重新启用。

托盘后台 `periph-agent.exe` 以当前用户的管理员权限运行，方便切换配置时向管理员权限的游戏补发松开按键事件。手动启动和登录自启都可能触发 Windows 授权提示。取消后后台不会启动，可在窗口中点「刷新」重试。桌面窗口和命令行可保持普通权限。

## 设备自定义

在左下角选择设备，打开侧栏「自定义」。名称最多 32 个字符，留空恢复默认名称。外观图支持 PNG、JPEG 和 WebP，单张不超过 32 MB。可选择「完整显示」或「填充裁切」，「恢复默认」只重置图片。点「保存」或在名称框按回车后，设备概览、设备列表和托盘浮窗会使用新设置。列表和浮窗始终显示完整缩略图。

鼠标、键盘和已识别的手柄离线时也可以编辑。未保存的修改按设备保留到本次窗口关闭，点「取消」可撤销当前设备的修改。临时手柄需先确认身份才能保存。

保存时会将原图副本和缩略图放入 `%USERPROFILE%\.periph\custom\`，之后可以移动源文件。键鼠的名称和图片设置保存在该目录的 `devices.json` 中。备份手柄外观时，还需保留 `%USERPROFILE%\.periph\gamepads.json` 中对应的手柄记录。

## 手柄测试

支持标准 DualSense（DS5）、Xbox Series X|S、Xbox One S 和 Xbox Elite Series 2 的 USB 与蓝牙连接。两只同款可以同时接入，不用分别配置。在左下角的设备菜单中选择手柄或刷新设备状态。绿色圆点表示已连接，灰色表示未连接。有电量读数时，电池图标取代圆点。进入「手柄测试」可查看组合键、最近按键、摇杆位置与按压、左右扳机行程。灰色虚线表示该连接无法读取此键。窗口失焦时暂停检测，保留面板并清空读数。回到窗口后自动恢复检测，离开测试页后停止检测按键和摇杆。Periph 不接管输入映射，不改灯光、震动或配对。

- **DualSense**　概览显示通过 USB 读取的固件版本和识别到的限定款，例如 `ZE` 对应《原神》限定版。蓝牙连接时可沿用同一只手柄上次通过 USB 读到的版本和款式。USB 和已启用增强报告的蓝牙连接可显示估算电量和充电状态，点击电量条进入「电池」查看更新时间。蓝牙简报不含电量，仍可正常检测按键和摇杆。
- **Xbox**　概览显示当前接口读到的固件号。蓝牙读取手柄上报的电量百分比，USB 电量为估算值，标有「约」。读到电量时，可点击电量条或从侧栏进入「电池」查看更新时间。缺少读数时仍可测试按键和摇杆。

Xbox 有线输入检测使用 Microsoft GameInput v4。蓝牙也优先使用 GameInput，若运行库不可用或未列出该手柄，Periph 会尝试读取这只手柄自己的 XUSB 接口。若同一只 Xbox 的有线和蓝牙连接各有一条记录，保持其中一条在线，选中任一条记录，在侧栏「关联手柄」页找到另一条并点「关联」。关联只保存在本机，可在同一页解除。身份不确定的手柄按临时连接显示。

后台把手柄编号、本机名称、配色码、固件版本和加盐后的标识保存在 `%USERPROFILE%\.periph\gamepads.json`，不保存电量和输入历史。命令行可独立检测，未启动托盘时不会写入手柄配置。`pad test` 只在指定时长内读取输入，终端失焦也可检测。`pad list` 和 `pad inspect` 只查看设备信息。详见[适配方案和验收记录](docs/gamepad.md)。

```powershell
.\release\periph-cli.exe pad list
.\release\periph-cli.exe pad inspect
.\release\periph-cli.exe pad test 30
```

## ATK VELOTA NOTHING 68

支持主控固件 `2.12`。已实测读取和环绕灯改色，其他写入主要通过模拟设备回放验证。请断开 ATK HUB 后再使用。修改前可通过[键盘命令行](#atk-键盘命令行)查看原值和槽号。打开页面、刷新和切换侧栏设备不会写键盘。

- **设备概览和参数**　查看连接状态、固件版本与板载槽。可切换轮询率、Win 键锁定、防误触、AI Match、无冲模式和硬件休眠。更改设置会写入硬件。熄屏同步熄灯暂不可用，仍需验证临时黑帧能否在亮屏时恢复原灯效。
- **触发**　选择单键、多键、全部或 WASD，拖动触发行程，设置快速触发的按下和抬起灵敏度。两端红色区域为全局死区。点「保存」才会提交草稿。「恢复默认」作用于整块键盘的触发设置。
- **按键映射**　选择基础层或 Fn 层，在键位图中选中按键后绑定功能。单键可直接录制。组合键需先保存到未被当前两层引用的空宏槽，随后回到映射页绑定该槽。重置仅作用于所选键或所选层。
- **灯光**　背光、LOGO 和环绕可分别设置，只显示当前灯效支持的参数。仅背光的单点亮、十字架、指尖涟漪和指尖彩虹提供全彩开关，开启后隐藏固定色设置。环绕可一次设置全部六区，混合状态下界面显示右下区的值，调整后会同步六区。单键自定义模式下选择颜色，点击键帽涂色，再点「保存配色」。
- **宏**　编辑 M1～M8 的板载内容、播放方式和次数，支持文本编辑和追加录制。组合键可写成 `Ctrl+C`。此键盘暂不支持滚轮宏、开头等待或部分固件无法无损表示的延时。不能安全解码的宏只读。清空或修改已绑定的宏会影响引用它的按键。
- **配置文件**　切换四个板载槽，或点击铅笔给配置改名。键盘不按前台程序自动切槽。配置名和宏名存于 `%USERPROFILE%\.periph\keyboard-atk68.json`，不影响鼠标的配置库。

## Razer 鼠标

- **设备概览**　查看固件版本、电量和充电状态，快捷切换已启用的 DPI 档位、轮询率及本地配置。固件版本使用 [OpenRazer 的标准查询](https://github.com/openrazer/openrazer/blob/master/driver/razerchromacommon.c#L60-L63)读出。点击停用的档位会打开「性能」页。点击电量进入「电池」查看更新时间。侧栏底部的设备菜单可设置登录自启。接收器拔出或鼠标无响应时停止写入。重新接入后从鼠标读取当前值。
- **性能**　点击档位卡片只选中要编辑的档位。用「启用」开关停用或恢复该档，至少保留一档启用。调整 DPI 后点「保存」写入所选档位，可独立设置 X、Y 轴。支持 1～5 档及 100～35000 DPI。停用的档位保存在本机。临时 DPI 不修改档位表。轮询率手动选择 125、500 或 1000 Hz。
- **滚轮**　触觉和自由滚动可手动切换。智能滚动与滚动加速各有独立的开关和五级参数。实体 DPI 与滚轮模式键的变化会在鼠标活跃、窗口打开时同步。两个按键的位置见[雷蛇中文手册第 3 页](https://dl.razerzone.com/master-guides/RazerSynapse3/BASILISKV3PRO35K-00000204-zh-CN.pdf#page=3)。
- **灯光**　选择灯效或调整参数后，整只鼠标的灯效会自动更新。总亮度和无线智能调光单独调整。颜色可点选或输入六位十六进制数。潮汐可选固定双色或随机变色，两个模式都能调整方向和速度。
- **电池**　无线休眠为 1～15 分钟。硬件低能耗阈值为 5%～100%，每次 5%。桌面低电量提醒单独设置，填 0 可关闭。支持充满提醒、闲置熄灯和熄屏同步熄灯。

静态和默认速度光谱循环可由设备执行。呼吸、星光、响应、潮汐、波浪、火焰、音频计等灯效由托盘后台驱动。响应效果使用目标鼠标的 Windows 按键按下事件，音频计读取默认播放设备的峰值。完全退出会停止发帧，并尝试恢复本次连接中接管前的设备预设。重连后读取设备当前设置，并重新匹配前台程序。

闲置熄灯填 0 可关闭。熄屏与闲置熄灯同时生效时，两者都解除才恢复。临时熄灯不改硬件亮度，手动关灯优先。偏好存放在 `%USERPROFILE%\.periph\settings.json`，不记录电量历史。

### 鼠标按键和宏

在「按键映射」中先选按键，再点功能。鼠标有 13 个输入，左键固定为主点击。支持鼠标动作、键盘键和组合键、媒体控制、DPI、滚轮模式、板载配置循环、宏和禁用。自定义键盘映射时，点击录制框并按下单键或组合键，再点「绑定按键或组合键」写入。录制中按 Esc 可取消。「恢复默认」恢复所选按键的标准功能。改键后会读回当前槽位的映射，并同步到生效中的本地配置。没有生效的本地配置时，可在「配置文件」里保存当前设置。

在「宏」页点击「新建」或打开已有宏的卡片。填写名称、选择播放方式、编辑步骤后，点击右上角的「保存」将宏存到本机。保存成功后自动返回宏库，保存失败时保留编辑内容。在「按键映射」选中要用的按键，点击宏名即可绑定。绑定和切换本地配置时，鼠标只接收按键触发映射，宏步骤留在本机，由托盘后台执行。

支持单次、重复 2～255 次、按住循环和再次按下停止。滚轮向上和向下不能触发按住循环。本地宏一次播放一个，触发另一个宏、改绑按键、切换配置或退出托盘时，会停止播放并松开宏按下的键。

- 手动输入时用空格或换行分开步骤。比如 `Ctrl+C 150ms Ctrl+V`。单个按键或组合键默认按住 20 毫秒。
- 需要自定按下时长时，可以写 `+Ctrl +C 60ms -C -Ctrl`。每次延时为 1～65535 毫秒，展开后最多 1024 步。
- `M1`～`M5` 依次为左、右、中、后退、前进。滚轮用 `WheelUp` 和 `WheelDown`。
- 「追加录制」只采集录制区域内的按键、点击、滚动和间隔。按 Esc、点击停止或切走窗口都会结束录制，并补齐松开动作。录完可以继续编辑。

修改本地宏后，下次触发即使用新版本。要脱离托盘运行，在「配置文件」中选中本地配置，写入已有板载槽或保存到空槽。只有该配置绑定的宏会随配置写入鼠标，多个按键引用同一宏时共用一份。板载副本保留写入时的版本，更新后需重新写入。删除本地宏前需解除本地配置和按键对它的引用，已写入的板载副本会保留。

### 鼠标配置文件

1. 点「以当前设置新建」，再点配置名称旁的铅笔图标修改名称。修改按键映射、轮询率、滚轮、灯光和电源设置后，应用成功的改动会自动保存到标有「生效中」的本地配置。DPI 档位数值点「保存」后才写入，临时 DPI 不保存。只选中另一份配置不会改变自动保存的目标。要把当前设置完整写入选中的副本，可点「用当前设置覆盖」。复制配置时不复制程序关联。
2. 选择本地配置并点「切换」，把差异应用到当前鼠标槽位和全局设置，同时记为手动配置。只点击配置名称可以查看和编辑关联。
3. 滚轮后方的两颗小键中，前一颗是滚轮模式键，可绑定「反向循环本地配置」。托盘后台在鼠标普通模式下接收该键，保留连续横滚、Win 和 DPI 循环等板载功能。旧版的反向循环绑定会在该槽位生效时自动更新。每次松开按键切到列表中的上一份，从第一份回到最后一份，并更新手动配置。要连续循环，请在参与切换的每份配置中保留该绑定。底部配置键仍可单独循环板载槽位。
4. 在「前台程序关联」中，从「运行中」按窗口标题、程序名或路径查找程序，也可以在「浏览文件」中多选 `.exe`，或在「手动 / 正则」中输入文件名、完整路径或正则表达式。带版本号的 WindowsApps 和 `app-版本号` 目录可用正则按钮跨版本匹配。点规则可展开完整内容，点铅笔修改。每份配置最多关联 32 条规则，点「保存」后生效，点「取消」可撤销未保存的修改。删除全部规则并保存即可解除关联。
5. 「鼠标板载配置」可切换已有槽位、写入指定槽位或保存到空槽。写入板载槽包括按键、绑定的宏、DPI 和亮度。只可删除由本应用创建、当前未选中的用户槽。按程序自动切换和后台灯效需要托盘运行。

所有本地配置的关联在任意板载槽位都生效。托盘启动后首次连接鼠标时，优先使用前台程序关联的配置。没有匹配时，恢复上次手动切换的配置。此后连续两次检测到同一前台程序时，自动切换到匹配的配置，未匹配则保持当前配置。配置页会跟随生效的配置更新高亮、名称和关联列表，正在编辑的名称和关联会保留。

要让开始菜单使用默认配置，在该配置的关联中加入 `StartMenuExperienceHost.exe` 或它的完整路径。开始菜单显示时优先匹配这条关联，即使前台窗口仍属于游戏。关闭菜单后重新匹配前台程序。

匹配默认忽略大小写，依次尝试完整路径、正则表达式、文件名。多条正则同时匹配时使用列表中靠前的配置。普通路径直接粘贴即可。正则在 Windows 完整路径上搜索，目录分隔符写成 `\\`，字面量句点写成 `\.`。例如 `re:\\Games\\v\d+\\game\.exe$` 可匹配 `D:\Games\v12\game.exe` 和 `D:\Games\v13\game.exe`。需要限制整条路径时用 `^` 和 `$`。

本地配置和宏保存在 `%USERPROFILE%\.periph\profiles.json`。鼠标断开时仍可管理本地宏、改名、复制和编辑程序关联。

本机已验证两个已有槽位的读取、后退键临时改绑及恢复、F13 板载宏的四种播放与清理，以及前台程序匹配。已实测普通模式下滚轮模式键的短按和长按报告，以及新版后台运行时的左右连续横滚、拇指扳机 Win 按下和松开、DPI 循环。板载槽位的创建、切换、覆写、删除和未用宏批量清理已通过模拟设备测试。

## ATK 键盘命令行

支持 USB `373B:12AE`、主控固件 `2.12` 的 VELOTA NOTHING 68。托盘运行时，命令行和桌面共用后台的键盘队列。托盘未运行时，命令行独立加锁连接键盘。该锁无法协调 ATK HUB，请先断开网页驱动对键盘的连接。

### 查询

```powershell
cargo build --release --locked --no-default-features --bin periph-cli
.\build\release\periph-cli.exe list
.\build\release\periph-cli.exe kbd inspect
.\build\release\periph-cli.exe kbd info
.\build\release\periph-cli.exe kbd params get
.\build\release\periph-cli.exe kbd slot list
.\build\release\periph-cli.exe kbd actuation get W
.\build\release\periph-cli.exe kbd light get
.\build\release\periph-cli.exe kbd light modes
.\build\release\periph-cli.exe kbd keymap get base
.\build\release\periph-cli.exe kbd keymap get fn
.\build\release\periph-cli.exe kbd macro list
.\build\release\periph-cli.exe kbd macro get M1
```

`list` 通过枚举控制接口判断键盘是否在线，`kbd inspect` 列出 HID 集合，两者都不读取键盘配置。`kbd light modes` 可离线列出各灯区的模式编号和名称。其余 `kbd` 查询以 JSON 输出，读取前后会核对当前板载槽。省略 `actuation get` 后的键名可查看全部 68 键，`_um` 表示微米。宏槽可选 M1～M8，步骤中的延时单独计数。详见[协议与实机核对记录](docs/atk-nothing68.md)。

### 修改配置

**实机写入测试仅覆盖环绕灯。** 以下每行都是独立示例，会改变键盘或本机配置。操作前先用上述查询确认当前槽和原值，尤其注意已有的键位和宏。灯光写入后，RGB 各通道允许相差 1，其他参数须完全一致。报错时差值按读回值减去期望值计算。多包写入期间若断线、切槽或报错，部分改动可能已生效，请先重新查询。

```powershell
.\build\release\periph-cli.exe kbd slot select 2
.\build\release\periph-cli.exe kbd slot rename 2 "办公"
.\build\release\periph-cli.exe kbd params set polling 2000
.\build\release\periph-cli.exe kbd params set win_lock on
.\build\release\periph-cli.exe kbd params set sleep off
.\build\release\periph-cli.exe kbd actuation set "W,A,S,D" --travel 1.50 --rt on --down 0.15 --up 0.15
.\build\release\periph-cli.exe kbd actuation deadzone --top 0.16 --bottom 0.16
.\build\release\periph-cli.exe kbd light backlight --mode 2 --brightness 50 --color FF4F00
.\build\release\periph-cli.exe kbd light logo --mode 3 --color FF4F00
.\build\release\periph-cli.exe kbd light ambient TL --brightness 40
.\build\release\periph-cli.exe kbd light custom WASD FF4F00
.\build\release\periph-cli.exe kbd keymap set fn Q VolumeUp
.\build\release\periph-cli.exe kbd keymap reset fn Q
.\build\release\periph-cli.exe kbd macro set M8 1 1 "Ctrl+C" "复制"
.\build\release\periph-cli.exe kbd keymap set fn C M8
```

- **配置和参数**　槽号从 1 到 4，槽名和宏名保存在本机。Win 锁、防误触、AI Match 使用 `win_lock`、`anti_mistouch`、`ai_match` 加 `on` 或 `off`。无冲模式 `nkro` 可选 `6`、`auto`、`all`。轮询率为 1000、2000、4000 或 8000 Hz。休眠可选 1、3、5、10、30 分钟或 `off`，从不休眠时读回 `sleep_minutes` 为 `null`。
- **触发和灯光**　行程、RT、死区写入使用毫米，最多三位小数。选键可用单个物理键名、以逗号分隔的键名、`WASD` 或 `ALL`，逗号键写作 `COMMA`。逐键灯色在背光模式 1 下显示。环绕灯可选 BR、BL、R、L、TL、TR 或 ALL。六区原值不同时，ALL 需同时提供 `--mode`、`--brightness`、`--speed`、`--color` 和 `--colorful`，环绕灯应使用 `--colorful off`。
- **改键和宏**　`base` 和 `fn` 分别表示基础层和 Fn 层。省略 `keymap reset` 的键名会重置整层。组合键可先保存到板载宏，再绑定该宏槽。示例中 `M8` 后两个数字依次为执行方式和次数（1～249）。六种方式见 `kbd --help`。宏不支持滚轮或以等待开头，`macro clear M8` 会清空 M8。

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
