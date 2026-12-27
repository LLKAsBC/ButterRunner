# ButterRunner

**ButterRunner** 是一款面向 **Linux 桌面与掌机（Steam Deck / Bazzite / Arch / Fedora / Ubuntu 等）** 的开源、零配置 Windows 游戏（尤其侧重视觉小说、Galgame 与同人 RPG）智能扫描与启动器。

它不重新发明兼容层，而是站在成熟开源生态（`umu-launcher`、`GE-Proton`、`NW.js`、`EasyRPG`、`mkxp-z`、`Ren'Py`）的肩膀上，把原本繁琐的 Lutris / Bottles 手动配置流程，做成“拖进去就能玩”的傻瓜式体验。

> **当前状态**：已完成架构设计与分阶段开发文档，尚未开始代码实现。请先阅读 [docs/README.md](docs/README.md) 了解执行顺序与开发约定。

## 核心特性（规划）

- **防乱码智能解压**：自动探测 `zip / 7z / rar` 压缩包内的 `Shift-JIS (CP932)`、`GBK`、`UTF-8` 文件名编码，支持解压前预览与手动切换编码，彻底告别解压乱码。
- **自动扫描与引擎识别**：基于开放的 JSON 配方库（`recipes/*.json`）与 PE 文件头分析，自动识别 Kirikiri2/Z、RPG Maker 全系列、Ren'Py、Unity、Unreal、Wolf RPG、Tyrano、Artemis / BGI / Siglus / CatSystem2 及通用 Windows 游戏，自动过滤干扰程序（如 `unins000.exe`、内嵌 `Tool.exe`）。
- **零配置运行时管家**：按需从官方公开源下载 `umu-launcher`、`GE-Proton`、开源中日文字体及轻量原生引擎（支持代理配置与校验），默认采用共享沙盒（日区 / 中区），省硬盘且开箱即用。
- **避坑预设自动注入**：针对日区环境乱码、方块字、Kirikiri 播片黑屏等常见痛点，自动挂载对应环境变量与开源字库。
- **MTool 深度适配**：识别游戏目录内嵌的 MTool（以及 `TrsData.bin`、`ManualTransFile.json`），自动保护汉化不误切原生直跑；同时支持内嵌与外置 MTool / LunaTranslator 的同 `WINEPREFIX` 伴随启动。
- **内置带记忆与人名统一的 AI 屏幕翻译器（Wayland 原生）**：通过 `XDG Desktop Portal ScreenCast + PipeWire` 捕获单窗口画面，结合本地免费 ONNX OCR 与滑动剧情记忆、自动人名/专词词典（可锁定统一译名），支持兼容 OpenAI 格式的云端或本地大模型，并提供透明置顶字幕浮窗。

## 目标平台与范围

- **支持平台**：仅 **Linux**（x86_64 桌面发行版与 Steam Deck / Bazzite 等 Linux 掌机）。
- **明确不做**：不开发 Android 端；不造自有 Windows 兼容层或模拟器引擎；不内置、不提供、不索引任何游戏资源。

## 技术栈

- **应用外壳**：Tauri v2（Rust 后端 + React / TypeScript / Tailwind CSS 前端）
- **本地存储**：SQLite
- **分发形态**：本地构建 **AppImage**，发布至 GitHub Release

## 开源协议与合规声明

- 主程序采用 **GNU General Public License v3.0 (GPL-3.0)** 协议开源。
- 仓库与 Release **绝不包含或分发**任何受版权保护的专有组件（如微软 DLL、商业字库、RPG Maker 官方 RTP、闭源翻译软件本体或任何游戏资源）。
- 所有第三方开源运行时、字库与 OCR 模型均作为独立外部组件，由用户端从官方公开源按需下载并隔离调用。

## 文档导航

- [文档总索引与 Agent 执行指南](docs/README.md)
- [系统架构与数据结构设计](docs/ARCHITECTURE.md)
- [阶段 1：核心闭环 MVP](docs/phases/PHASE-1-MVP.md)
- [阶段 2：轻量原生引擎与 MTool 深度适配](docs/phases/PHASE-2-ENGINES-AND-MTOOL.md)
- [阶段 3：内置带记忆与人名统一的 AI 屏幕翻译器](docs/phases/PHASE-3-AI-TRANSLATOR.md)
- [阶段 4：存档托管、本地打包与开源发布](docs/phases/PHASE-4-PACKAGING-RELEASE.md)
