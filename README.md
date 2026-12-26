# AnyTips

AnyTips 是一个本地优先的 Windows 桌面秘密笔记工具：把主机、网址、账号线索、临时注意事项等零散信息保存在本机加密保险库中，支持中文与英文模糊查找，并能在同一局域网的多台电脑之间安全同步。

它不是在线密码管理器：没有云端账户、没有遥测服务，也没有服务端。主密码和明文记录不会上传，也不会在同步时发送。

## 已实现功能

- **本地加密保险库**：SQLCipher 加密数据库 + Argon2id 主密码派生 + ChaCha20-Poly1305 密钥包裹。
- **结构化记录**：支持“随手记”“主机信息”“网址/后台”三类模板，可自定义字段、标签、置顶和凭据字段。
- **凭据保护**：已保存的凭据默认只返回掩码，显式点击后才临时显示或复制；复制凭据后 30 秒会尝试清空剪贴板（仅当内容未被替换）。
- **模糊搜索**：Unicode NFKC 归一化、中文子串、英文前缀/包含、常见拼写错误容忍、多关键词全部匹配，并按标题、标签、字段、正文和更新时间综合排序。凭据值可被搜索命中，但不会出现在结果摘要中。
- **冲突解析**：基于 Automerge CRDT 合并多设备并发修改；同一字段出现不同值时进入冲突队列，由用户选择保留版本。
- **局域网同步**：空设备通过一次性 8 位配对码从已解锁主机加入；已解锁的设备也可以在“局域网同步”页用主机显示的地址与配对码加入并合并本机已有记录（合并后本机改用对方的主密码解锁，原配对设备失效）。已配对设备在同一局域网内自动发现并每约 12 秒同步，也可手动“立即同步”。断线后可自动重连；对方重启更换端口且 mDNS 不可用时，可在“已配对设备”里点击该设备的连接地址按钮，手动填写对方当前显示的监听地址后重连，无需重新配对。
- **密钥代际轮换**：修改主密码或执行“压缩并轮换密钥”会生成新代际，并尝试推送给刚刚同步成功的在线设备；接收端安装后自动锁定，需输入新主密码继续使用。
- **系统集成**：托盘图标、关闭到托盘、可自定义的全局快捷键、独立快速搜索/快速记录窗口、单实例运行。
- **本机重置**：验证当前主密码后可删除本机保险库文件，同时保留设备身份以便重新配对加入。

## 使用方式

### 首次使用

1. 启动 AnyTips，设置至少 10 个字符的主密码和设备名称。
2. 在“记录”页选择模板，记录标题、正文、标签和字段。
3. 默认用 `Ctrl+Alt+Space` 打开快速搜索，用 `Ctrl+Alt+N` 打开快速记录。可在“保险库与设置 → 全局快捷键”中点击按键后直接按下新的组合键（至少包含 Ctrl、Alt、Shift 或 Win 之一），立即生效并写入 `%LOCALAPPDATA%\AnyTips\settings.json`，托盘菜单文案同步更新。若某个组合已被其他程序占用，设置页会提示“未生效”并保留原有可用快捷键；点击“恢复默认”可回到默认组合。

全局快捷键冲突时，仍可通过托盘菜单打开对应功能。

### 两台电脑配对

1. 在已初始化并已解锁的主机上进入“局域网同步”，点击“生成配对邀请”。
2. 在另一台**尚未初始化**的电脑欢迎页展开“从已配对电脑加入”，填写主机显示的 `IP:端口` 和 8 位配对码。如果那台电脑已经初始化并解锁，也可以在它的“局域网同步”页直接选择“加入并合并”，填入相同信息；确认后本机记录会先合并进对方保险库，解锁改用对方主密码，原先配对的设备失效。
3. 新设备会通过加密通道接收（合并了本机记录的）保险库数据库和密钥包裹文件，但仍处于锁定状态。
4. 在新设备输入相同的共用主密码解锁。解锁后同步服务启动，两台设备会互相发现并同步。

配对码字符集不含 `0`、`1`、`I`、`O`，5 分钟失效且只能完成一次配对。如果两台设备无法自动发现，请确认位于同一私有网络、Windows 防火墙允许 AnyTips 访问专用网络，并放行 UDP 5353（mDNS）以及 AnyTips 的动态监听端口。也可以使用同步页显示的监听地址进行首次联网。

### 快速搜索快捷键

- `Ctrl+Alt+Space`（默认值，可在设置中改成其他组合）：打开快速搜索/复制窗口。
- `Ctrl+Alt+N`（默认值，可在设置中改成其他组合）：打开快速记录窗口。
- `↑` / `↓`：切换结果。
- `Enter`：复制记录的主字段；凭据命中或 `Ctrl+Enter` 时打开详情。
- `Ctrl+N`：在快速窗口中开始快速记录。
- `Esc`：返回、清空查询或关闭窗口。

## 数据与密钥设计

Windows 数据目录为 `%LOCALAPPDATA%\AnyTips`：

| 文件 | 用途 |
| --- | --- |
| `vault.db` | SQLCipher 加密数据库，保存密封后的 Automerge 快照 |
| `vault.meta.json` | KDF 参数、salt、随机包裹后的保险库密钥、保险库 ID 与密钥代际 |
| `device.json` | 本机设备 ID 与显示名称 |
| `device.identity.json` / `device.secret` | Noise 使用的 X25519 设备身份；私钥经 Windows 用户级 DPAPI 保护 |
| `peers.json` | 已配对设备的公钥、名称、地址、同步时间和撤销状态 |
| `settings.json` | 本机偏好设置，目前保存全局快捷键（`shortcuts.quickSearch` / `shortcuts.quickCapture`） |

主要密码学流程：

