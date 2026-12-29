# 贡献指南（Contributing）

感谢你关注 **ButterRunner**！本项目采用 **GNU AGPL-3.0** 协议开源，欢迎提交社区引擎识别配方（`recipes/*.json`）、Bug 反馈与功能改进。

## 如何为新游戏引擎新增配方

1. 在 `recipes/` 目录下新建 `<engine_id>.json`（参考 `recipes/kirikiri.json` 与 `recipes/schema.json`）。
2. 填写脱敏的通用特征指纹：
   - `id`：全局唯一小写英文标识；
   - `priority`：匹配优先级（数字越大越先匹配，`generic_win` 固定为 `0` 兜底）；
   - `detect`：仅使用通用文件后缀、目录名或公开引擎库名，**不要写某一款具体盗版包的文件名**；
   - `exe_hints`：排除干扰程序（如 `unins*.exe`、`Tool.exe`、`MTool*.exe`）；
   - `proton_preset`：推荐区域（如 `ja_JP.UTF-8`）与通用环境变量。
3. 运行配方校验脚本：
   ```bash
   python3 scripts/validate-recipes.py
   ```
4. 提交 PR 前确认不包含任何以下红线内容：
   - 任何游戏资源、`.exe`、`.dll`、商业字体、RPG Maker 官方 RTP、闭源工具本体（如 MTool）；
   - 任何 API Key、密码或个人本地路径；
   - 云端自动构建配置（本项目仅使用本地脚本打包）。

## 本地开发与验证

```bash
npm install
npm run build
./scripts/dev-linux.sh
./scripts/build-linux.sh
```

---

## English Summary

ButterRunner is licensed under **GNU AGPL-3.0**. Contributions—especially new engine recipes under `recipes/*.json`—are welcome. Run `python3 scripts/validate-recipes.py` before opening a PR. Never commit copyrighted game assets, proprietary DLLs/fonts, closed-source tools (such as MTool), API keys, or cloud CI build workflows.
