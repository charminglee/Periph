# Xbox 与 DualSense 手柄识别和只读输入检测方案

**同一型号只适配一次。** 接入另一只同款手柄时，Periph 自动复用识别规则、输入解析和测试页面。新手柄无需登记序列号或手工配置即可查看输入。两只 Xbox 和两只 DualSense（DS5）是首批验收设备，程序按实际连接动态列出手柄，不预设品牌数量或四个固定槽位。

支持 USB 数据线和蓝牙混接。每只手柄独立显示连接方式、当前按下的键、双摇杆位置与按压状态、左右扳机行程。拔掉一只，其他手柄的输入不受影响。

**只读边界**　Periph 共享读取设备数据，保留原有游戏和 Steam 的输入行为。不拦截、屏蔽、重映射或模拟输入，不联动宏，不创建虚拟手柄，不安装驱动，不改配对、灯光、震动或自适应扳机。下文的「关联」只用于认回同一只手柄。

**实现架构**　后台用 Windows 即插即用设备树（PnP）识别连接。桌面端打开「手柄测试」时，Xbox 优先用 GameInput v4，蓝牙还可通过同一设备节点的 XUSB 接口读取。DualSense 直接读 HID 输入报告。高频输入留在桌面进程，托盘只显示设备状态。

## 型号、实体和连接

| 层次 | 如何区分 | 保存什么 |
| --- | --- | --- |
| 型号 | 每款一个固定的 `model_id` | 只读的型号定义，包含各连接方式的匹配规则、身份读取方法、输入解析方式和按键标记。所有同款手柄共享 |
| 实体 | 每只一个 `device_id`，身份未确认时用临时 ID | 设备上报的产品名、本机别名、已确认的身份关联和已知的配色码。即使 `model_id` 完全相同，也分别列出 |
| 连接 | 当前接口路径和连接代次 | 独立的读取句柄、可用按键、上一帧按键状态、摇杆与扳机值、错误。换线时只替换这一只的读取状态 |

例如两只标准 DualSense 共用一份 `dualsense` 定义。一只通过 USB 收到 `0x01`，另一只通过蓝牙收到 `0x01`，同一个解析器根据各自的连接选择布局。若后者改收 `0x31`，只有它的可用按键随之变化。Xbox Series 的 USB `0B12` 和蓝牙 `0B13` 也归入同一份 `xbox_series` 定义。

**扩展规则**　维护一张内置型号表。新固件只改变 PID 时，在核实协议后给原型号补一条匹配规则。新型号沿用已有协议时，增加一条型号定义并复用读取逻辑。只有报告布局或协议确实不同时才补解析代码。未匹配时跳过设备，避免误用相近型号的专用查询。

每种解析方式都输出同一组只读数据，包括可用按键、已按下的键、双摇杆坐标和两个扳机值。通用测试页根据型号提供的按键标记及当前连接的能力渲染。后台、CLI、托盘和界面都不按序列号、蓝牙地址或第几只手柄选择解析方式。

## 开源项目与取舍