1. 主密码经 Argon2id（默认 64 MiB 内存、3 次迭代）派生 KEK。
2. 随机 256 位保险库密钥由 KEK 使用 ChaCha20-Poly1305 包裹，AAD 绑定保险库 ID 与密钥代际。
3. 保险库密钥经 HKDF 分别派生 SQLCipher 数据库密钥和同步快照加密密钥。
4. 配对使用 `Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s`；已信任重连使用 `Noise_XX` 并固定校验对端公钥。
5. 同步快照和密钥轮换包均在 Noise 通道之上再次使用当前代际派生密钥进行 AEAD 加密。

主密码本身不会被保存或发送。忘记主密码且所有设备均不可用时，没有恢复码或后台重置途径。

## 同步语义与已知边界

- 当前同步是**加密快照交换 + Automerge CRDT 合并**，不是增量消息协议。每次同步会把当前保险库快照发给对端，对端合并后返回其快照；数据量增大后同步开销会线性增加。
- 单次逻辑帧默认上限为 16 MiB，且轮换包中的数据库会做 Base64 编码。当前版本适合轻量个人知识库；保险库接近约 10 MB 时应拆分或等待后续分块传输实现。
- 修改主密码或轮换密钥前，会先同步所有当前可达的已配对设备。离线设备无法接收新代际，之后会因代际不一致而拒绝同步；应在该设备上确认本地修改已备份后执行“清空本机保险库”，再重新配对加入。
- 撤销设备只会阻止它继续与本机建立可信同步连接，**不能远程删除它已经持有的旧副本**。若撤销原因是设备丢失或泄露，应同时在仍可信的设备上修改已暴露的站点凭据并轮换主密码。
- 同步包交换的是整库快照，配对或轮换失败不会被当作成功；但网络中断时仍建议先在双端确认记录数量与最近同步时间。
- mDNS 发现依赖局域网多播和防火墙；无法发现时不影响手动输入监听地址后的同步。监听端口在每次启动时随机分配，对方重启且 mDNS 不可用时旧地址会失效，此时在“已配对设备”中点击该设备的连接地址按钮，填入对方同步页显示的监听地址即可重连；已撤销的设备不能通过此方式恢复，需要在对方清空保险库后重新配对。
- 当前构建与设备身份保护面向 Windows。代码结构可移植，但 DPAPI 身份、托盘和安装体验尚未针对 macOS/Linux 验证。
- 数据库文件本身不是可读 SQLite。侧信道、已解锁屏幕被拍摄、恶意软件读取进程内存，或 Windows 剪贴板历史保留复制过的凭据，不在本工具的防护范围内。

更详细的传输层属性见 `crates/anytips-sync/README.md`。

## 开发与构建

环境要求：

- Node.js 20+ 与 npm
- Rust stable（当前工作区使用 `edition = "2024"`）
- Windows WebView2 Runtime
- C/C++ 编译器、GNU make 与 Perl。SQLCipher 通过 `bundled-sqlcipher-vendored-openssl` 构建，首次编译 OpenSSL 会较慢。

本仓库的 `scripts/env.ps1` 按当前开发机配置了 `~/.cargo/bin`、`~/tools/w64devkit/bin`、Git Perl 与 `~/tools/perl5`，并生成 MSYS 路径兼容工具供 Windows GNU 工具链构建 OpenSSL 使用；若这些路径不存在，会依次回退到 `D:\app_install\rust`（便携 Rust，自动设置 `CARGO_HOME`/`RUSTUP_HOME`）、`D:\app_install\w64devkit`、`D:\app_install\git` 与 `D:\app_install\node`。换机器时请先调整该脚本中的工具路径，或直接设置 `PATH`、`CC`、`CXX` 和 Perl 模块路径。

PowerShell 默认执行策略可能禁止直接运行脚本，使用以下命令显式绕过：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/test.ps1
powershell -ExecutionPolicy Bypass -File scripts/build.ps1
```

也可以手动执行：

```powershell
npm.cmd install
npm.cmd run build
npm.cmd test
powershell -NoProfile -ExecutionPolicy Bypass -Command ". .\scripts\env.ps1; cargo test --workspace"
powershell -NoProfile -ExecutionPolicy Bypass -Command ". .\scripts\env.ps1; npx.cmd tauri build --no-bundle"
```

`--no-bundle` 会在 `target/release` 生成便携运行文件：`anytips.exe` 与同目录的 `WebView2Loader.dll` 必须一起保留；它不会生成 MSI/NSIS 安装包。需要安装包时，在已配置好 Tauri 打包依赖的环境中运行 `npx tauri build`。

构建完成后可以生成可直接拷贝的便携包：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package.ps1
```

输出位于 `release/AnyTips-0.2.1-win64/` 与 `release/AnyTips-0.2.1-win64.zip`，包含 `anytips.exe`、`WebView2Loader.dll` 和本说明。目标电脑需已安装 WebView2 Runtime（Windows 11 通常自带）。

## 测试范围

- `anytips-core`：初始化/解锁、错误密码、CRUD、搜索排序、静态文件无明文泄露、密钥轮换、快照合并与冲突、配对加入、代际替换和本机重置。
- `anytips-sync`：DPAPI 身份持久化、一次性配对码、Noise 握手、错误配对码/公钥拒绝、分块帧、篡改检测、注册表持久化与撤销、mDNS 基本行为。
- `anytips`：Tauri 命令接入、配对后双向合并、撤销拒绝、密钥轮换推送、接收端锁定及新密码解锁后继续同步。
- 前端：模板、API mock、凭据掩码/保留、加入配对表单和快捷窗口行为。

真实双机局域网上的 mDNS、动态端口和防火墙行为仍建议在目标网络做一次手工冒烟测试。
