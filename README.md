# ButterRunner

**ButterRunner** 是一款面向 **Linux 桌面与掌机（Steam Deck / Bazzite / Arch / Fedora / Ubuntu 等）** 的开源、零配置 Windows 游戏（侧重视觉小说、Galgame 与同人 RPG）扫描与启动器。

它不重新造兼容层，而是调用成熟开源组件（`umu-launcher`、`GE-Proton`、`NW.js`、`EasyRPG`、`mkxp-z`、`Ren'Py`），把原本繁琐的手动配置流程简化为导入即玩。

> 本软件永久免费开源（**GNU AGPL-3.0**），完整条款见 [LICENSE](./LICENSE) 与 [NOTICE](./NOTICE)。

---

## 当前进度与核心特性

### 核心特性（v0.1.0 · 阶段 1～4 已完成）
- **防乱码压缩包导入**：支持 `zip / 7z / 7z-zstd / rar / rar5` 与分卷首卷（`.001`、`.part1`）导入；自动探测 `Shift-JIS (CP932)`、`GBK`、`GB18030`、`UTF-8` 文件名编码，支持解压前预览与手动切换编码，内置常用密码本与报错折叠详情。
- **自动扫描与引擎识别**：基于开放 JSON 配方库（`recipes/*.json`）与 PE 文件头分析，识别 Kirikiri2/Z、RPG Maker 全系列、Ren'Py、Unity、Unreal、Wolf RPG、Tyrano、Artemis / BGI / Siglus 及通用 Windows 游戏，自动过滤干扰程序。
- **运行时管家**：按需从官方公开源下载 `umu-launcher`、`GE-Proton`、开源中日文字体（`Noto Sans CJK`）、轻量原生引擎（`NW.js`、`EasyRPG`、`Ren'Py SDK`）以及翻译/OCR 组件（`llama-server`、`Qwen2.5 GGUF`、`ONNX Runtime`、`NLLB-200`、`RapidOCR`）。
- **轻量原生直跑与 MTool 适配**：无汉化外挂时可切换原生引擎直跑；检测到内置 MTool 或 `TrsData.bin` / `ManualTransFile.json` 时自动保护汉化不误切；支持“游戏目录内置 MTool（自动识别或手动指定）”优先启动，并保留可选的外置伴随工具槽位与离线翻译文件 AI 批量补翻。
- **Wayland 原生 AI 屏幕翻译器**：通过 `XDG Desktop Portal ScreenCast + PipeWire` 合规捕获单个游戏窗口（严禁全屏截图工具），默认**快捷键手动触发**省 Token，支持固定双框 ROI 与**临时局部框选快译**（含日语零基础“文档解释”：假名罗马音、五十音序位与解谜线索说明）。内置三路线自由切换：OpenAI 兼容接口（云端 / 本机 AIHub）、托管本地迷你大模型（`llama-server` + GGUF）、纯 CPU 离线 ONNX 极速机翻（`NLLB-200`），配合剧情滑动记忆、可锁定人名词典、剪贴板监听与透明置顶字幕浮窗。
- **存档与翻译记忆备份恢复**：自动发现游戏存档目录，支持一键导出 `.brbackup.zip`（含存档、人名词典、可选历史记录与 ROI 配置，不含 API Key），恢复前自动留存 `pre-restore` 回滚备份并保护已锁定译名。
- **自动便携模式（兼容 AppImageDesk）**：见下方说明。

---

## 自动便携模式（对接 AppImageDesk）

ButterRunner 默认按以下优先级定位数据目录（包括 SQLite、运行时、沙盒与 WebView 缓存），不往用户主目录散落数据：

1. `--root <目录>`（命令行显式指定）
2. 环境变量 `BUTTER_RUNNER_PORTABLE_DIR`（绝对路径）
3. **AppImage 自动便携**：
   - 若同级目录存在 `appimagedesk.app.json` 或 `XDG_DATA_HOME` 已指向同级 `data/`（被 AppImageDesk 托管），直接复用该目录下的 `config/ data/ cache/ state/`，不套娃。
   - 若独立裸跑 AppImage，自动在同级目录创建同名文件夹 `ButterRunner/`，内部布局同样为 `config/ data/ cache/ state/`，后续被 AppImageDesk 整理时可无缝衔接。
4. 开发调试模式：落在仓库 `.devdata/ButterRunner/`。
5. 非 AppImage 发行二进制（无便携参数时）：回退标准 XDG 目录（`~/.config/ButterRunner`、`~/.local/share/ButterRunner`、`~/.cache/ButterRunner`、`~/.local/state/ButterRunner`）。

> 若便携目录不可写，程序会明确报错退出，不会静默回落到主目录。

---

## 从源码构建与本地打包

### 环境要求
- Node.js 20+（`npm`）
- Rust 稳定版工具链
- Tauri v2 系统依赖（`webkit2gtk-4.1`、`gtk+-3.0` 等）
- Bazzite 等不可变系统建议使用本地 `distrobox` 容器（如 `tauri-dev`）

### 常用命令
```bash
npm install
./scripts/dev-linux.sh       # 隔离开发模式（数据落 .devdata/ButterRunner/）
./scripts/build-linux.sh     # 本地构建 AppImage 并生成 .sha256 校验文件
```

如需走本地代理下载依赖：
```bash
HTTPS_PROXY=http://127.0.0.1:7897 HTTP_PROXY=http://127.0.0.1:7897 ./scripts/build-linux.sh
```

> 产物输出位于 `src-tauri/target/release/bundle/appimage/`。本项目仅本地手动打包并上传 GitHub Release。

---

## 待补美术素材清单

- `src-tauri/icons/`：当前为极简占位图标。正式图标（建议 `1024×1024` PNG）就绪后，可执行以下命令一键生成：
  ```bash
  npx tauri icon /path/to/butter-runner-icon.png
  ```

---

## 开源协议与合规声明

- 主程序遵循 **GNU Affero General Public License v3.0（[LICENSE](./LICENSE)）**，完整商标与零版权资源声明见 [NOTICE](./NOTICE)。
- 仓库与 Release 不包含也不分发任何游戏文件、微软专有 DLL、商业字体、RPG Maker 官方 RTP 或闭源翻译软件本体。
- 所有第三方开源运行时、字库与 OCR 模型均作为独立外部组件，由用户端从官方公开源按需下载并隔离调用。

## 文档导航

- [文档总索引与执行指南](docs/README.md)
- [系统架构与数据结构设计](docs/ARCHITECTURE.md)
- [阶段 1：核心闭环 MVP](docs/phases/PHASE-1-MVP.md)
- [阶段 2：轻量原生引擎与 MTool 深度适配](docs/phases/PHASE-2-ENGINES-AND-MTOOL.md)
- [阶段 3：内置带记忆与人名统一的 AI 屏幕翻译器](docs/phases/PHASE-3-AI-TRANSLATOR.md)
- [阶段 4：存档托管、本地打包与开源发布](docs/phases/PHASE-4-PACKAGING-RELEASE.md)
