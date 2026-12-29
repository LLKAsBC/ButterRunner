# ButterRunner 系统架构与数据结构设计

本文档定义 ButterRunner 的整体分层架构、目录约定、XDG 存储布局、SQLite 数据表结构、引擎识别配方（`recipes/*.json`）规范以及外部开源组件清单。

## 1. 总体分层架构

```text
+-----------------------------------------------------------------------+
|                       React + TypeScript + Tailwind                   |
|  主窗口: 游戏库 / 导入与扫描 / 游戏详情 / 运行时管家 / 设置           |
|  辅助窗口: 透明置顶 AI 字幕浮窗 / 框选 ROI 配置遮罩（独立 Webview）   |
+-----------------------------------+-----------------------------------+
                                    | Tauri v2 IPC (invoke / events)
+-----------------------------------v-----------------------------------+
|                         Rust Core (src-tauri)                         |
|  +--------------+  +--------------+  +--------------+  +-----------+  |
|  |  extractor   |  |   scanner    |  |   runtime    |  | launcher  |  |
|  | 防乱码解压    |  | 识别/PE/MTool|  | 下载/校验/代理|  | 沙盒与调度 |  |
|  +--------------+  +--------------+  +--------------+  +-----------+  |
|  +--------------+  +--------------+  +-----------------------------+  |
|  |    mtool     |  |  translator  |  |       db (SQLite)           |  |
|  | 伴随/路径/备份|  | 捕获/OCR/LLM |  |  游戏/词典/记忆/前缀/配置     |  |
|  +--------------+  +--------------+  +-----------------------------+  |
+----+-------------------------------+-------------------------------+--+
     | SQLite / JSON / TOML          | 独立子进程调用（GPL 隔离边界）
     v                               v
+----------------------------+  +----------------------------------------+
|  XDG 用户数据与配方库       |  |  外部开源运行时 & 用户自备工具          |
|  ~/.local/share/           |  |  - umu-run + GE-Proton (+ SLR 容器)    |
|    ButterRunner/           |  |  - NW.js / EasyRPG / mkxp-z / Ren'Py   |
|  ~/.config/ButterRunner/   |  |  - 开源中日文字体 (Noto Sans CJK 等)    |
|  ~/.cache/ButterRunner/    |  |  - ONNX OCR 模型 (RapidOCR/Manga-OCR)  |
|  recipes/*.json            |  |  - 用户本地 MTool / LunaTranslator     |
+----------------------------+  +----------------------------------------+
```

### 架构关键决策
- **低内存占用**：相比 Electron，Tauri v2 复用系统 WebKitGTK，待机与后台驻留时大幅减少内存消耗，把资源留给游戏和本地 OCR。
- **AGPL 边界清晰**：所有外部运行时（`GE-Proton`、`NW.js`、`EasyRPG`、`mkxp-z`、`Ren'Py`）均放在当前数据目录 `runtimes/`（便携模式下为 `<portable_root>/data/runtimes/`，标准 XDG 下为 `~/.local/share/ButterRunner/runtimes/`），通过标准命令行子进程调度，不与主程序二进制静态链接。
- **配方数据驱动**：引擎指纹、忽略 exe 规则、默认环境变量与播片修复预设全部外置在 `recipes/*.json`，便于社区提 PR 扩展，无需重编主程序。

## 2. 推荐项目目录结构

