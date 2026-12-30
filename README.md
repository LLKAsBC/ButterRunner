# ButterRunner

**ButterRunner** 是一款面向 **Linux 桌面与掌机（Steam Deck / Bazzite / Arch / Fedora / Ubuntu 等）** 的开源 Windows 游戏启动器，重点面向视觉小说、Galgame 与同人 RPG。

它不重新造兼容层，而是调用 `umu-launcher`、`GE-Proton`、`NW.js`、`EasyRPG`、`mkxp-z`、`Ren'Py` 等成熟开源组件，把防乱码解压、缺字修复、MTool 伴随启动、Wayland 屏幕翻译和存档备份放进一个轻量的桌面应用里。

> 本软件永久免费开源（**GNU AGPL-3.0**），官方唯一仓库：`https://github.com/LLKAsBC/ButterRunner`。如果你在非官方渠道付费购得本软件，请申请退款并从官方仓库获取免费版本。

---

## 核心功能

- **防乱码压缩包导入**：支持 `zip / 7z / 7z-zstd / rar / rar5` 与分卷首卷（`.001`、`.part1`、`.part01`）。自动探测 `Shift-JIS (CP932)`、`GBK`、`GB18030`、`UTF-8` 文件名编码，解压前可预览并手动切换编码；内置常用解压密码本，报错信息折叠展示。
- **自动扫描与引擎识别**：基于开放 JSON 配方库（`recipes/*.json`）与 PE 文件头分析，识别 Kirikiri2/Z、RPG Maker 全系列、Ren'Py、Unity、Unreal、Wolf RPG、Tyrano、Artemis / BGI / Siglus 及通用 Windows 游戏，自动过滤卸载程序和辅助工具。
- **零配置运行时管家**：按需从官方公开源下载 `umu-launcher`、`GE-Proton`、开源中日文字体（`Noto Sans CJK`）、轻量原生引擎（`NW.js`、`EasyRPG`、`Ren'Py SDK`）以及翻译与 OCR 组件（`llama-server`、`Qwen2.5 GGUF`、`ONNX Runtime`、`NLLB-200`、`RapidOCR`），支持代理配置与哈希校验。
- **轻量原生直跑与 MTool 适配**：无汉化外挂时可切换原生引擎直跑；检测到内置 MTool 或 `TrsData.bin` / `ManualTransFile.json` 时自动保护汉化不误切。游戏详情页优先支持游戏目录内置 MTool（自动识别或手动指定），同时保留外置伴随工具槽位与离线翻译文件 AI 批量补翻。
- **Wayland 原生 AI 屏幕翻译器**：通过系统 `XDG Desktop Portal ScreenCast + PipeWire` 授权捕获单个游戏窗口（不调用全屏截图工具）。默认**快捷键手动触发**，平时不耗 Token；支持固定双框 ROI 与**临时局部框选快译**（遇到孤立假名如 `あ/い/う` 或解谜海报时提供罗马音、五十音位与线索说明）。内置三路线自由切换：
  1. **OpenAI 兼容接口**：对接 DeepSeek / Gemini / 中转站，或本机 Ollama / llama.cpp 服务；
  2. **托管本地迷你大模型**：`llama-server` + GGUF，可选强制纯 CPU（0 显存）；
  3. **纯 CPU 离线 ONNX 极速机翻**：`NLLB-200` 量化模型直译（0 显存），自动保留词典人名与五十音假名速查。
- **存档与翻译记忆备份**：自动定位游戏存档，支持导出 `.brbackup.zip`（含存档、人名词典、可选历史记录与识别框配置，不含 API Key）。恢复前先预览清单并自动留存 `pre-restore` 回滚备份，不会覆盖已锁定的译名。
- **标准 Linux XDG 目录**：配置、数据库、运行时、沙盒与 WebView 缓存统一遵循 XDG Base Directory 规范（`~/.config/ButterRunner`、`~/.local/share/ButterRunner`、`~/.cache/ButterRunner`、`~/.local/state/ButterRunner`）。如需便携隔离，可交由 **AppImageDesk** 等外部管理器通过标准 `XDG_*_HOME` 环境变量重定向。

---

## 简明使用教程

