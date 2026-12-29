# ButterRunner 开发文档总索引与执行指南

本文档面向后续接手开发的工程师或 AI Agent（兼容不同编码 Agent，不依赖单一工具私有格式），规定了阅读顺序、不可违反的红线以及分阶段推进路线。

## 推荐阅读顺序

1. 先通读本文件，确认红线与阶段边界。
2. 精读 [ARCHITECTURE.md](ARCHITECTURE.md)，了解分层架构、目录约定、XDG 路径、SQLite DDL、`recipes/*.json` 配方规范与外部开源组件清单。
3. 严格按照阶段顺序执行开发与验收，**未完成上一阶段闭环验证前，不要提前大范围堆砌下一阶段代码**：
   - [phases/PHASE-1-MVP.md](phases/PHASE-1-MVP.md)
   - [phases/PHASE-2-ENGINES-AND-MTOOL.md](phases/PHASE-2-ENGINES-AND-MTOOL.md)
   - [phases/PHASE-3-AI-TRANSLATOR.md](phases/PHASE-3-AI-TRANSLATOR.md)
   - [phases/PHASE-4-PACKAGING-RELEASE.md](phases/PHASE-4-PACKAGING-RELEASE.md)

## 阶段总览

| 阶段 | 文档 | 核心目标 | 里程碑产出 |
| :--- | :--- | :--- | :--- |
| 阶段 1 | [PHASE-1-MVP.md](phases/PHASE-1-MVP.md) | 跑通扫描 → 防乱码解压 → 自动拉取运行时 → 一键启动闭环 | Tauri v2 脚手架、解压/扫描/PE 识别器（含 MTool 特征标记）、`umu-launcher + GE-Proton + 开源字体` 下载器、共享沙盒启动器 |
| 阶段 2 | [PHASE-2-ENGINES-AND-MTOOL.md](phases/PHASE-2-ENGINES-AND-MTOOL.md) | 轻量原生直跑 + 深度打通 MTool + 完善游戏库体验 | NW.js / EasyRPG / mkxp-z / Ren'Py 按需直跑与汉化保护、内嵌/外置 MTool 与离线翻译文件管理、封面/筛选/独立沙盒/winetricks |
| 阶段 3 | [PHASE-3-AI-TRANSLATOR.md](phases/PHASE-3-AI-TRANSLATOR.md) | Wayland 原生带记忆与人名统一的屏幕 AI 翻译器 | Portal+PipeWire 单窗口捕获、双框 ROI 与变化防抖、本地 ONNX OCR、滑动记忆 + 自动/锁定人名词典、透明置顶字幕浮窗 |
| 阶段 4 | [PHASE-4-PACKAGING-RELEASE.md](phases/PHASE-4-PACKAGING-RELEASE.md) | 存档与词典托管、跨发行版验证与 v0.1.0 开源发布 | 存档+翻译资产备份恢复、配方校验工具、`CONTRIBUTING.md`、本地 `build-appimage.sh`、合规与发布清单 |

## 核心设计原则与红线

### 1. 产品与架构原则
- **反极客、零配置优先**：主界面只保留用户最常做的动作（导入压缩包 / 扫描文件夹 / 启动游戏 / 启用汉化或翻译）。DXVK、Esync、DLL 覆盖、Prefix 路径等硬核参数一律收进默认折叠的“高级设置”。
- **只做调度器，不造兼容层轮子**：所有 Windows 兼容与引擎直跑均通过独立子进程调用成熟开源组件完成。
- **仅限 Linux**：不引入任何 Android / Windows 客户端适配代码或跨平台抽象负担。

### 2. 法律、开源与安全红线
- **AGPL-3.0 协议**：主程序使用 `AGPL-3.0`，仓库根目录放入正式 `LICENSE` 与 `NOTICE` 文件。所有外部引擎（`GE-Proton`、`EasyRPG`、`mkxp-z`、`NW.js` 等）均以独立进程方式调用，避免代码静态缝合引发的许可混淆。
- **零版权分发**：严禁将微软专有 DLL、商业字体、RPG Maker 官方 RTP、闭源工具（如 MTool 本体）或任何游戏资产提交进仓库或打进 Release。全部开源组件由客户端按需从官方公开源下载。
- **禁止云端自动构建**：严禁创建或恢复 `.github/workflows/` 自动化流水线。出包统一使用本地脚本（`scripts/build-linux.sh` 或本地 `distrobox` 容器），手动上传 GitHub Release。
- **密钥保密**：LLM API Key 等凭据严禁硬编码、严禁写入日志或错误信息、严禁提交入库；运行时优先使用系统安全存储（如 Secret Service / keyring）或仅当前用户可读（`0600`）的配置存储。

### 3. Linux 桌面与 UI 规范
- **Wayland 画面捕获红线**：内置屏幕翻译器只允许通过 `XDG Desktop Portal ScreenCast + PipeWire` 捕获用户主动授权的单个窗口视频流（并保留 X11 兜底），严禁调用 `spectacle`、`grim` 等桌面级全屏截图命令，严禁操控物理鼠标键盘。
- **WebKitGTK 深色模式适配**：CSS 必须显式声明 `color-scheme: dark`，并对 `<select>` / `<input>` 设置 `appearance: none` 及深色 `<option>` 样式，避免 Linux GTK 主题渲染出“白底白字”控件。
- **中文按钮完整词组**：禁止生硬的单字缩写或让人猜词的符号按钮，中文按钮一律使用完整词组（如“启动游戏”“编辑”“删除”“导入压缩包”“扫描目录”“下载组件”“高级设置”“锁定译名”）。

### 4. 给执行 Agent 的工作约定
- **阶段前先对齐**：每开始一个阶段前，对照本索引与对应 `PHASE-*.md` 列出简短执行计划；遇到与现实样本或上游接口不符的情况时，立即汇报并暂停，不要强行用简陋方案静默降级。
- **精准测试**：局部开发只跑与当前改动直接相关的单元测试/构建检查；全量回归只在阶段全部完成、准备验收时跑一轮。测试样本（硬盘/手机里的真实游戏）就绪后，按阶段验收表逐项记录通过与否。
- **视觉验收交用户拍板**：Agent 负责编译、单元测试、日志排查与量化检查（如扫描识别准确率、编码转换结果、TOML 输出校验、进程退出码）；画面渲染、字体观感、透明字幕浮窗效果交由用户肉眼确认。
- **不留垃圾与及时提交**：每完成一个清晰里程碑，用简明中文提交 git；临时缓存文件与构建产物确保在 `.gitignore` 内。
- **规则文档不入库**：如后续确需项目级 Agent 私有约定文件，须先加入 `.gitignore` 或 `.git/info/exclude`，严禁推送到 GitHub。
