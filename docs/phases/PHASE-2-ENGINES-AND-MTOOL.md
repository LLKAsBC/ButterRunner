# 阶段 2：轻量原生引擎与 MTool 深度适配

**目标**：在不破坏现有汉化体验的前提下，为轻量引擎接入低功耗、秒开的 Linux 原生直跑；同时深度打通 **内嵌 MTool / 外置 MTool（及 LunaTranslator）/ 离线翻译文件** 三种实际使用形态，并补全日常游戏库管理体验。

**前置条件**：[阶段 1](PHASE-1-MVP.md) 核心闭环已完成并通过真机冒烟验证。

---

## 任务拆解

### 2.1 轻量原生直跑引擎（`src-tauri/src/runtime/` + `launcher/`）
将对应开源播放器按需下载到 `~/.local/share/butter-runner/runtimes/`，作为独立子进程启动，绝不静态链接进主程序。

| 引擎类型 | 对应开源原生运行时 | 启动策略要点 |
| :--- | :--- | :--- |
| RPG Maker MV / MZ | Linux x64 **NW.js** | 指向含 `package.json` 的目录（MV 常在 `www/`）；注意处理字体回退与路径大小写敏感问题（Linux ext4 区分大小写，必要时提供只读大小写兼容提示或日志检测 `404` 缺失资源） |
| RPG Maker 2000 / 2003 | **EasyRPG Player** | 通过 `--project-path <dir>` 启动；自动注入开源日/中文字体与编码参数（`--encoding 932` 或 `936`） |
| RPG Maker XP / VX / VXAce | **mkxp-z** | 自动生成最小 `mkxp.json` 配置（指向游戏目录、字体映射、缩放模式）并启动 |
| Ren'Py | 游戏自带 Linux `.sh` 或匹配版本原生 Ren'Py 运行时 | 优先检查游戏目录是否已自带 `*.sh` 可执行脚本（若有则补齐可执行权限并直接运行）；否则按 `renpy/renpy_version` 下载对应原生运行时启动 |

#### 汉化保护策略（极其重要）
> 许多已汉化的 RPG Maker / Ren'Py 游戏依赖 MTool 注入或目录内的 `TrsData.bin` / `ManualTransFile.json` 运行。如果强行切换为原生直跑，**MTool 补丁完全不会被加载，玩家会以为汉化丢了**。

- 当 `games.has_embedded_mtool == 1` 或 `has_trs_data_bin == 1` 或 `has_manual_trans == 1` 时：
  - 默认 `runner_mode` 强制保持 `proton`；
  - 在详情页“运行引擎”选择器中仍允许用户手动切到原生直跑，但切换前弹出明确中文警告：“检测到该游戏包含 MTool 汉化组件，切换为 Linux 原生直跑后将**无法加载 MTool 翻译**，确认仍要切换吗？”

### 2.2 MTool 深度适配（`src-tauri/src/mtool/`）
针对玩家真实使用场景，完整覆盖以下 **3 种形态**：

#### 形态 A：游戏文件夹内嵌 MTool（用户最常见场景）
很多整合汉化版直接把 MTool 打包在游戏目录里（例如 `Tool.exe`、`MTool.exe`、`MTool/Tool.exe`）。
- 阶段 1 扫描器已标记 `has_embedded_mtool` 与 `embedded_mtool_exe`；本阶段在此基础上提供：
  - 在游戏详情页明显展示“检测到内置 MTool 汉化工具”徽标，并自动开启“使用内置 MTool 启动”开关（`prefer_mtool_launch = 1`）。
  - **同沙盒伴随启动**：点击“带内置 MTool 启动”时，严格使用该游戏对应的**同一个 `WINEPREFIX` 与 `GE-Proton`**（通过 `umu-run` 包装一个启动脚本或在同一 Prefix 的 wineserver 会话下先后拉起），确保 MTool 能正常看到并注入游戏进程。
  - **路径转换与一键复制**：自动将游戏主程序 Linux 路径转换为 Wine 路径（如 `Z:\home\user\Games\...\Game.exe`）；若特定版本 MTool 不接受命令行直传 exe 参数，提供“启动并复制游戏路径到剪贴板”兜底，方便用户一键拖入或粘贴。
  - **架构检查**：比对内嵌 MTool 与游戏 exe 的 PE 架构（32/64 位），若发现异常配置在日志与提示中说明。

