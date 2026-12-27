# 阶段 1：核心闭环 MVP

**目标**：打通“拖入压缩包/选择文件夹 → 防乱码解压 → 自动扫描识别引擎与 MTool 标记 → 自动下载 `umu-launcher` + `GE-Proton` + 开源字体 → 共享沙盒一键启动游戏”的完整可用闭环。

**本阶段做完后**，用户就可以把硬盘或手机里拷过来的 Windows 游戏直接扫进来一键启动，告别 Lutris / Bottles 的繁琐配置。

## 范围边界

### 本阶段包含
- Tauri v2 + React + TS + Tailwind 项目脚手架与 GPL-3.0 `LICENSE`
- 防乱码压缩包解压（`zip / 7z / rar`）
- 文件夹递归扫描、PE32/PE32+ 识别、开放配方匹配、内嵌 MTool / 翻译文件标记（仅识别与防误入库，不做联动启动）
- 运行时下载器（`umu-launcher`、`GE-Proton`、开源中日文字体），支持代理与校验
- 默认日区/中区共享 Prefix + `umu-run` TOML 启动器 + 日志收集与中文故障提示

### 本阶段明确不做（留待后续阶段）
- 不接轻量原生直跑引擎（NW.js / EasyRPG / mkxp-z / Ren'Py，阶段 2）
- 不做 MTool 同沙盒自动伴随启动与离线翻译文件管理（阶段 2）
- 不做内置 AI 屏幕翻译器（阶段 3）
- 不做存档打包与 AppImage 最终发布脚本（阶段 4）

---

## 任务拆解

### 1.1 项目脚手架与深色 UI 基础
- 初始化 Tauri v2 + Vite + React + TypeScript + Tailwind CSS 项目结构，对齐 [ARCHITECTURE.md](../ARCHITECTURE.md) 第 2 节目录规划。
- 在仓库根目录放置正式 `GPL-3.0` 的 `LICENSE` 文件。
- 集成 SQLite（推荐 `rusqlite` bundled 或 `sqlx`），实现 `paths.rs` 自动创建 XDG 目录及 `db/` 迁移初始化（建表语句参考 ARCHITECTURE 第 4 节）。
- 基础界面骨架（左侧导航：游戏库 / 导入与扫描 / 运行时管家 / 设置）：
  - **Linux WebKitGTK 深色适配**：全局 CSS 声明 `color-scheme: dark`，对 `<select>`、`<input>` 设置 `appearance: none` 及深色 `<option>` 样式，避免出现“白底白字”控件。
  - **中文完整词组规范**：所有按钮使用完整中文词组（如“启动游戏”“导入压缩包”“扫描目录”“下载组件”“查看日志”“高级设置”），禁用单字缩写。
  - 主界面默认极简，Wine 环境变量、启动参数、Prefix 路径等放进游戏详情页默认折叠的“高级设置”面板。

### 1.2 防乱码压缩包解压引擎（`src-tauri/src/extractor/`）
**解决痛点**：日文压缩包通常采用 `Shift-JIS / CP932` 编码、中文压缩包可能采用 `GBK`，Linux 默认按 UTF-8 解压会把所有文件路径毁成乱码。

- 支持格式：`.zip`（优先纯 Rust `zip` crate 读取原始字节文件名）、`.7z`、`.rar`（优先调用系统或捆绑检测到的 `7z` / `unar` 工具；若宿主机缺少工具，明确报错提示安装或引导用户选择，**严禁静默乱码强解**）。
- **编码自动探测流程**：
  1. 先读取包内前 N 个非 ASCII 文件名的原始字节流。
  2. 检查 ZIP UTF-8 flag（bit 11）；未置位时用 `encoding_rs` + `chardetng` 评估 `UTF-8` / `Shift_JIS` / `GBK` / `GB18030` 得分。
  3. 计算启发式特征（如出现合法日文假名/常用汉字、`Data/`、`www/`、`*.xp3`、`Game.exe` 等合法关键词加权）。
  4. **预览确认**：将探测编码及解码后的目录树前 30 条返回前端弹窗预览；用户可一键切换编码（`自动探测` / `日文 Shift-JIS` / `简中 GBK` / `UTF-8`）实时刷新预览。
- **解压安全防护**：
  - 防 Zip-Slip 路径穿越（拒绝包含 `..` 或绝对路径的条目）。
  - 检查目标磁盘剩余空间；先解压至目标同分区临时目录，全部成功后原子重命名。
  - 解压完成后自动把新目录送入扫描器识别并弹窗提示是否加入游戏库。