```text
ButterRunner/
├── LICENSE                         # AGPL-3.0 协议全文
├── NOTICE                          # 反倒卖、商标与零版权资源声明
├── THIRD_PARTY_LICENSES.md         # 依赖与按需下载组件许可清单（阶段 4 完善）
├── README.md
├── CONTRIBUTING.md                 # 社区配方贡献指南（阶段 4 添加）
├── .gitignore
├── docs/
│   ├── README.md
│   ├── ARCHITECTURE.md
│   └── phases/
│       ├── PHASE-1-MVP.md
│       ├── PHASE-2-ENGINES-AND-MTOOL.md
│       ├── PHASE-3-AI-TRANSLATOR.md
│       └── PHASE-4-PACKAGING-RELEASE.md
├── recipes/                        # 开放引擎识别与避坑配方库
│   ├── schema.json                 # JSON Schema 校验定义
│   ├── kirikiri.json
│   ├── rpgm_mv_mz.json
│   ├── rpgm_rgss.json
│   ├── rpgm_2000_2003.json
│   ├── renpy.json
│   ├── unity.json
│   ├── unreal.json
│   ├── wolf_rpg.json
│   ├── tyrano.json
│   ├── artemis_bgi_siglus.json
│   └── generic_win.json
├── scripts/
│   ├── build-appimage.sh           # 本地 AppImage 打包脚本（阶段 4）
│   └── validate-recipes.py         # recipes JSON Schema 校验脚本（阶段 4）
├── src/                            # React + TypeScript 前端
│   ├── main.tsx
│   ├── App.tsx
│   ├── styles/
│   │   └── index.css               # 含 color-scheme: dark 及 GTK 控件修正
│   ├── components/                 # 通用 UI 组件（完整中文词组）
│   ├── pages/
│   │   ├── LibraryPage.tsx         # 游戏库与筛选
│   │   ├── GameDetailPage.tsx      # 详情、运行方式、MTool、词典、高级折叠
│   │   ├── ImportPage.tsx          # 防乱码解压与目录扫描
│   │   ├── RuntimesPage.tsx        # 运行时与 OCR 模型管理
│   │   └── SettingsPage.tsx        # 代理、外置汉化工具、AI 接口、全局默认项
│   ├── overlay/                    # 阶段 3 独立透明置顶字幕浮窗与框选页
│   ├── lib/                        # IPC 封装、类型定义、工具函数
│   └── stores/                     # 状态管理（Zustand 或 React Context）
└── src-tauri/                      # Rust 后端
    ├── Cargo.toml
    ├── tauri.conf.json
    └── src/
        ├── main.rs
        ├── lib.rs
        ├── error.rs                # 统一错误类型与面向用户的中文提示
        ├── paths.rs                # XDG 目录解析与初始化
        ├── db/                     # SQLite 连接池、迁移与 DAO
        ├── extractor/              # zip/7z/rar 编码探测与安全解压
        ├── scanner/                # 递归扫描、PE 解析、配方匹配、MTool 侦测
        ├── runtime/                # GitHub Release 拉取、校验、原子解压、代理
        ├── launcher/               # Prefix 管理、TOML 生成、进程监控、日志
        ├── mtool/                  # 阶段 2：内嵌/外置伴随启动、Z: 路径转换、备份
        ├── translator/             # 阶段 3：Portal 捕获、ROI/差分、ONNX OCR、LLM 记忆与词典
        └── backup/                 # 阶段 4：存档与翻译记忆打包导出/恢复
```

## 3. XDG 运行数据目录规划

遵循 **AppImage 自动便携优先**（兼容 AppImageDesk，`<portable_root>/{config,data,cache,state}/`，WebView 缓存位于 `data/webview/`），非 AppImage 发行版回退 Linux XDG Base Directory 规范，不向 AppImage 只读挂载点写入数据：

| 路径 | 用途 | 清理安全性 |
| :--- | :--- | :--- |
| `~/.config/ButterRunner/config.toml` | 轻量启动配置（如窗口状态、代理覆盖） | 需保留 |
| `~/.local/share/ButterRunner/butter.db` | 主 SQLite 数据库（游戏库、词典、记忆、设置） | 需备份 |
| `~/.local/share/ButterRunner/recipes/` | 用户自定义/覆盖的本地配方（优先于内置 `recipes/`） | 需保留 |
| `~/.local/share/ButterRunner/runtimes/` | 下载的 `umu-launcher`、`GE-Proton`、`NW.js`、`EasyRPG`、`mkxp-z`、`Ren'Py` | 可重下 |
| `~/.local/share/ButterRunner/fonts/` | 下载的开源中日文字体（挂载/链接进 Prefix） | 可重下 |
| `~/.local/share/ButterRunner/models/ocr/` | 下载的 ONNX OCR 模型文件（阶段 3） | 可重下 |
| `~/.local/share/ButterRunner/prefixes/shared-ja/` | 默认日区共享 WINEPREFIX | 含部分游戏存档，删除前预警 |
| `~/.local/share/ButterRunner/prefixes/shared-zh/` | 默认中区共享 WINEPREFIX | 含部分游戏存档，删除前预警 |
| `~/.local/share/ButterRunner/prefixes/game-<id>/` | 切换为独立沙盒的游戏 Prefix | 含存档，删除前预警 |
| `~/.local/share/ButterRunner/covers/` | 提取的图标与用户自定义封面图 | 需保留 |
| `~/.local/share/ButterRunner/logs/` | 每次启动游戏的运行时日志（按游戏轮转保留最近 N 份） | 可清理 |
| `~/.cache/ButterRunner/downloads/` | 下载临时包与断点文件（完成后原子移动并清理） | 可清理 |
| `~/.cache/ButterRunner/extract-tmp/` | 解压临时校验目录 | 可清理 |