| 项目 | 可借鉴的实现 | 在 Periph 中的用法 |
| --- | --- | --- |
| SDL 3 的 [Xbox 型号表](https://github.com/libsdl-org/SDL/blob/main/src/joystick/usb_ids.h)、[Xbox One 后端](https://github.com/libsdl-org/SDL/blob/main/src/joystick/hidapi/SDL_hidapi_xboxone.c)和 [PS5 后端](https://github.com/libsdl-org/SDL/blob/release-3.2.28/src/joystick/hidapi/SDL_hidapi_ps5.c) | 区分硬件 PID 和 Windows 驱动生成的 PID，读取 DualSense 身份，处理双通道重叠 | 参考匹配规则和字节顺序。识别阶段不引入整套 SDL，也不主动断开另一条连接 |
| [hidapi-rs 的 Windows 原生后端](https://github.com/ruabmbua/hidapi-rs/blob/main/src/windows_native/device_info.rs)和 [HIDAPI](https://github.com/libusb/hidapi/blob/master/windows/hid.c) | 从接口路径查询父设备、总线和序列号 | 复用仓库已用的 `hidapi 2.6.7` 和 `windows-native`。总线未知时补查 PnP，保留序列号的来源 |
| [xpadneo](https://github.com/atar-axis/xpadneo/blob/master/docs/README.md) | 说明 Xbox 蓝牙 HID 和有线 GIP（Gaming Input Protocol）的差异 | 核对型号与传输差异。Windows 继续使用系统驱动 |
| [nondebug/dualsense](https://github.com/nondebug/dualsense) 和 [Linux hid-playstation](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-playstation.c) | 对照两种连接的 HID 描述符、配对信息报告和地址布局 | 核对协议和构造脱敏测试数据，不移植内核代码 |
| [DirectXTK](https://github.com/microsoft/DirectXTK/blob/main/Src/GamePad.cpp) 和 [SDL GameInput 后端](https://github.com/libsdl-org/SDL/blob/main/src/joystick/gdk/SDL_gameinputjoystick.cpp) | 管理多只手柄的到达和移除，按设备取 PnP 路径和容器 | 按实体匹配 Xbox 的输入来源，独立读取两只手柄 |
| [OpenXinput 状态布局](https://github.com/Nemirtingas/OpenXinput/blob/OpenXinput1_4/src/OpenXinput.cpp#L120-L142)和[连接状态判定](https://github.com/Nemirtingas/OpenXinput/blob/OpenXinput1_4/src/OpenXinput.cpp#L793-L813) | 区分请求的布局和驱动返回的版本，检查活动状态和每个输入字段 | 蓝牙手柄缺少 GameInput 输入源时，限定在相同设备实例内读取 XUSB，使用 SDL 3 对照实测 |
| [Battery Hub](https://github.com/battery-hub/battery-hub) 和 [PS Controller Monitor](https://github.com/DazXL/PSControllerMonitor) | Windows 多外设托盘、手柄连接状态和多手柄显示 | 参考展示方式。电量不可读时仍可识别手柄 |

只用 [XInput](https://learn.microsoft.com/en-us/windows/win32/xinput/getting-started-with-xinput) 会拿到系统分配的 0～3 号槽，无法据此认回某只实体。[Windows.Gaming.Input 的 NonRoamableId](https://learn.microsoft.com/en-us/uwp/api/windows.gaming.input.rawgamecontroller.nonroamableid) 受应用和本机限制，[GameInput 的设备 ID](https://learn.microsoft.com/en-us/gaming/gdk/docs/features/common/input/overviews/input-devices) 对有线重连的稳定性也只保证到同一 USB 口。两者均未保证跨 USB 和蓝牙一致。

## 本机线索与识别规则

最初查看 Windows 设备记录时，Xbox 有 `045E:0B13` 的蓝牙 LE 输入节点和多个服务节点。DualSense 有 `054C:0CE6` 的蓝牙、USB 复合设备、音频和游戏控制器记录。这些记录不能用来统计在线数量，也无法确认两只 Xbox 都是同一代。下表是[候选型号](https://github.com/libsdl-org/SDL/blob/main/src/joystick/usb_ids.h)，最终按四只实物逐一核对。

每行代表一款手柄。若两只 Xbox 属于不同代际，分别登记型号，仍然共用 GameInput 读取逻辑。

| 型号 | `model_id` | 厂商 VID | USB 硬件 PID | 蓝牙 PID |
| --- | --- | --- | --- | --- |
| Xbox Series X\|S 手柄 | `xbox_series` | `045E` | `0B12` | `0B13`（BLE） |
| Xbox One S 手柄 | `xbox_one_s` | `045E` | `02EA` | `02E0`、`02FD`、`0B20`（BLE） |
| Xbox Elite Series 2 | `xbox_elite_2` | `045E` | `0B00` | `0B05`、`0B22`（BLE） |
| 标准 DualSense | `dualsense` | `054C` | `0CE6` | `0CE6` |

### 发现一条有效连接

1. 先[注册设备接口通知](https://learn.microsoft.com/en-us/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_register_notification)，再[枚举当前已启用的接口](https://learn.microsoft.com/en-us/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_device_interface_listw)。同时收到的初始枚举与到达通知按路径去重。热插拔事件合并后重扫，手动刷新时全量核对，每 5 秒补扫以应对唤醒或漏报。
2. 逐个检查 HID 顶层集合，优先匹配 Generic Desktop / Game Pad（`0001/0005`），按路径打开。过滤音频、蓝牙服务、系统总线和已知虚拟设备。遇到 Xbox 的 `045E:02FF` 时保留候选，沿[父节点](https://learn.microsoft.com/en-us/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_parent)找到物理设备核实型号。这是 [XboxGIP 的软件 PID](https://discourse.libsdl.org/t/sdl-be-more-explicit-about-xbox-360-one-device-ids/31666)，不能直接定代际或计为第二只。
3. 用最近的手柄传输节点判定 USB、经典蓝牙或 BLE。遇到 `BTHENUM` / `BTHLEDEVICE` 就停止向上找 USB，避免把插在 USB 口的蓝牙适配器当成数据线。Xbox Wireless 专用接收器另行识别，首期不纳入蓝牙或有线。证据不足显示「连接方式未知」。
4. 在同一传输内，用物理父节点和有效的 [ContainerId](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/devpkey-device-containerid) 归并相关接口。忽略空值、电脑自身容器和共享总线。蓝牙以活动游戏接口判断在线，单独的配对记录不算在线。接口被占用或读取失败时在测试页提示错误，不凭静止无按键判离线。
5. Xbox 若仅有物理 USB GIP 节点，按有效容器登记，接口 PID 留空，再用 [GameInput 设备接口](https://learn.microsoft.com/en-us/gaming/gdk/docs/reference/input/gameinput/interfaces/igameinputdevice/igameinputdevice)验证连接状态。用 PnP 路径或唯一匹配的容器把 GameInput 信息补到对应设备上。无法匹配时提示输入源不可用，不按枚举顺序分配给两只同款手柄。
6. 只把有目标硬件来源的接口计入实体列表。沿父节点识别已知虚拟总线，不能仅凭模拟出的微软或索尼 VID/PID 接纳设备。驱动隐藏的物理接口可能无法发现。

### 换线后认回同一只

换线后需要恢复名称和选择历史时，才需要确认是否沿用原来的 `device_id`。身份未确认也能正常检测输入。接口路径只在本次连接期间定位设备。VID/PID 只匹配型号。[蓝牙容器](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/container-ids-for-bluetooth-devices)和 [USB 容器](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/how-usb-devices-are-assigned-container-ids)生成方式不同，不能假定同一只手柄的两条连接共用容器。

**DualSense 优先自动关联。** 蓝牙优先取 PnP 父节点中的设备地址，缺失时尝试符合地址格式的 HID 序列号。确认是标准款 USB 游戏手柄接口后，才读一次 Feature `0x09`。按 [HID 能力](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/hidsdi/nf-hidsdi-hidd_getfeature)分配缓冲，校验报告 ID 和有效长度（协议报告含 ID 共 20 字节）。以 ID 为偏移 0，依次取偏移 6、5、4、3、2、1 的字节，与蓝牙地址统一成 12 位十六进制。两端地址相同且唯一时关联。遇到全零、全 F、截断、缺失或冲突的值时保留独立临时实例，不沿用另一只的名称或款式。

蓝牙或总线未知时不读 `0x09` 和 `0x20`。即便只读也可能开启[增强报告模式](https://wiki.libsdl.org/SDL3/SDL_HINT_JOYSTICK_ENHANCED_REPORTS)，导致其他程序无法通过 DirectInput 使用手柄。USB 和蓝牙都可能有 `0x01` 输入报告，不能靠报告 ID 判断连接方式。

**Xbox Series X/S 按序列号自动关联。** 蓝牙在线时按该手柄的地址直接读取设备信息服务的 `180A/2A25`。只接受 14 个 ASCII 字母或数字，排除整串为相同字符的占位值。逐字节转换为大写十六进制，按原有 USB 实例标识的格式计算本机加盐摘要。保留原蓝牙地址摘要，序列号只用于比对，读取失败时仍可检测输入。

USB 和蓝牙都出现过、两端唯一匹配时合并，保留较早的设备编号和已有别名。切换顺序不限，既有的独立记录在首次取得匹配读数时也会合并。两个不同别名、重复序列号或已有手动绑定均阻止自动合并。后续读到冲突的序列号时，拆开受影响的自动关联。手动解除后不再自动合并这两条记录。其他 Xbox 型号保留手动关联。

启动时若有 Xbox Series 通过 USB 在线，后台会尝试为旧版已登记、未关联且缺少序列号的蓝牙记录补全身份。仅查询本机已有地址对应的 Windows 蓝牙缓存，核对离线设备的 PnP ID 为 `045E:0B13`，并要求序列号与在线 USB 设备完全匹配。缓存不可用时等待蓝牙上线，不创建新设备，也不把离线记录当成在线手柄。

| 场景 | 处理 |
| --- | --- |
| 两只同款同时连接 | 同名时从第二只起加数字后缀。临时设备标注「待确认」 |
| 同一只从蓝牙改插数据线，两条连接短暂重叠 | 已可靠关联时保持同一个 `device_id`，优先有效 USB。拔线后只在蓝牙确实在线时切回。只接充电线时保持原连接 |
| 同一型号一只下线、另一只随即上线 | 不按先后、剩余数量或名称推断。没有可靠证据时保留独立记录，不继承另一只的名字 |
| 同一传输下两只手柄报告相同地址或序列号 | 保留两个可区分的临时实例，提示身份冲突，暂停自动绑定。用户可解除错误关联 |

### DualSense 的配色与联动款

款式是每只手柄的显示信息，所有标准配色和联动款都用同一个 `dualsense` 型号与输入解析器。设备概览、设备菜单、托盘和 CLI 共用同一份款式信息。已有本机别名不影响概览中显示的产品名和限定款名称。

只对确认来自 USB 的标准 DualSense 查询。按 [DualShock Tools 的色码表](https://github.com/dualshock-tools/dualshock-tools.github.io/blob/main/js/controllers/ds5-controller.js#L365-L409) 和 [dualsense-ts 的出厂信息查询](https://github.com/nsfm/dualsense-ts/blob/main/src/hid/factory_info.ts)核对固件支持后，通过 Feature `80 01 13` 请求读取出厂序列号，在限时内读取 `81` 并核对回显和完成状态。只取 17 位序号的第 5、6 位，完整序列号不进入配置、IPC 或日志。本机已通过独立查询和 Periph USB 识别读到 `ZE`，对应《原神》限定版。色码反映出厂信息，无法核实换壳情况。

蓝牙和总线不明时跳过出厂查询。能用可靠的同一实体标识关联时，沿用该只在 USB 下读到的款式。未匹配、未知色码、超时或不支持时显示通用型号，仍可立即测试输入。不得把同型号另一只的配色套过来，不为获取配色开启增强报告。

### Xbox Series X/S 的外观与跨连接识别

[SDL](https://github.com/libsdl-org/SDL/blob/main/src/joystick/usb_ids.h#L221-L222) 和 [xpadneo](https://github.com/atar-axis/xpadneo/blob/b4af7636ed62c952e8ac1c7e224cc57709afc01c/hid-xpadneo/src/xpadneo/core.c#L59-L61) 可确认系列和连接方式。[xone 的 GIP 公告包](https://github.com/dlundqvist/xone/blob/2177538430140fcf010968931fc2a8b5745da020/bus/protocol.c#L119-L143) 中有厂商、产品和版本字段，仍有未定义的字节。[xboxctl 的 MERL](https://github.com/bb441db/xboxctl/blob/main/docs/protocol.md#L199-L206) 标识固件系列，[xbelite2 的颜色命令](https://github.com/lemonxah/xbelite2/blob/main/gip/src/led.rs#L1-L12) 控制指示灯。上述实现都没有给出可验证的出厂配色或限定款对照表。

按微软 [USBView](https://github.com/microsoft/Windows-driver-samples/blob/main/usb/usbview/enum.c) 的方法只读检查本机有线手柄 `045E:0B12`。USB 只声明了厂商 `Microsoft`、产品 `Controller` 和序列号，配置和 6 个接口描述符都没有额外名称。Windows 报告的硬件版本为 `8.4.0.0`，固件为 `5.23.6.0`。两只蓝牙手柄的 Windows 缓存中，`Appearance`（`0x2A01`）均为 `0x03C4`，按[蓝牙规范](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/Assigned_Numbers/out/en/index-en.html)只表示游戏手柄。[Xbox 官方公告](https://news.xbox.com/en-us/2026/05/29/xbox-insiders-july-2026-console-features/)展示了主机端的款式识别功能，未说明 Windows 应用如何取得该信息。概览继续使用型号示意图。

**跨连接比对实测。** 参照 [SDL 的 14 字节序列号格式](https://github.com/libsdl-org/SDL/blob/main/src/joystick/hidapi/SDL_hidapi_xboxone.c#L1879-L1889)，将两条 USB 记录的 28 位十六进制序列号分别解码，与[蓝牙设备信息服务](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/DIS_v1.2/out/en/index-en.html)的序列号（`0x2A25`）逐字节比对。Windows 缓存和两只手柄在线时的直接读取结果均为各自唯一匹配，交叉比对均不匹配。Windows 缓存中的固件版本可能过时，不用于固件显示。

## 设备概览

首次选择手柄时进入「设备概览」。Xbox Series X/S 手柄通过 USB 或蓝牙连接时，默认名称均为「Xbox Series X/S 无线控制器」。其他型号优先使用 HID 产品字符串。Xbox 有线接口没有该字段时，读取同一 USB 设备的总线产品描述。没有新读数时沿用同一只手柄上次读到的产品名，仍然没有时显示识别出的型号。`pad inspect` 中的 `product_name` 与本机显示名 `name` 分开。改名、同名编号和关联记录都不会改写设备上报的文字。

已识别为 DualSense 的手柄上报 `DualSense Wireless Controller`、`Wireless Controller` 或 `DualSense` 时，默认显示「DualSense 无线控制器」。没有产品名时也使用这个名称。限定款和纪念款在末尾追加款式名，例如「DualSense 无线控制器 《原神》限定版」。概览和左下角设备菜单共用[内置正视图](../assets/gamepads/)。图片按型号和配色码选取，首次使用时加载，运行时无需联网。Xbox 和配色未知的 DualSense 在概览中标注「型号示意图」。从侧栏进入「手柄测试」且窗口位于前台时才读取按键和摇杆。

### 产品图来源

DualSense 概览使用 [PS5 官方快速入门指南](https://www.playstation.com/content/dam/global_pdc/en/corporate/support/manuals/ps5-docs/1200a/CFI-12XXA_PS5_Quick_Start_Guide%24en-gb.pdf#page=1) 封面的 [PS5 字标](../assets/ps5-wordmark.svg)，仅取 P、S、5 三个字符的矢量路径。托盘卡片的品牌显示为 PS5。

Xbox 概览使用 [Microsoft Xbox 标志](https://commons.wikimedia.org/wiki/File:Xbox_logo_(2019).svg)中的 [XBOX 文字路径](../assets/xbox-wordmark.svg)，颜色为 `#107B10`。两个字标的高度都由概览卡片的品牌区控制。

DualSense 文件以 `dualsense-` 加小写配色码命名。下表记录图片出处，配色判定仍以手柄读取结果为准。

| 配色码或型号 | 款式 | 正视图文件 | 图片来源 |
| --- | --- | --- |
| 00 | 白色 | [dualsense-00.webp](../assets/gamepads/dualsense-00.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 01 | 午夜黑 | [dualsense-01.webp](../assets/gamepads/dualsense-01.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 02 | 星辰红 | [dualsense-02.webp](../assets/gamepads/dualsense-02.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 03 | 新星粉 | [dualsense-03.webp](../assets/gamepads/dualsense-03.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 04 | 银河紫 | [dualsense-04.webp](../assets/gamepads/dualsense-04.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 05 | 星光蓝 | [dualsense-05.webp](../assets/gamepads/dualsense-05.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 06 | 深灰迷彩 | [dualsense-06.webp](../assets/gamepads/dualsense-06.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 07 | 火山红 | [dualsense-07.webp](../assets/gamepads/dualsense-07.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 08 | 亮灰银 | [dualsense-08.webp](../assets/gamepads/dualsense-08.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 09 | 钴晶蓝 | [dualsense-09.webp](../assets/gamepads/dualsense-09.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 10 | 净彩凫绿 | [dualsense-10.webp](../assets/gamepads/dualsense-10.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 11 | 净彩靛青 | [dualsense-11.webp](../assets/gamepads/dualsense-11.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 12 | 净彩珠白 | [dualsense-12.webp](../assets/gamepads/dualsense-12.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 13 | 泰克诺红 | [dualsense-13.webp](../assets/gamepads/dualsense-13.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 14 | 混音绿 | [dualsense-14.webp](../assets/gamepads/dualsense-14.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 15 | 节奏蓝 | [dualsense-15.webp](../assets/gamepads/dualsense-15.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| 30 | PlayStation 30 周年纪念版 | [dualsense-30.png](../assets/gamepads/dualsense-30.png) | [Croma](https://www.croma.com/sony-dualsense-30th-anniversary-limited-edition-wireless-gaming-controller-for-playstation-5-built-in-microphone-cfi-zct1w30x-silver-/p/311879) |
| Z1 | 《战神 诸神黄昏》限定版 | [dualsense-z1.png](../assets/gamepads/dualsense-z1.png) | [Mimi Game](https://mimigame.vn/products/tay-cam-dualsense-wireless-controller-god-of-war-ragnarok-edition) |
| Z2 | 《漫威蜘蛛侠 2》限定版 | [dualsense-z2.png](../assets/gamepads/dualsense-z2.png) | [MediaMarkt](https://mediamarkt.lu/products/playstation-playstation-5-dualsense-manette-sans-fil-marvel-s-spider-man-2-limited-edition) |
| Z3 | 《宇宙机器人》限定版 | [dualsense-z3.webp](../assets/gamepads/dualsense-z3.webp) | [RetroMagaz](https://retromagaz.com/ru/product/geimpad-bezdrotovii-sony-playstation-5-dualsense-astro-bot-limited-edition-white-blue-novii) |
| Z4 | 《堡垒之夜》限定版 | [dualsense-z4.png](../assets/gamepads/dualsense-z4.png) | [MediaMarkt](https://www.mediamarkt.es/es/product/_reacondicionado-seminuevo-excelente-mando-ps5-sony-dualsenseredicion-limitada-fortniter-inalambrico-gatillos-adaptativosretroalimentacion-haptica-1590232.html) |
| Z5 | 《怪物猎人 荒野》限定版 | [dualsense-z5.webp](../assets/gamepads/dualsense-z5.webp) | [PlayStation](https://www.playstation.com/ja-jp/accessories/dualsense-wireless-controller/) |
| Z6 | 《最后生还者》限定版 | [dualsense-z6.webp](../assets/gamepads/dualsense-z6.webp) | [PlayStation](https://www.playstation.com/en-us/games/the-last-of-us-part-ii-remastered/) |
| Z7 | 《羊蹄山之魂》黄金限定版 | [dualsense-z7.webp](../assets/gamepads/dualsense-z7.webp) | [PlayStation Direct](https://direct.playstation.com/en-gb/accessories/controllers-and-remotes) |
| Z8 | 《羊蹄山之魂》黑色限定版 | [dualsense-z8.webp](../assets/gamepads/dualsense-z8.webp) | [PlayStation Direct](https://direct.playstation.com/en-gb/accessories/controllers-and-remotes) |
| ZA | 《战神》20 周年纪念版 | [dualsense-za.webp](../assets/gamepads/dualsense-za.webp) | [PlayStation Direct](https://direct.playstation.com/en-gb/accessories/controllers-and-remotes) |
| ZB | Icon Blue 限定版 | [dualsense-zb.webp](../assets/gamepads/dualsense-zb.webp) | [PlayStation Direct](https://direct.playstation.com/en-gb/accessories/controllers-and-remotes) |
| ZC | 《宇宙机器人》欢欣限定版 | [dualsense-zc.png](../assets/gamepads/dualsense-zc.png) | [MediaMarkt](https://www.mediamarkt.at/de/product/_sony-dualsenser-wireless-controller-astro-bottm-joyful-limited-edition-fur-playstation-5-mac-android-ios-pc-2047024.html) |
| ZD | 《失落星船：马拉松》限定版 | [dualsense-zd.webp](../assets/gamepads/dualsense-zd.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| ZE | 《原神》限定版 | [dualsense-ze.png](../assets/gamepads/dualsense-ze.png) | [PlayStation](https://www.playstation.com/en-us/games/genshin-impact/) |
| ZF | 《007 初露锋芒》限定版 | [dualsense-zf.webp](../assets/gamepads/dualsense-zf.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| ZH | 《侠盗猎车手 VI》黑色限定版 | [dualsense-zh.webp](../assets/gamepads/dualsense-zh.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| ZI | 《侠盗猎车手 VI》白色限定版 | [dualsense-zi.webp](../assets/gamepads/dualsense-zi.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| ZJ | 《漫威金刚狼》战斗黄限定版 | [dualsense-zj.webp](../assets/gamepads/dualsense-zj.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| ZK | 《漫威金刚狼》艾德曼合金限定版 | [dualsense-zk.webp](../assets/gamepads/dualsense-zk.webp) | [PlayStation](https://www.playstation.com/en-us/accessories/dualsense-wireless-controller/) |
| ZM | 《跑车浪漫旅》限定版 | [dualsense-zm.webp](../assets/gamepads/dualsense-zm.webp) | [PlayStation Direct](https://direct.playstation.com/en-gb/accessories/controllers-and-remotes) |
| Xbox Series X\|S | 型号示意图 | [xbox-series.webp](../assets/gamepads/xbox-series.webp) | [Microsoft](https://www.microsoft.com/en-us/d/xbox-wireless-controller/8xn59crbsqgz) |
| Xbox One S | 型号示意图 | [xbox-one-s.webp](../assets/gamepads/xbox-one-s.webp) | [RetroMagaz](https://retromagaz.com/product/dzhoystik-besprovodnoy-xbox-one-s-35mm-siniy-blue-bu-kh) |
| Xbox Elite Series 2 | 型号示意图 | [xbox-elite-2.webp](../assets/gamepads/xbox-elite-2.webp) | [Microsoft](https://www.microsoft.com/en-us/d/xbox-elite-wireless-controller-series-2/8rsn7j6375gg) |

## 只读输入检测

Xbox 的「关联手柄」页显示当前关联状态。未自动匹配时，从 USB 或蓝牙任意一条记录进入，都能选择同型号、另一种连接方式的记录。两条记录中需要一条在线、一条已断开。确认是同一只手柄后点「关联」，之后可在同一页解除关联。DualSense 按设备标识自动关联，不显示此页。

「手柄测试」页为每只在线手柄保留独立状态。在左下角的设备菜单中切换手柄或刷新设备状态。按键只更新测试读数，设备名称和图标保持不变。操作另一只手柄不会切换当前选择。输入检测无需先完成跨连接关联。

| 检测项 | 显示和判定 |
| --- | --- |
| 普通按键 | 用手柄原生标记显示面键、肩键、方向键及菜单键。显示同时按下的所有键，区分按下、持续按住和松开，斜向同时点亮两个方向 |
| 左右摇杆 | 分别画出当前位置，显示 X/Y 数值，统一为 −1～1，向右、向上为正。保留中心微小偏移，不做死区修正或校准 |
| 摇杆按下 | 单独读取 LS/RS 或 L3/R3 的按键位。推到边缘不算按下，按住摇杆时仍能看到位置变化 |
| 左右扳机 | LT/RT 或 L2/R2 各自显示 0～100% 行程。设备另有数字按键位时独立显示，允许两侧同时压下 |
| 特殊按键 | 按当前连接实际支持的字段显示。未提供的标记为「不可读」，不显示为「未按下」，不为补齐按键改变手柄模式 |

### Xbox

[GameInput 的 XboxOne 设备族](https://learn.microsoft.com/en-us/gaming/gdk/docs/reference/input/gameinput/enums/gameinputdevicefamily)覆盖 XboxGIP 和 XInputHID。USB 和蓝牙共用读取逻辑。[XUSB 的兼容 HID 接口](https://learn.microsoft.com/en-us/windows/win32/xinput/directinput-and-xusb-devices)可能把左右扳机合并为一根轴，无法还原两边同时按下的行程。

按 PnP 路径或唯一容器匹配各自的 `IGameInputDevice`。每只单独调用 [GetCurrentReading](https://learn.microsoft.com/en-us/gaming/gdk/docs/reference/input/gameinput/interfaces/igameinput/methods/igameinput_getcurrentreading)，明确指定 `GameInputKindGamepad` 和设备，用 [GetGamepadState](https://learn.microsoft.com/en-us/gaming/gdk/docs/reference/input/gameinput/structs/gameinputgamepadstate) 取得按键位、四个摇杆轴和两个扳机值。每只保留自己的读取位置，用 [GetNextReading](https://learn.microsoft.com/en-us/gaming/gdk/docs/features/common/input/overviews/input-readings) 依次处理两帧之间的变化。历史过期时重新建立当前状态，不补造按键事件。Guide 和 Share 只在系统提供[独立按键状态](https://learn.microsoft.com/en-us/gaming/gdk/docs/reference/input/gameinput/enums/gameinputsystembuttons)时显示。

当前版本从 Windows 系统目录、微软安装目录和程序目录查找 [GameInput v4 运行库](https://learn.microsoft.com/en-us/gaming/gdk/docs/features/common/input/overviews/input-agility-redistributable)，发布包未内置该运行库。桌面端检查窗口焦点，失焦或离开测试页时停止读取。

命令行进程通常不拥有前台窗口，GameInput 默认可能只返回全零。只有 `pad test` 在匹配到手柄后调用 [EnableBackgroundInput](https://docs.xbox.com/build/core-features/common/input/porting/input-porting-xinput#application-focus)，让限时测试可以收到输入。实测在注册设备通知前启用时，首帧仍可能是中立值。`pad list`、`pad inspect` 和托盘不启动输入检测。

蓝牙手柄无法初始化 GameInput，或枚举 400 毫秒后仍没有匹配的输入源时，按当前 HID 实例查找 XUSB 接口。只接受同一设备节点下的唯一接口，再核对实例 ID。驱动要求共享读写权限，Periph 仅发送 `GET_STATE` 状态查询。请求 1.1 布局时，驱动可能返回 1.3 版本号。校验 29 字节长度、兼容版本和活动状态后，读取 14 个常规按键、四个摇杆轴及独立的左右扳机。对于 [Guide 和 Share](https://github.com/Nemirtingas/OpenXinput/blob/OpenXinput1_4/src/OpenXinput.h#L369-L384)，本次检测实际收到对应按键位后才标为可用。没有可靠匹配时保留连接信息，提示输入不可用，不按玩家槽猜测归属。

### DualSense

按当前游戏手柄接口路径以共享只读方式打开，按 `InputReportByteLength` 分配缓冲，用可取消的 [ReadFile](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/obtaining-hid-reports) 接收输入。根据总线、报告 ID 和实际长度选择布局。下表偏移从报告 ID 所在的 0 开始，依据[报告样本](https://github.com/nondebug/dualsense#input-reports)和 [SDL 的解析与校验](https://github.com/libsdl-org/SDL/blob/main/src/joystick/hidapi/SDL_hidapi_ps5.c#L1410-L1501)。

| 连接及报告 | 长度（字节） | LX、LY、RX、RY | L2、R2 | 按键与方向 |
| --- | --- | --- | --- | --- |
| USB `0x01` | 64 | 1～4 | 5～6 | 8～10 |
| 蓝牙简报 `0x01` | 10，可能补齐到 78 | 1～4 | 8～9 | 5～7 |
| 蓝牙增强 `0x31` | 78 | 2～5 | 6～7 | 9～11 |

第一按键字节低四位表示八向方向键，8 为中立，高四位分别为 □、×、○、△。第二字节从低到高为 L1、R1、L2、R2、Create、Options、L3、R3。第三字节低两位为 PS 和触摸板按下，完整报告的第 2 位（从 0 起）为静音键，简报不提供该键。摇杆和扳机原值均为 0～255，摇杆 Y 轴显示时反向一次。仅被动接收已经启用的增强报告，校验包尾 CRC32，丢弃校验失败、截断及未知格式的包。

### Xbox 固件与电量

蓝牙按当前手柄的地址查找在线 BLE 设备，参考 [XBatteryStatus](https://github.com/tommaier123/XBatteryStatus) 使用电池服务。直接读取电量特征 `180F/2A19` 和固件版本特征 `180A/2A26`，不采用已配对设备的离线缓存。电量只接受 0～100 的单字节值。蓝牙没有上报充电状态时，满格显示「电量已满」，其他读数显示「充电状态未知」。

USB 从 [Windows.Gaming.Input 电池报告](https://learn.microsoft.com/en-us/uwp/api/windows.gaming.input.rawgamecontroller.trygetbatteryreport) 获取充电状态及剩余容量与满电容量之比，从 [IGameControllerProvider](https://learn.microsoft.com/en-us/uwp/api/windows.gaming.input.custom.igamecontrollerprovider) 获取四段固件号。只读取设备信息，不创建自定义控制器。全零固件号、驱动版本和 USB 修订号均不作为固件版本显示。

实测换线后 Windows 有时暂不返回固件号。仅当 USB 序列号与自动关联的记录完全匹配时，允许沿用 Periph 上次从该手柄在线读到的固件号。读到新值后立即更新。电量和输入不会从上一条连接继承。

同型号有线设备和 Windows 数据源都唯一时才使用该来源。电池报告不可用或同款有线手柄无法区分时，按每只手柄的 HID 实例查询 XUSB 的 `GET_BATTERY_INFORMATION`。仅接受标准电池或可充电电池，四档电量按 [SDL 的换算](https://github.com/libsdl-org/SDL/blob/main/src/joystick/windows/SDL_xinputjoystick.c#L188-L207) 显示为约 10%、40%、70%、100%。USB 两种来源均标明估算，插线本身不代表正在充电。无法确认归属时不显示固件号。

概览电量条和「电池」页复用 DualSense 组件。有效电量保留 30 秒，刷新、断开或切换连接时重新判断。电量不可用时只显示连接状态，手柄测试保持可用。

### DualSense 固件与电量

USB 身份查询复用 Feature `0x20`。[Linux 驱动](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-playstation.c#L1100-L1109)区分内部固件构建号和更新版本。概览采用 [SDL 读取的版本字段](https://github.com/libsdl-org/SDL/blob/main/src/joystick/hidapi/SDL_hidapi_ps5.c#L409-L411)，偏移 44、45 按小端读取并保留四位十六进制，例如 `30 06` 显示为 `v0630`。蓝牙只沿用同一实体上次通过 USB 读到的版本。

连接时或手动刷新时，后台共享读取一帧状态，只解析电池字段。有效读数沿用 30 秒，离线和切换连接时清空。USB 完整报告偏移为 53，蓝牙增强报告为 54，蓝牙简报没有此字段。按 [SDL 的电量换算](https://github.com/libsdl-org/SDL/blob/main/src/joystick/hidapi/SDL_hidapi_ps5.c#L1314-L1334)，高半字节为 0 或 1 时分别表示放电和充电，低半字节给出十档区间，以中值估算百分比并限制到 100%。高半字节为 2 表示已充满。未知状态、超时或校验失败时不显示百分比。后台不为获取电量切换蓝牙模式，不解析按键和摇杆。

### 实时显示与断线

检测页在前台时逐包比较每只手柄的按键位，界面按刷新节奏显示最新轴值和当前按键。另显示最近一次按下的键，避免两帧之间完成的短按不可见。首次读取只建立基线，按住不重复触发。窗口失焦时暂停读取，清空按键状态，让摇杆和扳机归零。面板保持可见，按键卡片右上角显示「已暂停检测」。恢复焦点后自动读取当前状态，离开测试页则停止读取并清空数据。断线、换线或读取失败时只清空受影响手柄，忽略旧连接的迟到数据。输入仅保存在内存中，不写日志或配置文件。

## 在 Periph 中落地

现有 [Razer](../crates/vendor-razer/src/protocol.rs) 和 [ATK](../crates/vendor-atk/src/protocol.rs) 的 `open` 都会拒绝多个相同控制接口。[桌面导航](../src/desktop/mod.rs)原来以 `keyboard.active` 区分两类设备。保留现有键鼠协议和配置，增设一条管理全部手柄的后台队列。

| 位置 | 职责 |
| --- | --- |
| `crates/device-core/src/gamepad.rs` | 定义通用输入状态和动态设备列表。每项区分 `model_id` 和 `device_id`，包含显示名、连接方式、在线状态、身份是否确认、连接代次和错误。临时 ID 只在当前会话有效 |
| `src/platform/gamepad.rs` | 负责 Windows 接口枚举、父节点查询、设备通知和查找型号表。保持[键鼠事件处理](../src/platform.rs)不变 |
| `src/platform/gamepad/xbox.rs`、`xbox_status.rs`、`xusb.rs`、`dualsense.rs` | 按协议集中实现身份、固件、电量读取和输入解析，由同一协议的所有型号复用。每次打开接口都创建独立的读取状态，型号定义不保存任何手柄的实时数据 |
| `src/desktop/gamepad.rs` | 在独立线程调用读取逻辑，把按键变化和最新轴值分别交给通用检测页。按 `device_id` 和连接代次更新显示，不按型号分支 |
| `src/worker/gamepad.rs` | 按 `device_id` 管理动态列表和关联，禁止用 `model_id` 去重。每只手柄切换连接时独立递增代次，丢弃旧连接迟到的结果。单只读取失败只更新该项。整轮枚举失败时报告列表过期，保留上次快照 |
| [IPC](../src/ipc.rs) 和 [Agent](../src/bin/periph-agent.rs) | 增加独立的 `\\.\pipe\Periph.Gamepad.v4`，复用 `DeviceClient`、首帧和 `watch` 变更推送，保持原键鼠报文。通过同用户管道提供本次连接的接口路径和容器，供桌面匹配输入源。改名、关联和解除关联校验目标 ID 和代次 |
| [CLI](../src/bin/periph-cli.rs) | 在鼠标初始化前分流 `pad inspect`、`pad list` 和限时读取输入的 `pad test [秒数]`，总 `list` 追加手柄。优先复用后台，无后台时只读直查，不写本机绑定 |
| [桌面同步](../src/main.rs)与[设备菜单](../src/desktop/navigation.rs) | 选择和前进后退历史改为 `Mouse / Keyboard / Gamepad(id)` 加页码。手柄按只列出，选中后可查看产品名和连接状态。断线时留在原手柄的离线页，不跳到另一只 |
| [托盘浮窗](../src/bin/periph-agent/flyout.rs) | 按实体显示已登记的手柄和当前临时手柄，在线数和总数从列表计算。沿用鼠标电量图标，刷新覆盖三类设备 |

持久数据放在 `%USERPROFILE%\.periph\gamepads.json`，由后台复用[现有保存流程](../src/platform.rs)，记录本机编号、型号、上次连接方式、名称、配色码和已验证的标识对应关系。只需判等的标识存本机加盐摘要。诊断输出用代号，隐藏地址、序列号和完整路径。配置损坏时保留原文件，仍可临时识别。

身份查询不得卡住设备列表。[hidapi-rs 的 Windows Feature 读取](https://github.com/ruabmbua/hidapi-rs/blob/main/src/windows_native/mod.rs)可能无限等待。USB 身份探测使用有超时、可取消的独立 I/O，取消后等待完成再释放缓冲。超时先显示临时身份，不在每次刷新时重发。平时只推送列表变化，不持续传输按键或摇杆数据。

## 实施顺序与验收

### 已验证的范围

| 检查 | 本次结果 |
| --- | --- |
| 本机标准 DualSense 通过 USB 接入 | `054C:0CE6`，出厂色码 `ZE`，程序显示「DualSense 《原神》限定版」。×、○、方向键四个方向、L3 和 R3 均有按下和松开。两根摇杆的四个轴都覆盖 −100% 到 +100%，L2 和 R2 可同时达到 100% 并回零 |
| 拔线与蓝牙身份 | 拔线后后台保留原编号并转为离线，命令行不再列出该设备。Windows 已配对记录与 USB 的手柄标识一致，未连接时不占在线数量 |
| 同一只 DualSense 通过蓝牙接入 | 使用上次 USB 实测的隔离配置，后台与 Release 版 `pad inspect` 均认回 1 号手柄，显示「DualSense 《原神》限定版」。色码 `ZE` 来自 USB 缓存。无缓存时显示「DualSense」 |
| 有缓存和无缓存的蓝牙输入对照 | 两组均收到 ×、○、□、△、方向键四向、L1、R1、L3、R3 的按下与松开。左右摇杆四个轴均覆盖 −100% 到 +100%，L2 和 R2 可同时达到 100% 并回零 |
| 本机 GameInput v4 | 最终版模块可初始化运行库并注册设备通知，传入无法匹配的设备时在 3 秒后报告找不到输入源 |
| 两只 Xbox Series X\|S 同时读取电量和固件 | 同一轮连接中，USB `0B12` 的电池报告为 700/1000、充电中，固件为 `5.23.6.0`。蓝牙 `0B13` 的电池服务返回 100%，固件为 `5.17.3202.0`。Periph 连续三次读取结果一致。USB 的 SDL 对照读数为低电量档（约 40%），与 Windows 容量估值不同。两者都不能当作精确电量 |
| 首只 Xbox 蓝牙接入 | [SDL 3.4.22](https://github.com/libsdl-org/SDL/releases/tag/release-3.4.22) 和 Periph 均识别为 Xbox Series 系列，蓝牙 `045E:0B13`。本机 GameInput 未列出此设备，Periph 通过同一节点的 XUSB 接口读取。两边记录的 14 个常规按键按下和松开顺序一致，左右摇杆四轴均覆盖 −100% 到 +100%，LT 和 RT 均覆盖 0 到 100%，同时压到底后都归零。当时仅 SDL 读到了 Guide，后续补充的 XUSB 系统键解析已在第二只上实测 |
| 首只 Xbox 有线接入 | 后置 USB 直连保持在线。SDL 显示兼容接口 `045E:02FF`，Periph 沿设备树识别实体 `045E:0B12`，与蓝牙共用 Xbox Series X\|S 型号。SDL 与 Release 版 `pad test` 均收到 14 个常规按键的按下和松开，包括 LS 和 RS。摇杆四轴均覆盖 −100% 到 +100%，单压 RT、单压 LT 和同时压满时分别读到 `[0, 100]`、`[100, 0]`、`[100, 100]`，松开后两侧归零 |
| 第二只 Xbox 有线接入 | 与首只使用同一 USB 口，实体同为 `045E:0B12`，兼容接口为 `045E:02FF`。沿用 `xbox_series`，无需新增适配。隔离配置中首只保持离线，第二只获得独立编号。SDL 和 Periph 记录的 14 个常规按键按下和松开顺序一致，摇杆四轴正负方向的峰值绝对值均在 94%～100% 之间。LT、RT 单压及同时压满均可到 100%，松开后归零 |
| 第二只 Xbox 蓝牙接入 | `045E:0B13`，同样复用 `xbox_series`。SDL 和 Periph 均收到 14 个常规按键的按下与松开，摇杆四轴正负方向的峰值绝对值在 91%～100% 之间，LT、RT 单压和同时压满均可到 100% 并归零 |
| 第二只 Xbox 蓝牙系统键 | Periph 读到 Guide 和 Share 的按下与松开，首只未收到相应输入。本次 SDL 对照只读到 Guide。一次 Guide 短按在两边都出现两段按下状态，中间间隔约 20 毫秒。Periph 读取模块保留了这两段状态 |
| 两只 Xbox 同时使用蓝牙 | 两只均为 `045E:0B13`。第二只断开时首只保持在线，第二只重连后沿用原编号。SDL 与 Periph 同步观察到首只 A 和第二只 B 重叠约 2.2 秒，松开 A 后 B 保持约 1.3 秒。首只只有 LT、第二只只有 RT 受压。首只左摇杆向左达 −100%，第二只右摇杆向右达 +99%。两只分别回中，未观察到串台 |
| Xbox 手动关联 | 在隔离配置副本中，分别把两只在线手柄的蓝牙记录关联至各自已离线的 USB 记录。重载后 Release 版 `pad inspect` 只列出两只在线手柄，各自沿用对应的 USB 编号。`pad test` 仍能区分两只的按键、摇杆和扳机。未修改正式配置 |
| Xbox Series 自动关联 | 第一只 USB 切蓝牙时，原有两条记录合为一条。第二只蓝牙切 USB 后沿用原编号。换线恢复最初的连接方式后，仍只有两个 Xbox 编号，两只均已关联。双蓝牙分别收到 A 和 B 并按顺序释放。混接分别收到 LT 和 RT，均达到 100% 并回零。换线后两只摇杆方向相反，单独操作第二只的右摇杆与 RS 只改变第二只的读数。用合并前的配置副本冷启动和重载，也只列出两只 Xbox |
| 本机 USB 连接差异 | 首只手柄前三次接入时，USB 实体仍在，游戏手柄子接口却在约 2 秒内被移除。GameInput 和 Windows.Gaming.Input 同时检测到离线。退出 Periph 手柄读取模块后，仅用 XInput 复测，约 1.75 秒后同样离线。后置直连未复现，尚不能确定原因 |
| 离线回放 | 验证蓝牙简报、增强报告及错误校验、无色码仍有输入、跨连接恢复款式、两只同型号 Xbox 和两只同型号 DualSense 混接、独立断开，以及桌面菜单、焦点和托盘计数 |
| 仍需实机验证 | 两只 Xbox 双 USB 和有线蓝牙混接、Xbox 有线系统键、首只 Xbox 更新后的蓝牙系统键、第二只 DualSense 的两种连接、四只同时操作，以及实际桌面与托盘显示 |

当前版本通过活动 HID 游戏手柄接口识别蓝牙，通过 USB 设备树补充只有 GIP 节点的 Xbox。未匹配的接口不列入在线手柄。`pad inspect` 只输出识别成功的在线项，尚未为隐藏接口、未知型号或虚拟总线提供逐项诊断。

### 验收步骤

1. **按型号做只读探测。** 用 `periph-cli pad inspect` 查看在线设备的编号、名称、VID、物理与接口 PID、连接方式、型号、配色码、款式、临时身份和关联状态。每个实际型号选一只，完整核对 USB 与蓝牙两种连接的身份、按键和摇杆。X1、X2、D1、D2 仅为验收时区分实物的标签。
2. **完成后台和 CLI。** 用脱敏样本回放重复到达、乱序移除、无效身份、读取超时、旧代次回包和配置损坏。`pad list` 返回去重后的当前连接列表，无连接时正常返回空列表。对照无托盘直查与有托盘查询的结果。
3. **完成输入检测。** 离线回放 Xbox 的逐设备读数和 DualSense 三种布局，覆盖短按、组合键、摇杆按压、扳机同时变化、补齐的简报和损坏的报告。用全新的模拟接口和身份再接入第三只同款，验证无需新增型号定义或本机配置，三只共享一个 `model_id`、拥有三个不同的 `device_id`。给其中一只换线或注入读取错误，另两只的按键和轴值保持不变。
4. **接入桌面和托盘。** 验证手柄测试页、失焦恢复、菜单、前进后退和托盘状态。运行 `cargo test --workspace --locked`，再做下表实机验收。离线测试不能替代四只手柄的连接测试。

| 实机操作 | 通过条件 |
| --- | --- |
| 四只分别试 USB 和蓝牙，断开后保留配对 | 每次一只在线，型号和传输正确。关机后配对项不占在线数 |
| 首只适配完成后，直接接入第二只同款，再试双 USB、双蓝牙和混接 | 不改代码、不新增型号或预填配置，即可独立检测两只。交换 USB 口和开机顺序，已确认的名字跟随手柄，无法判断时仅提示确认身份 |
| 四只全有线、全蓝牙、每种型号各一只有线一只蓝牙 | Windows 提供四个有效连接时，CLI、桌面和托盘都恰好显示四只在线手柄。若系统层少一只，记录缺失的接口，该组合保留为未通过 |
| 四只分别按不同键，再同时操作 | 四份状态独立，按下和松开只改变对应手柄。短按可见、长按不重复，按住一个键再按另一个可同时显示 |
| 每只分别用 USB 和蓝牙测试双摇杆与扳机 | 两杆四方向、斜推和回中正确，能区分推杆与按下摇杆。两只扳机同时压到不同深度时分别显示 |
| 按住按键时拔线、切换页面或让窗口失焦 | 无残留按下状态，恢复后以真实读数为准。托盘不持续采集，游戏的输入映射和按键响应保持原样 |
| 只给 D1 或 X2 换线、快速插拔、关闭再开机 | 已关联的手柄不重复计数，其他三只状态不变，旧回包不覆盖新连接 |
| 重启后台、电脑睡眠唤醒、启用 Steam Input 或 DS4Windows | 已验证的关联仍有效，虚拟副本不增加实体数。物理接口被隐藏时给出可见性诊断，不猜测归属 |
| 蓝牙 DualSense 在游戏中使用时启动、刷新和退出 Periph | 原游戏仍可接收输入，手柄不被切换模式，不出现意外震动或改灯。键鼠切页、刷新和托盘功能正常 |
| 同款两只使用不同配色，分别切换 USB 和蓝牙 | 只有可靠匹配到的那一只继承其款式。无色码、查询失败时仍能查看按键与摇杆 |
