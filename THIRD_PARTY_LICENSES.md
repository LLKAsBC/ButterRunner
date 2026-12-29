# 第三方组件与开源许可清单（THIRD_PARTY_LICENSES）

ButterRunner 主程序遵循 **GNU Affero General Public License v3.0 ([LICENSE](./LICENSE))**。

本项目 **不内置、不随仓库也不随 Release 分发** 以下任何外部运行时、字库或模型权重；全部由用户端从官方公开源按需下载，并以独立子进程或动态加载方式隔离调用。

## 按需下载的外部开源组件

| 组件 | 用途 | 官方来源 | 许可证 |
| :--- | :--- | :--- | :--- |
| `umu-launcher` | 无 Steam 调度 GE-Proton 与 Steam Linux Runtime | `Open-Wine-Components/umu-launcher` | GPL-3.0 |
| `GE-Proton` | Windows 游戏兼容层 | `GloriousEggroll/proton-ge-custom` | BSD / LGPL / GPL 混合 |
| `Noto Sans CJK` | 开源中日文字库（防方块字） | `notofonts/noto-cjk` | SIL OFL-1.1 |
| `NW.js` | RPG Maker MV / MZ 原生直跑 | `nwjs/nw.js` | MIT |
| `EasyRPG Player` | RPG Maker 2000 / 2003 原生直跑 | `EasyRPG/Player` | GPL-3.0 |
| `mkxp-z` | RPG Maker XP / VX / VXAce 原生直跑 | `mkxp-z/mkxp-z` | GPL-2.0 |
| `Ren'Py SDK` | Ren'Py 游戏原生直跑 | `renpy/renpy` | MIT |
| `llama.cpp` (`llama-server`) | 路线 A 本地迷你大模型服务引擎 | `ggml-org/llama.cpp` | MIT |
| `Qwen2.5-0.5B/1.5B-Instruct-GGUF` | 路线 A 可选迷你翻译模型 | `Qwen/Qwen2.5-*-Instruct-GGUF` | Apache-2.0 |
| `ONNX Runtime` (`libonnxruntime.so`) | 路线 B 离线机翻与阶段 3B OCR 动态推理库 | `microsoft/onnxruntime` | MIT |
| `NLLB-200-distilled-600M` (ONNX) | 路线 B 纯 CPU 离线翻译模型 | `Xenova/nllb-200-distilled-600M` | CC-BY-NC-4.0（仅非商用研究/个人使用，由用户按需自行下载） |
| `RapidOCR` (PP-OCRv4 日语 ONNX) | 阶段 3B 本地免费文字识别模型 | `RapidAI/RapidOCR` | Apache-2.0 |

## 主要直接构建依赖

### Rust (`src-tauri/Cargo.toml`)
- `tauri` / `tauri-plugin-dialog` / `tauri-plugin-opener` (MIT / Apache-2.0)
- `serde` / `serde_json` / `toml` / `thiserror` / `tokio` / `uuid` (MIT / Apache-2.0)
- `rusqlite` (MIT, bundled SQLite Public Domain)
- `zip` (MIT), `sevenz-rust2` (Apache-2.0), `tar` (MIT / Apache-2.0), `flate2` / `bzip2` (MIT / Apache-2.0)
- `encoding_rs` (Apache-2.0 / MIT), `chardetng` (Apache-2.0 / MIT)
- `goblin` (MIT), `globset` / `walkdir` (Unlicense / MIT), `reqwest` (MIT / Apache-2.0)
- `ort` (MIT / Apache-2.0), `tokenizers` (Apache-2.0), `keyring` (MIT / Apache-2.0), `arboard` (MIT / Apache-2.0)
- `ashpd` (MIT), `pipewire` (MIT), `image` (MIT / Apache-2.0)

### 前端 (`package.json`)
- `react` / `react-dom` (MIT)
- `lucide-react` (ISC)
- `@tauri-apps/api` / `@tauri-apps/plugin-dialog` / `@tauri-apps/plugin-opener` (MIT / Apache-2.0)
- `tailwindcss` / `vite` / `typescript` (MIT / Apache-2.0)