> **安全边界**：`config/`（或 `~/.config/ButterRunner/`）与敏感配置文件创建时权限设为 `0700` / `0600`；LLM API Key 优先存入系统 Secret Service（`keyring` crate），仅在桌面无 keyring 服务时回退至受限权限存储并向用户明确提示。

## 4. SQLite 数据库结构（DDL 草案）

数据库版本通过 `migrations` 目录或内置版本号顺序升级。所有时间字段统一使用 ISO-8601 UTC 字符串或 Unix 秒级时间戳（以下草案采用 Unix 秒 `INTEGER`）。

```sql
PRAGMA foreign_keys = ON;

-- 扫描根目录表
CREATE TABLE IF NOT EXISTS scan_roots (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    path            TEXT NOT NULL UNIQUE,
    recursive       INTEGER NOT NULL DEFAULT 1,
    auto_watch      INTEGER NOT NULL DEFAULT 0,
    last_scanned_at INTEGER
);

-- 运行时组件表
CREATE TABLE IF NOT EXISTS runtimes (
    id              TEXT PRIMARY KEY,               -- 例如 'ge-proton-9-27', 'umu-launcher-1.2.9', 'nwjs-0.96'
    kind            TEXT NOT NULL,                  -- 'umu' | 'proton' | 'nwjs' | 'easyrpg' | 'mkxp_z' | 'renpy' | 'font' | 'ocr_model'
    name            TEXT NOT NULL,
    version         TEXT NOT NULL,
    install_path    TEXT NOT NULL,
    source_url      TEXT,
    sha256          TEXT,
    size_bytes      INTEGER NOT NULL DEFAULT 0,
    is_default      INTEGER NOT NULL DEFAULT 0,
    installed_at    INTEGER NOT NULL
);

-- Wine/Proton 沙盒前缀表
CREATE TABLE IF NOT EXISTS prefixes (
    id              TEXT PRIMARY KEY,               -- 'shared-ja' | 'shared-zh' | 'game-<uuid>'
    name            TEXT NOT NULL,
    path            TEXT NOT NULL UNIQUE,
    locale          TEXT NOT NULL DEFAULT 'ja_JP.UTF-8',
    is_shared       INTEGER NOT NULL DEFAULT 1,
    proton_runtime  TEXT REFERENCES runtimes(id) ON DELETE SET NULL,
    fonts_linked    INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL
);

-- 游戏主表
CREATE TABLE IF NOT EXISTS games (
    id                  TEXT PRIMARY KEY,           -- UUID v4
    title               TEXT NOT NULL,
    sort_title          TEXT,
    root_dir            TEXT NOT NULL UNIQUE,       -- 游戏根目录绝对路径
    exe_path            TEXT NOT NULL,              -- 识别出的主程序绝对路径
    pe_arch             TEXT NOT NULL DEFAULT 'unknown', -- 'x86' | 'x64' | 'unknown'
    engine_id           TEXT NOT NULL,              -- 对应 recipes/*.json 中的 id
    engine_label        TEXT NOT NULL,              -- 人类可读名称，如 'Kirikiri2 / Z'
    detected_locale     TEXT NOT NULL DEFAULT 'ja_JP.UTF-8', -- 'ja_JP.UTF-8' | 'zh_CN.UTF-8' | 'en_US.UTF-8'
    runner_mode         TEXT NOT NULL DEFAULT 'proton',      -- 'proton' | 'native_nwjs' | 'native_easyrpg' | 'native_mkxp_z' | 'native_renpy'
    prefix_id           TEXT REFERENCES prefixes(id) ON DELETE SET NULL,
    runtime_override    TEXT REFERENCES runtimes(id) ON DELETE SET NULL,
    cover_path          TEXT,
    -- MTool / 汉化特征标记（阶段 1 扫描填充，阶段 2 深度使用）
    has_embedded_mtool  INTEGER NOT NULL DEFAULT 0,
    embedded_mtool_exe  TEXT,
    has_trs_data_bin    INTEGER NOT NULL DEFAULT 0,
    has_manual_trans    INTEGER NOT NULL DEFAULT 0,
    prefer_mtool_launch INTEGER NOT NULL DEFAULT 0,
    -- 启动参数与高级配置（JSON）
    env_overrides_json  TEXT NOT NULL DEFAULT '{}',
    launch_args_json    TEXT NOT NULL DEFAULT '[]',
    save_dirs_json      TEXT NOT NULL DEFAULT '[]', -- 探测到或用户指定的存档路径列表
    tags_json           TEXT NOT NULL DEFAULT '[]',
    -- 翻译配置（阶段 3 使用，保存窗口比例 ROI 坐标与模式）
    translator_cfg_json TEXT NOT NULL DEFAULT '{}',
    -- 统计信息
    play_time_seconds   INTEGER NOT NULL DEFAULT 0,
    last_played_at      INTEGER,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL
);

-- 外置汉化工具槽位配置（MTool / LunaTranslator 等）
CREATE TABLE IF NOT EXISTS mtool_profiles (
    id              TEXT PRIMARY KEY,               -- UUID v4
    name            TEXT NOT NULL,                  -- 如 '外置 MTool' / 'LunaTranslator 32位'
    tool_kind       TEXT NOT NULL,                  -- 'mtool' | 'lunatranslator' | 'custom'
    exe_path        TEXT NOT NULL,
    pe_arch         TEXT NOT NULL DEFAULT 'unknown',-- 'x86' | 'x64' | 'unknown'
    default_args    TEXT NOT NULL DEFAULT '[]',
    is_default      INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL
);

-- AI 翻译人名 / 专有名词词典（每款游戏独立）
CREATE TABLE IF NOT EXISTS translation_glossary (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    game_id         TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    source_term     TEXT NOT NULL,                  -- 原文词条（如 'アリス'）
    target_term     TEXT NOT NULL,                  -- 统一译名（如 '艾莉丝'）
    category        TEXT NOT NULL DEFAULT 'person', -- 'person' | 'title' | 'place' | 'skill' | 'other'
    status          TEXT NOT NULL DEFAULT 'auto',   -- 'auto'（AI 自动抽取）| 'locked'（用户确认/锁定）
    notes           TEXT NOT NULL DEFAULT '',
    hit_count       INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    UNIQUE(game_id, source_term)
);

-- AI 翻译滑动历史记忆（每款游戏独立）
CREATE TABLE IF NOT EXISTS translation_history (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    game_id         TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    speaker_src     TEXT,                           -- 双框模式捕获的说话人原文
    speaker_dst     TEXT,                           -- 说话人译文
    source_text     TEXT NOT NULL,
    translated_text TEXT NOT NULL,
    source_mode     TEXT NOT NULL DEFAULT 'ocr',    -- 'ocr' | 'clipboard' | 'vision' | 'manual_trans'
    chapter_epoch   INTEGER NOT NULL DEFAULT 0,     -- 用户“清空章节记忆”时递增，历史可查但不再注入 Prompt
    created_at      INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_trans_history_game_epoch
    ON translation_history(game_id, chapter_epoch, id DESC);

-- 键值应用设置表（不含敏感 API Key 明文）
CREATE TABLE IF NOT EXISTS app_settings (
    key             TEXT PRIMARY KEY,
    value_json      TEXT NOT NULL,
    updated_at      INTEGER NOT NULL
);
```