#### 形态 B：外置全局 MTool / LunaTranslator 伴随槽位
针对生肉游戏或未内嵌工具的游戏：
- 在“设置 → 外部汉化工具”中支持添加/管理多个本地工具条目（写入 `mtool_profiles` 表，支持识别 `pe_arch` 与设为默认），**不下载、不分发任何闭源翻译器本体**。
- 游戏详情页提供“启动并伴随汉化工具”按钮，支持选择具体工具条目。
- 启动前校验架构匹配（尤其 LunaTranslator HOOK 模式要求与游戏同 Prefix、同 32/64 位架构），并在同一 `WINEPREFIX` 会话中启动。
- 针对 Unity 游戏，若用户已自行下载开源 `XUnity.AutoTranslator`，提供“打开游戏插件目录 / 检查 `BepInEx` 状态”的便捷辅助入口（不主动抓取或分发闭源补丁）。

#### 形态 C：离线翻译文件（`ManualTransFile.json` / `TrsData.bin`）识别与管理
- 详情页展示检测到的 `TrsData.bin`、`ManualTransFile.json` 文件状态、大小、修改时间。
- 提供“备份翻译文件”“恢复翻译文件”操作（备份存至 `~/.local/share/butter-runner/backups/<game_id>/`）。
- 预留只读统计接口（如解析 `ManualTransFile.json` 总条目数与已翻译条目数，严格校验不破坏 `MTool_Meta_DO_NOT_REMOVE` 键），为[阶段 3](PHASE-3-AI-TRANSLATOR.md)接入“用 ButterRunner AI 翻译大脑批量翻译 `ManualTransFile.json`”留好插槽。

### 2.3 游戏库体验完善
- **封面与图标**：自动提取 `.exe` 内嵌图标（或目录内 `icon.png` / `cover.*` / `banner.*`）生成本地缩略图存入 `~/.local/share/butter-runner/covers/`，支持用户手动拖拽/选择自定义封面图。
- **筛选与搜索**：支持按标题实时搜索，按引擎类型、汉化状态（内置 MTool / 有 `TrsData.bin` / 生肉）、运行方式（Proton / 原生直跑）及自定义标签筛选。
- **独立沙盒一键切换**：在游戏详情页提供“切换到独立沙盒”按钮——默认继续复用省硬盘的共享沙盒（`shared-ja` / `shared-zh`）；遇到个别会和共享环境冲突的顽固游戏，一键创建 `prefixes/game-<id>/` 独立沙盒并复制基础字体映射。
- **按需依赖补装**：在默认折叠的“高级设置”内提供常用 `winetricks` 快捷动作（调用 `umu-run winetricks <verb>`，如 `vcrun2022`、`d3dcompiler_47`、`lavfilters`、`quartz`），并记录已执行项与实时日志。
- **游玩时长统计**：更准确地跟踪游戏子进程（以及伴随工具关闭后的主游戏进程生命周期），避免内嵌 MTool 先退出或主游戏还在跑时计时提前结束。

---

## 验收标准与测试清单

### 自动化单元测试
- **原生启动命令构建测试**：验证 `NW.js`、`EasyRPG`、`mkxp-z`、`Ren'Py` 的参数拼接、路径引用（含空格、日文/中文路径）与字体环境变量注入正确。
- **汉化保护策略测试**：构造含 `TrsData.bin` / `has_embedded_mtool` 的 RPG Maker MV 样本，验证默认推荐 `proton` 且切换原生时会触发 `requires_confirmation` 警告标记。
- **Wine 路径转换测试**：验证 `/home/user/游戏 目录/Game.exe` 准确转换为 `Z:\home\user\游戏 目录\Game.exe`。
- **`ManualTransFile.json` 解析测试**：验证能正确统计总条数与已翻译条数，忽略并保留 `MTool_Meta_DO_NOT_REMOVE`。
- **同沙盒伴随启动脚本测试**：验证生成的启动调度参数确保主游戏与 MTool 指向**完全相同**的 `WINEPREFIX` 与 `PROTONPATH`。

### 真机冒烟测试（使用用户真实样本）
1. **无汉化 RPG Maker 样本**：对比 GE-Proton 与原生 NW.js / EasyRPG / mkxp-z 启动速度与运行状态。
2. **内嵌 MTool 整合汉化样本**：验证扫入时不会把 `Tool.exe` 当成游戏；点击“带内置 MTool 启动”能在同一沙盒拉起并正常显示中文翻译。
3. **外置伴随启动测试**：配置本地外置工具后，验证目标游戏能与该工具同 Prefix 启动。
4. **独立沙盒切换测试**：验证将单款游戏从共享沙盒切到独立沙盒后正常运行，且不影响其他共享游戏。
