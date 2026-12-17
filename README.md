# 外设中心

离线管理 Windows 上通过 HyperSpeed 2.4 GHz 接收器连接的 Razer Basilisk V3 Pro 35K 幻影白。首版只匹配本机 `1532:00D7`，不依赖雷云。

## 使用

打开 `release\peripheral-center.exe`。移动到其他目录时，将同目录的 `agent.exe` 和 `peripheral-cli.exe` 一起复制。首次打开会启动托盘后台，关闭窗口后托盘和后台灯效继续运行。单击托盘图标可重新打开窗口，右键菜单可刷新设备、设置登录自启或完全退出。登录自启默认关闭。

- **设备概览**　查看电量、充电状态、更新时间和当前设置。接收器拔出或鼠标无响应时停止写入。重新接入后从鼠标读取当前值。
- **性能**　点击档位切换。临时 DPI 不修改档位表，编辑当前档时可独立设置 X、Y 轴。支持 1～5 档及 100～35000 DPI。停用的档位保存在本机，点击可恢复。轮询率手动选择 125、500 或 1000 Hz。
- **滚轮**　触觉和自由滚动可手动切换。智能滚动与滚动加速各有独立的开关和五级参数。实体 DPI 与滚轮模式键的变化会在鼠标活跃、窗口打开时同步。两个按键的位置见[雷蛇中文手册第 3 页](https://dl.razerzone.com/master-guides/RazerSynapse3/BASILISKV3PRO35K-00000204-zh-CN.pdf#page=3)。
- **灯光**　线口朝前，从上往下看，滚轮为 0，底灯 1～11 从左前经正后至右前。点击灯区后可单区预览 3 秒。多选后可统一应用预设，单独调整分区亮度会保留各区颜色和效果。颜色可点选或输入六位十六进制数。
- **电源**　无线休眠为 1～15 分钟。硬件低能耗阈值为 5%～100%，每次 5%。桌面低电量提醒单独设置，填 0 可关闭。支持充满提醒。

全区统一、分区亮度 100% 的静态和默认速度光谱循环可由设备执行。呼吸、星光、响应、潮汐、波浪、火焰、音频计及其他分区组合由托盘后台驱动。响应效果使用目标鼠标的 Windows 按键按下事件，音频计读取默认播放设备的峰值。完全退出会停止发帧，并尝试恢复本次连接中接管前的设备预设。断开连接后不向新连接重放旧设置。

总亮度与分区亮度叠加。闲置熄灯填 0 可关闭。熄屏与闲置熄灯同时生效时，两者都解除才恢复。临时熄灯不改硬件亮度，手动关灯优先。偏好存放在 `%LOCALAPPDATA%\PeripheralCenter\settings.json`，不记录电量历史。

## 本机构建和诊断

构建需要 Windows x64、Rust MSVC 工具链、Windows SDK 和 PowerShell 7。双击根目录的 `release.cmd` 或运行 `.\release.cmd`，即可编译并将三个可执行文件输出到 `release\`。如果正在使用该目录的程序，请先从托盘选择「完全退出」。

单独构建、测试或检查代码时，在仓库根目录运行以下命令。

```powershell
cargo build --release --workspace --locked
cargo test --release --workspace --locked
cargo clippy --release --workspace --all-targets --locked -- -D warnings
.\build\release\peripheral-center.exe
```

构建目标位于 `build\`。只编译后台和命令行可使用 `cargo build --release --locked --no-default-features --bin agent --bin peripheral-cli`。

```powershell
.\release\peripheral-cli.exe --help
.\release\peripheral-cli.exe inspect
.\release\peripheral-cli.exe info
.\release\peripheral-cli.exe battery --watch
.\release\peripheral-cli.exe dpi stages
.\release\peripheral-cli.exe agent status
```

命令行在后台运行时复用同一队列，未启动后台时可独立读写硬件。需要持续驱动的效果和单区预览需先打开外设中心。CLI 设置档位时使用从 1 开始的序号，JSON 中 `active` 从 0 开始。

首版范围见[需求](docs/首版需求.md)。[技术方案](docs/技术方案.md)保留立项时的候选协议与计划，实际取值和测试范围见[实机验收记录](docs/首版验收记录.md)。