## 5. 引擎识别配方库（`recipes/*.json`）规范

### 5.1 字段说明
- `id`: 全局唯一引擎标识，与 `games.engine_id` 对应。
- `name`: 界面展示名称。
- `priority`: 匹配优先级（数值越大越先匹配；`generic_win` 设为 `0` 作为兜底）。
- `detect`: 指纹规则（支持 `any_files`、`all_files`、`any_globs`、`dir_names`、`exe_contains`、`pe_imports`）。
- `exe_hints`: 候选主程序加分/扣分规则（排除 `unins*.exe`、`Tool.exe`、`MTool.exe`、`UnityCrashHandler*.exe` 等）。
- `default_runner`: 默认运行模式（阶段 1 统一按 `proton` 执行；阶段 2 开始按支持情况提供 `native_*` 选项）。
- `mtool_incompatible_native`: 标记切换原生直跑后是否会导致 MTool 补丁（`TrsData.bin` / `ManualTransFile.json`）失效。
- `proton_preset`: 推荐环境变量、可选 `winetricks` 依赖列表、已知问题中文提示。
- `save_hints`: 常见存档相对路径或虚拟 C 盘路径模板（阶段 4 使用）。

### 5.2 示例一：`recipes/kirikiri.json`

```json
{
  "id": "kirikiri",
  "name": "Kirikiri2 / KirikiriZ",
  "priority": 90,
  "detect": {
    "any_globs": ["*.xp3", "data.xp3", "patch*.xp3"],
    "any_files": ["krkr.eXe", "tvpwin32.dll", "plugin/wuvorbis.dll"]
  },
  "exe_hints": {
    "prefer_globs": ["*.exe"],
    "ignore_globs": [
      "unins*.exe",
      "Tool.exe",
      "MTool*.exe",
      "*config*.exe",
      "*setup*.exe",
      "*dxwebsetup*.exe"
    ],
    "penalize_keywords": ["patch", "updater", "manual", "cfg"]
  },
  "default_runner": "proton",
  "native_runner": null,
  "mtool_incompatible_native": false,
  "proton_preset": {
    "recommended_locale": "ja_JP.UTF-8",
    "env": {
      "PROTON_AUDIO_CONVERT": "0",
      "PROTON_AUDIO_CONVERT_BIN": "0",
      "PROTON_VIDEO_CONVERT": "0",
      "PROTON_DEMUX": "0"
    },
    "optional_winetricks": ["lavfilters", "quartz"],
    "tips": "若开场动画黑屏或跳过，已默认注入 Kirikiri 影音兼容环境变量；仍异常可在高级设置中尝试补充解码组件。"
  },
  "save_hints": ["savedata/", "${PREFIX}/drive_c/users/steamuser/Documents/"]
}
```