### 1.3 智能扫描器与引擎/PE 识别器（`src-tauri/src/scanner/` + `recipes/`）
- 创建基础 `recipes/*.json` 文件：`schema.json`、`kirikiri.json`、`rpgm_mv_mz.json`、`rpgm_rgss.json`、`rpgm_2000_2003.json`、`renpy.json`、`unity.json`、`unreal.json`、`wolf_rpg.json`、`tyrano.json`、`artemis_bgi_siglus.json`、`generic_win.json`。
- **递归扫描与游戏边界切分**：
  - 用户添加总目录（如 `~/Games/Gal`），递归扫描但遇到已判定为单个游戏根目录的文件夹时停止继续下钻其内部子目录（避免把 `plugin/`、`MTool/`、`www/` 误当成子游戏）。
- **PE 文件头解析**（纯 Rust，如 `goblin` 或轻量解析器）：
  - 准确区分 `x86`（PE32）与 `x64`（PE32+），提取基础版本信息/产品名（如可读取）。
- **内嵌 MTool 与汉化特征侦测（关键）**：
  - 即使阶段 1 暂不做伴随启动，扫描器**必须**准确识别并写入 `games` 表标记位：
    - 目录中存在 `Tool.exe`、`MTool.exe`、`MTool/`、`MTool.app/` 或 `mtool_config*` → 置 `has_embedded_mtool = 1` 并记录 `embedded_mtool_exe`，同时**排除该 exe 作为游戏主程序候选**。
    - 存在 `TrsData.bin` → 置 `has_trs_data_bin = 1`。
    - 存在 `ManualTransFile.json` → 置 `has_manual_trans = 1`。
  - 存在上述任一汉化标记时，`detected_locale` 默认倾向 `zh_CN.UTF-8`（或在日志提示保留原日区兼容性，待样本验证后调优）并标记“检测到汉化组件”。
- **主程序 exe 候选打分**：
  - 按 `recipes/*.json` 的 `ignore_globs` 过滤 `unins*.exe`、`*setup*.exe`、`UnityCrashHandler*.exe`、`vc_redist*.exe`、`dxwebsetup.exe`、`Tool.exe`、`MTool*.exe` 等。
  - 结合 `prefer_exact`（如 `Game.exe`）、文件体积、是否与目录名接近、位于游戏根目录层级等因素排序，默认选最高分，并把其余候选 exe 列表留给用户手动改选。
- **默认区域推断**：结合文件名/目录名编码、存在汉化补丁标记、常见日文/中文资源特征文件推断 `ja_JP.UTF-8` 或 `zh_CN.UTF-8`。

### 1.4 运行时下载管家（`src-tauri/src/runtime/`）
- **管理对象（阶段 1）**：
  - `umu-launcher`（提供 `umu-run`）
  - `GE-Proton`（从 `GloriousEggroll/proton-ge-custom` GitHub Release 拉取最新稳定版 `.tar.gz`）
  - 开源中日文字体（如 `Noto Sans CJK SC` / `Noto Sans CJK JP`）
- **下载能力要求**：
  - 支持读取与配置 `HTTPS_PROXY`（可在设置页填入如 `http://127.0.0.1:7897`，同时支持默认直连）。
  - 流式下载至 `~/.cache/butter-runner/downloads/`，通过 Tauri Event 向前端推送实时进度、下载速度、剩余大小。
  - 校验 GitHub Release 提供的 SHA-256 / SHA-512 摘要；校验失败立即终止并报错，严禁继续解压。
  - 原子解压至 `~/.local/share/butter-runner/runtimes/<id>/`（或 `fonts/`），并写入 SQLite `runtimes` 表。
  - 首次尝试启动游戏时若缺失 `umu-launcher`、`GE-Proton` 或字体，弹出友好提示框一键触发下载，无需用户自己找网站。

### 1.5 共享沙盒与 `umu-run` TOML 启动器（`src-tauri/src/launcher/`）
- **默认共享沙盒**：
  - 维护两个默认共享 Prefix：`shared-ja`（`ja_JP.UTF-8`）和 `shared-zh`（`zh_CN.UTF-8`）。
  - Prefix 初始化完成后，将 `~/.local/share/butter-runner/fonts/` 下的开源中日文字体链接进 `drive_c/windows/Fonts/`，并写入基础字体替代注册表项（如避免日文游戏缺 MS Gothic 变方块字）。
