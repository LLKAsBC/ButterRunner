# 阶段 4：存档托管、本地打包与开源发布

**目标**：补齐存档与翻译记忆备份恢复、社区规则库校验与贡献流程、本地 AppImage 一键打包脚本，完成合规与跨发行版验证后发布 **ButterRunner v0.1.0** 至 GitHub Release。

**前置条件**：[阶段 1](PHASE-1-MVP.md)～[阶段 3](PHASE-3-AI-TRANSLATOR.md) 核心功能全部就绪并通过真机验收。

---

## 任务拆解

### 4.1 存档与翻译资产备份/恢复（`src-tauri/src/backup/`）
- **自动存档路径发现**：
  - 优先读取 `recipes/*.json` 中的 `save_hints`（支持 `${PREFIX}` 变量替换，定位游戏目录内 `save/`、`savedata/` 以及虚拟 C 盘 `AppData/`、`Documents/`）。
  - 支持用户在详情页手动补充/纠正存档目录。
- **一键打包导出（`.brbackup.zip`）**：
  - 打包内容：选定游戏的存档目录 + 数据库中该游戏的 `translation_glossary`、`translation_history`（可选）与 `translator_cfg_json` 配置 + 元数据 `manifest.json`（不含 API Key 与游戏本体）。
  - 恢复时先做路径与冲突预览，自动给当前旧存档留一份回滚备份再覆盖，防止手误丢档。

### 4.2 社区配方库校验与贡献指南
- 编写 `scripts/validate-recipes.py`（基于 `recipes/schema.json`），校验：
  - 所有 JSON 语法合法且字段符合 Schema；
  - `id` 无重复，`priority` 合理，正则/glob 规则无明显错误；
  - `proton_preset` 不含危险或侵权分发链接。
- 编写 `CONTRIBUTING.md`（中文为主，可附英文摘要），说明如何给新游戏引擎提 PR 新增 `recipes/<engine>.json`、如何提供不含版权资源的脱敏指纹特征与测试方法。

### 4.3 本地 AppImage 打包脚本（`scripts/build-appimage.sh`）
> **严格红线**：严禁创建或恢复 `.github/workflows/` 云端自动构建流水线！所有发布包必须在本机（或本地 `distrobox` 容器内）手动构建、手动上传 GitHub Release。

- 脚本要求：
  - 支持在标准 Linux 环境或不可变系统（如 Bazzite）的 `distrobox` 容器中执行；
  - 先检查构建前置条件（Node/pnpm 或 npm、Rust toolchain、WebKitGTK/PipeWire/libfuse 等系统依赖），缺失时清晰打印缺什么，不静默失败；
  - 自动执行：`npm run build` → `scripts/validate-recipes.py` → `cargo tauri build --bundles appimage`；
  - 输出带版本号与架构命名的 AppImage（如 `ButterRunner-0.1.0-x86_64.AppImage`）并生成 `.sha256` 校验文件；
  - 确保不把本地测试配置、API Key、缓存文件、游戏样本打进产物。

### 4.4 发布前合规、安全与全量回归清单
- **开源协议文件**：
  - 确认根目录 `LICENSE` 为完整 `GPL-3.0`。
  - 生成并核对 `THIRD_PARTY_LICENSES.md`，覆盖直接依赖与按需下载外部组件的官方出处及协议。
- **敏感信息与版权扫描**：
  - 扫描整个 git 历史与工作区：确保无 API Key / Token、无 `.exe`/`.dll`/商业字体/RTP/MTool 本体/游戏资源、无 `.github/workflows/`。
- **全量测试与跨发行版冒烟**：
  - 运行一次完整单元测试与 `validate-recipes.py` 校验。
  - 在至少两个环境（例如宿主机 Bazzite + Ubuntu/Arch 容器或虚拟机/朋友反馈）验证 AppImage 双击/命令行启动正常、深色 UI 控件正常、XDG 目录初始化正确、代理下载与游戏启动闭环完整。
- **发布文档**：
  - 完善根目录 `README.md`（可附 `README_EN.md` 英文版），明确系统要求、GPL-3.0、零资源声明、已知限制与 FAQ。
  - 撰写 `v0.1.0` Release Notes（功能列表、已验证引擎、SHA-256 校验值、反馈 Bug 所需的脱敏日志路径说明）。