### 5.3 示例二：`recipes/rpgm_mv_mz.json`

```json
{
  "id": "rpgm_mv_mz",
  "name": "RPG Maker MV / MZ",
  "priority": 95,
  "detect": {
    "any_files": [
      "www/js/rpg_core.js",
      "js/rmmz_core.js",
      "www/data/System.json",
      "data/System.json"
    ]
  },
  "exe_hints": {
    "prefer_exact": ["Game.exe"],
    "ignore_globs": [
      "unins*.exe",
      "Tool.exe",
      "MTool*.exe",
      "nw.exe",
      "notification_helper.exe",
      "*config*.exe"
    ]
  },
  "default_runner": "proton",
  "native_runner": "native_nwjs",
  "mtool_incompatible_native": true,
  "proton_preset": {
    "recommended_locale": "ja_JP.UTF-8",
    "env": {},
    "optional_winetricks": [],
    "tips": "无汉化外挂时推荐切换为原生 NW.js 启动，省电且秒开；若检测到内嵌 MTool 或 TrsData.bin，将默认保持 Proton + MTool 启动以保留汉化。"
  },
  "save_hints": ["www/save/", "save/"]
}
```

## 6. 外部开源组件来源与协议清单（零内置，按需下载）

| 组件 | 用途 | 官方来源（GitHub / 公开源） | 协议 | 集成方式 |
| :--- | :--- | :--- | :--- | :--- |
| `umu-launcher` (`umu-run`) | 无 Steam 运行 Proton 与 Steam Linux Runtime 容器 | `Open-Wine-Components/umu-launcher` | GPL-3.0 | 独立子进程 |
| `GE-Proton` | 通用 Windows 游戏兼容层（含增强影音补丁） | `GloriousEggroll/proton-ge-custom` | BSD/LGPL/GPL 等混合 | 独立子进程 |
| `NW.js` (Linux x64) | RPG Maker MV / MZ 原生直跑（阶段 2） | `nwjs/nw.js` | MIT | 独立子进程 |
| `EasyRPG Player` | RPG Maker 2000 / 2003 原生直跑（阶段 2） | `EasyRPG/Player` | GPL-3.0 | 独立子进程 |
| `mkxp-z` | RPG Maker XP / VX / VXAce 原生直跑（阶段 2） | `mkxp-z/mkxp-z` | GPL-2.0 | 独立子进程 |
| `Ren'Py SDK / Linux` | Ren'Py 游戏原生直跑（阶段 2，或直接执行游戏自带 `.sh`） | `renpy/renpy` | MIT | 独立子进程 |
| `Noto Sans CJK` / 思源黑体 | 解决日文/中文游戏方块字与缺字 | `notofonts/noto-cjk` | SIL OFL-1.1 | 独立字体文件挂载 |
| `RapidOCR` / `PaddleOCR` / `Manga-OCR` (ONNX) | 本地免费离线文字识别（阶段 3） | 对应官方开源 Release / HuggingFace | Apache-2.0 / MIT | 由 `ort` 动态加载模型文件 |

> **注意**：严禁将闭源工具（如 MTool 本体）、微软专有 DLL、商业字体（如微软雅黑、MS Gothic）或 RPG Maker 官方 RTP 打包进 ButterRunner 仓库或发布包。若游戏缺失运行库，由用户主动触发 `umu-run winetricks` 或自行放置工具路径。