### 第 1 步：下载与启动
从 **[Releases](https://github.com/LLKAsBC/ButterRunner/releases)** 下载 `ButterRunner_1.0.0_amd64.AppImage`（可同时下载 `.sha256` 校验完整性）：

```bash
chmod +x ButterRunner_1.0.0_amd64.AppImage
./ButterRunner_1.0.0_amd64.AppImage
```

数据目录严格遵循 Linux XDG Base Directory 规范：
- 默认位于 `~/.config/ButterRunner`（配置）、`~/.local/share/ButterRunner`（数据库、运行时、沙盒与 WebView 缓存）、`~/.cache/ButterRunner`（缓存）与 `~/.local/state/ButterRunner`（状态）；
- 如需便携化隔离，可将 AppImage 交给 **AppImageDesk** 等外部工具管理——它们通过设置标准 `XDG_CONFIG_HOME` / `XDG_DATA_HOME` / `XDG_CACHE_HOME` / `XDG_STATE_HOME` 环境变量即可把所有数据收拢进指定目录。

### 第 2 步：导入压缩包或扫描游戏目录
- 左侧进入 **「导入与扫描」**：
  - **压缩包导入**：选择 `zip / 7z / rar` 或分卷第一卷（如 `.7z.001`、`.part1.rar`），先预览包内文件名；若出现乱码，在下拉框切换 `Shift-JIS` / `GBK` / `UTF-8` 后再解压。遇到加密包可先在 **「设置 → 常用解压密码本」** 添加常用密码，导入时会自动按命中次数尝试。
  - **扫描已有目录**：选择存放游戏的目录，点击扫描即可自动识别引擎、主程序、日区/中区环境、封面图标与 MTool 特征。

### 第 3 步：安装运行组件并启动游戏
- 若网络访问 GitHub 缓慢，请先在 **「设置 → 网络代理」** 选择「自定义代理地址」（例如 `http://127.0.0.1:7897`）并保存。
- 在 **「游戏库」** 点开任意游戏，点击 **「启动游戏」**；首次启动若缺少 `umu-launcher`、`GE-Proton` 或 `Noto Sans CJK` 字体，会弹出提示窗，点击 **「一键下载并启动」** 即可自动拉取校验并运行（也可以随时切到 **「运行时管家」** 查看详细进度或按需下载其他引擎）。
- 默认使用共享沙盒（日区 / 中区），节省硬盘空间。如果某款游戏需要单独安装 VC++ 或影音解码器，可展开详情页底部的 **「高级设置」**，切换到独立沙盒后再执行 `winetricks`。

### 第 4 步：使用 MTool 与轻量原生直跑
- **汉化整合包（带内置 MTool）**：在游戏详情页的 **「MTool 与汉化管理」** 中，游戏目录内置 MTool 排在第一位。若程序改过名字未自动识别，点击 **「手动指定目录内 MTool」** 选择文件夹里的 `.exe` 即可，支持勾选默认启动时同沙盒伴随启动。
- **外置公用工具（可选）**：仅当游戏目录内没有内置工具、想共用你自备的 MTool / LunaTranslator 时，才需要到 **「设置 → 外部汉化工具」** 添加路径。
- **原生直跑（无汉化外挂时推荐）**：RPG Maker MV/MZ、2000/2003、XP/VX/VXAce、Ren'Py 游戏在详情页可切换对应 Linux 原生引擎（`NW.js`、`EasyRPG`、`mkxp-z`、`Ren'Py`），启动更快更省电。若游戏含汉化补丁，切换时会弹出保护提醒，防止汉化失效。
- **离线翻译文件**：若游戏目录含 `ManualTransFile.json` 或 `TrsData.bin`，可在详情页备份/恢复，或使用 AI 批量补翻未完成条目（翻前自动备份，保留 `MTool_Meta_DO_NOT_REMOVE` 元数据键）。

### 第 5 步：使用 Wayland AI 屏幕翻译器
1. **选择翻译引擎**（前往 **「设置 → AI 翻译引擎」**）：
   - **路线 C · OpenAI 兼容接口**：填入云端 API（DeepSeek / Gemini / OpenAI / 中转站）或本机服务（Ollama / llama.cpp）的 Base URL、模型名与 API Key（密钥优先存入系统钥匙串，无桌面钥匙串时回退为 `0600` 权限本地文件，绝不写入日志）。
   - **路线 A · 托管本地迷你大模型**：到 **「运行时管家」** 下载 `llama-server`（推荐纯 CPU 版，0 显存）和迷你 GGUF 模型（也可在设置页直接选硬盘已有的 `.gguf` 文件），勾选强制纯 CPU 即可离线运行，不与 3D 游戏抢显存。
   - **路线 B · 纯 CPU 离线 ONNX 极速机翻**：到 **「运行时管家」** 下载 `ONNX Runtime` 与 `NLLB-200` 离线模型包，0 显存直译，配合词典人名占位符与五十音速查。
2. **授权窗口与框选识别区域**：
   - 屏幕识别同样依赖 `ONNX Runtime` 与 **「运行时管家」** 中的 `RapidOCR 日语 PP-OCRv4`（约 15 MB）；也可在局部快译时勾选交给视觉大模型直接识图。
   - 在游戏详情页点击 **「授权捕获游戏窗口」**，在系统弹窗中选择单个游戏窗口。
   - 点击 **「配置识别区域」**，拖出 **「台词框（必选）」** 与 **「说话人框（可选）」** 并保存（按窗口比例记录，缩放或全屏不偏移）。
3. **日常省 Token 翻译与局部快译**：
   - 点击 **「打开透明字幕浮窗」**，可调节字号、背景暗度、双语对照、文档解释与鼠标穿透。
   - 默认模式为 **快捷键手动触发**（`Ctrl+Shift+T` 翻译当前台词、`Ctrl+Shift+S` 打开局部快译；若桌面环境未允许全局快捷键，可直接点浮窗按钮触发）。
   - 遇到海报、黑板、菜单或单独的假名（如 `あ / い / う`），点 **「局部快译」** 临时拖框，不会覆盖固定台词框，也不混入正常剧情记忆，并在译文下方展示罗马音、五十音位与解谜线索说明。
   - 在浮窗或详情页的 **「人名与词典」** 面板里手动修改并锁定的译名，后续不会被 AI 覆盖。如果游戏配合了文本 Hook 工具复制到剪贴板，也可以直接开启 **「剪贴板监听」**。

### 第 6 步：备份与恢复存档及翻译记忆
- 在游戏详情页的 **「存档与翻译记忆备份」** 卡片中，可查看自动发现的存档目录（也可手动补充）。
- 点击 **「导出备份包」** 生成 `.brbackup.zip`（保存在数据目录的 `backups/` 下，默认 `~/.local/share/ButterRunner/backups/`，不含 API Key 与游戏本体）。
- 更换设备或回档时点击 **「从备份包恢复」**，先预览清单再确认；恢复前会自动保留一份 `pre-restore` 回滚备份，且不会覆盖你已锁定的词典译名。

---

## 常见问题

- **启动游戏提示找不到 Python `encodings` 或运行时报错怎么办？**
  ButterRunner 已在启动子进程前自动清理 AppImage 注入的 `PYTHONHOME`、`PYTHONPATH` 等环境变量。若仍报错，请打开详情页底部「运行日志与排查」查看日志末行。
- **为什么某些游戏首次启动会拉取 Steam Linux Runtime？**
  使用 `GE-Proton` 时，底层调度器 `umu-launcher` 首次运行会自动准备开源的 Steam Linux Runtime 容器（只需一次，之后复用）。
- **Wayland 下「鼠标点击穿透」没有生效？**
  不同桌面合成器对穿透的支持程度不同；若不支持，程序会给出温和提示并保留普通悬浮模式，不影响拖动与使用。

---

## 从源码构建与本地打包

### 环境要求
- Node.js 20+（`npm`）
- Rust 稳定版工具链
- 系统开发依赖：`webkit2gtk-4.1`、`gtk+-3.0`、`pipewire-devel` 等
- Bazzite 等不可变系统建议使用本地 `distrobox` 容器（如 `tauri-dev`）

### 常用命令
```bash
npm install
python3 scripts/validate-recipes.py   # 校验引擎配方库
./scripts/dev-linux.sh                # 开发调试（通过 XDG_*_HOME 隔离到 .devdata/）
./scripts/build-linux.sh              # 本地构建 AppImage 并生成 .sha256 校验文件
```

如需走本地代理下载依赖：
```bash
HTTPS_PROXY=http://127.0.0.1:7897 HTTP_PROXY=http://127.0.0.1:7897 ./scripts/build-linux.sh
```

> 产物输出位于 `src-tauri/target/release/bundle/appimage/`。本项目仅本地手动打包并上传 GitHub Release。

---

## 待补美术素材清单

- `src-tauri/icons/`：当前为极简占位图标。正式图标（建议 `1024×1024` PNG）就绪后，可执行以下命令一键生成各尺寸图标：
  ```bash
  npx tauri icon /path/to/butter-runner-icon.png
  ```

---

## 开源协议与合规声明

- 主程序遵循 **GNU Affero General Public License v3.0（[LICENSE](./LICENSE)）**，反倒卖、商标与零版权资源声明见 [NOTICE](./NOTICE)，完整第三方依赖与按需下载组件许可清单见 [THIRD_PARTY_LICENSES.md](./THIRD_PARTY_LICENSES.md)。
- 仓库与 Release 不包含也不分发任何游戏文件、微软专有 DLL、商业字体、RPG Maker 官方 RTP 或闭源翻译软件本体。
- 所有第三方开源运行时、字库与模型均由用户端从官方公开源按需下载并隔离调用。

## 相关文档

- [贡献指南（含新增引擎配方说明）](CONTRIBUTING.md)
- [架构与数据结构说明](docs/ARCHITECTURE.md)
- [开发文档总索引](docs/README.md)