- **TOML 配置生成与启动**：
  - 为每次启动在运行时缓存目录生成 `umu-run` TOML 配置（参考 `umu-run --config` 规范），设置 `exe`、`prefix`、`proton` 与 `[env]`：
    - 注入 `LC_ALL`、`LANG`（按 `game.detected_locale`）。
    - 合并 `recipes/<engine>.json` 中的 `proton_preset.env`（如 Kirikiri 的 `PROTON_AUDIO_CONVERT=0` 等）。
    - 最后合并 `game.env_overrides_json`（用户高级设置优先级最高）。
- **进程管理与故障诊断**：
  - 实时捕获 `stdout` / `stderr` 写入 `~/.local/share/butter-runner/logs/<game_id>-<timestamp>.log`（轮转保留最近 5 份）。
  - 检测进程状态（运行中 / 已退出 / 异常退出），记录 `last_played_at` 与基础 `play_time_seconds`。
  - 常见错误特征映射（如缺失 `fuse`、找不到 32 位 Vulkan 驱动、容器初始化失败、路径含损坏编码），在退出异常时弹出通俗中文原因提示及“打开日志”按钮。

---

## 核心 Tauri Command 契约草案

后端暴露给前端的命令命名保持清晰、类型化（Rust 结构体均派生 `serde::Serialize / Deserialize`）：

- `preview_archive(archive_path: String, encoding_override: Option<String>) -> ArchivePreview`
- `extract_archive(archive_path: String, dest_dir: String, encoding: String) -> ExtractResult`
- `scan_directory(root_path: String, recursive: bool) -> ScanSummary`
- `list_games(filter: GameFilter) -> Vec<GameSummary>`
- `get_game_detail(game_id: String) -> GameDetail`
- `update_game_config(game_id: String, patch: GameConfigPatch) -> GameDetail`
- `list_available_runtimes() -> Vec<RemoteRuntimeInfo>`
- `list_installed_runtimes() -> Vec<InstalledRuntime>`
- `install_runtime(runtime_id: String) -> ()`（进度走 `runtime://progress` 事件）
- `launch_game(game_id: String) -> LaunchHandle`（状态与日志走 `game://status` / `game://log` 事件）
- `stop_game(game_id: String) -> ()`
- `get_settings() / update_settings(patch) -> AppSettings`

---

## 验收标准与测试清单

### 自动化单元测试（精准覆盖本阶段模块）
- **编码探测测试**：构造包含 `Shift-JIS`、`GBK`、`UTF-8` 日/中文文件名的测试 ZIP 样本，验证探测准确率与 Zip-Slip 拦截。
- **扫描与配方匹配测试**：构造模拟目录树（Kirikiri `.xp3`、RPGM MV `www/js/rpg_core.js`、RPGM MZ、Ren'Py、Unity、Wolf RPG、通用 `.exe`），验证：
  - 引擎分类准确；
  - `unins000.exe` / `Tool.exe` / `MTool.exe` 被正确过滤，不作为游戏主程序；
  - `has_embedded_mtool` / `has_trs_data_bin` / `has_manual_trans` 标记准确；
  - 停止向游戏内部子目录重复下钻。
- **PE 解析测试**：验证能正确区分测试用 32 位 / 64 位 PE 文件头，损坏文件不 panic。
- **TOML 生成与环境合并测试**：验证环境变量优先级为 `用户覆盖 > 引擎配方 > 默认区域`，Kirikiri 预设键完整。
- **编译检查**：`cargo check`、`cargo test`（针对本阶段新增用例）、`npm run build` 全部通过且无关键错误。

### 真机冒烟测试（待用户上传硬盘/手机真实样本后执行）
1. 至少用 1 个日文 `Shift-JIS` 编码压缩包验证防乱码预览与解压。
2. 在未预先配置任何 Wine/Proton 的状态下，验证 ButterRunner 能自动拉取 `umu-launcher`、`GE-Proton` 与开源字体。
3. 至少验证 3～5 款不同引擎的真实游戏样本可从界面一键启动，无方块字乱码，记录异常样本的日志用于完善 `recipes/*.json`。
4. 确认界面在 Linux WebKitGTK 深色模式下无“白底白字”下拉框/输入框，且无单字缩写按钮（视觉效果交用户拍板）。
