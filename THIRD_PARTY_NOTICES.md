# 第三方代码、数据和素材

Curren Studio 按 [GPL-3.0](./LICENSE) 发布。这里列出不是我们写的，或者不在 GPL 范围内的内容。

许可原文：仓库的 `licenses/` 有一部分，安装包的 `licenses/` 有全部，包括每一个 Rust 和前端依赖。

## 安装包里的组件

除了养成 AI，这些文件都不在源码仓库里。打包时按固定版本取得，并核对 SHA-256。

| 文件 | 来源 | 许可 |
|---|---|---|
| `sidecars/onnxruntime.dll` | [ONNX Runtime 1.23.2](https://github.com/microsoft/onnxruntime)，微软官方发行文件，未修改 | MIT |
| `ocr/det.onnx`、`rec.onnx`、`keys.txt` | [MaaCommonAssets](https://github.com/MaaXYZ/MaaCommonAssets) 提交 `dabcd46`，未修改。模型出自 [PaddleOCR](https://github.com/PaddlePaddle/PaddleOCR) 的 PP-OCRv4 | MIT，模型为 Apache-2.0 |
| `resources/models/uaf_shared_r9.onnx`、`uaf-search-r9/` | 预编译养成 AI 组件 Curren-R9，打包时可选；网络权重按 MIT 发布，不包含推演程序源码 | 逐项写在 [AI-NOTICE.txt](./licenses/training-ai/AI-NOTICE.txt)，原文在 [licenses/training-ai/licenses](./licenses/training-ai/licenses/)。装好以后，这两样在安装文件夹的 `resources/models/uaf-search-r9/` 里 |
| 安装程序本身 | [NSIS 3.13](https://nsis.sourceforge.io)，未修改 | zlib/libpng，LZMA 部分为 CPL-1.0（附带允许这样使用的例外），原文在安装包的 `licenses/NSIS.txt` |

安装包不带微软的 Visual C++ 运行库和 WebView2 运行时。缺少时，安装程序征得同意后从微软的网站下载微软自己的安装程序。

## 程序里的依赖

- 程序里链接了微软的 WebView2 加载库，许可见 [WebView2.txt](./licenses/WebView2.txt)。
- Rust 依赖大多是 MIT 或 Apache-2.0，少数是 BSD、ISC、Zlib、Unicode-3.0、IJG。JPEG 编码部分基于 Independent JPEG Group 的工作。
- `cssparser`、`cssparser-macros`、`dtoa-short`、`option-ext`、`selectors` 是 [MPL-2.0](./licenses/MPL-2.0.txt)，未修改，源码可从 [crates.io](https://crates.io) 下载。
- 前端用到 React、React DOM、Scheduler、Zustand、Tailwind CSS（MIT）和 Lucide（ISC）。

安装包的 `licenses/LIST.txt` 列出每个依赖的版本、许可和地址。

## 来自其他项目的代码和数据

| 项目 | 用在哪里 | 许可 |
|---|---|---|
| [UmaAi](https://github.com/hzyhhzy/UmaAi) | 预编译推演程序 `uaf-search.exe` 里的 UAF 模拟器（已修改）、网络的起点、支援卡和马娘的数值。`crates/uma-brain/src/` 的 `uaf_multiplier.rs`、`uaf_card_params.rs` 和 `uaf_input_encode.rs` 有一部分照它的代码改写成 Rust | [MIT](./licenses/UmaAi.txt) |
| [JSON for Modern C++ 3.11.2](https://github.com/nlohmann/json) | 预编译推演程序 `uaf-search.exe` 内置，未修改 | [MIT](./licenses/training-ai/licenses/nlohmann-json.txt)，其中一小段为 [Apache-2.0](./licenses/training-ai/licenses/Apache-2.0.txt) |
| [UmamusumeResponseAnalyzer](https://github.com/UmamusumeResponseAnalyzer/UmamusumeResponseAnalyzer) | `resources/game_data/events.json` 的事件选项和效果，角色简称。我们在 2026 年 12 月删去了用不到的事件，并把选项转成简体。取自它的哪个提交没有记下来 | GPL-3.0 |
| [GameTora](https://gametora.com/umamusume) | `resources/game_data/events.json` 里十几个事件的效果数值，逐条列在 [GAME_DATA](./docs/GAME_DATA.md)。只取事实，不含它的代码和文字 | 公开资料 |
| [BWiki 赛马娘 WIKI](https://wiki.biligame.com/umamusume/) | `resources/game_data/events.json` 里约 900 个事件选项的效果数值，见 [GAME_DATA](./docs/GAME_DATA.md)。只取数值，文字是我们自己写的 | 公开资料，没有收录它的文字 |
| [uma-skill-tools](https://github.com/alpha123/uma-skill-tools) | `resources/models/breeder_priors_v1.json` 里的技能价值是用它模拟测出的，用的是 [uma-tools](https://github.com/mikumifa/uma-tools) 提交 `78cfe9e` 里的那一份。不含它的代码 | GPL-3.0-or-later |
| [MaaFramework](https://github.com/MaaXYZ/MaaFramework) | `crates/uma-device/src/mumu_ipc.rs` 连接 MuMu 模拟器的接口名称、参数和调用顺序照它的 `MuMuPlayerExtras.cpp` 写成 | [LGPL-3.0](./licenses/LGPL-3.0.txt) |
| [Noto Sans SC](https://github.com/notofonts/noto-cjk) | `resources/vision_refs/skill_title_signatures.json` 用它画出技能名再缩成特征。不含字体文件 | OFL-1.1 |

UmaAi 的许可文件没有填写版权人和年份，这里按原样保留。

umaai-next 和 umaai-matsuri 只参考了思路，没有使用它们的代码、数据或模型。开发时也参考过几个同类脚本的做法，没有放进它们的代码和图片。

## 不在 GPL 范围内的内容

《赛马娘 Pretty Derby》的角色、名称和图像的权利归游戏公司所有。本项目是非官方同人项目，与游戏公司没有关系，也没有得到授权或认可。

- **图标**（`crates/uma-desktop/icons/`、`frontend/public/`）：由作者自绘，是游戏角色卡莲的同人形象，角色版权归游戏方。
- **技能图标**（`frontend/src/components/icons/SkillIcon.tsx`）：为本项目重新画的，只按技能效果分类。游戏的原图标在下面的图片包里。
- **图片包**（软件第一次打开时下载，单独一个文件，仓库和安装包里都没有）：协助卡 404 张、角色 178 张、技能图标 61 个，都是游戏里的图片，权利归游戏公司，不按 GPL 发布。协助卡和角色的图片取自 [GameTora](https://gametora.com/umamusume)，缩小后转成 WebP。技能图标里有 55 个和 [uma-tools](https://github.com/mikumifa/uma-tools) 仓库里的文件完全相同，另外 6 个（20221、20222、20231、20241、20242、20251）从哪里取得没有记下来。这两个网站都不拥有这些图片，也和本项目无关。可以在“设置 > 游戏图片”里关掉下载。
- **头像识别数据**（`resources/vision_refs/` 的 `support_signatures.json`、`trainee_signatures.json`、`partner_portrait_signatures.json`）：由游戏头像缩成 16 × 16 得到，还原后是模糊但仍能认出角色的小图。软件靠它判断画面上是哪张卡、哪个角色。
- **页面识别数据**（`scene_signatures.json`）：由游戏页面缩成 24 × 24 得到，看不清内容。
- **游戏数据**（`resources/game_data/`）：协助卡、角色、比赛和技能的名称与数值来自国服客户端。

仓库和安装包里没有游戏的原始图片、音频或程序文件。图片包只有上面写的图片。

权利方如果要求移除其中任何内容，包括图片包，请在本仓库开 Issue，我们会尽快处理。
