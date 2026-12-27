# 开发约定

改代码前先读这份文件，人和 AI 助手都适用。功能范围见 [README](./README.md)，接口见 [docs/API_CONTRACT.md](./docs/API_CONTRACT.md)。

## 项目边界

- 只支持国服、MuMu 模拟器 12、UAF 剧本的自动养成，以及 README 里列出的日常。
- 画面只从模拟器截图读取，操作只通过模拟器点击。不抓包，不读写游戏内存，不改游戏文件。
- 不做：多账号切换、多开群控、自动刷初始号、过验证码、躲避检测、竞技排名冲分。
- 不花萝卜。认出要花萝卜的窗口时取消或停下。
- 不收集、不上传用户数据。

## 代码结构

依赖只能从下往上，`tools/check_guardrails.py` 会检查。

| crate | 可以依赖 | unsafe | 负责 |
|---|---|---|---|
| `uma-core` | 无 | 禁止 | 数据类型、设置、坐标换算、接口定义 |
| `uma-assets` | core | 禁止 | 读取资源文件并核对校验值 |
| `uma-device` | core | 允许（系统接口） | 截图、点击、写文件、子进程 |
| `uma-vision` | core, assets | 只限 SIMD，写明 `// SAFETY:` | 从画面读出文字、数字、按钮和头像 |
| `uma-brain` | core | 禁止 | 训练、技能、因子、比赛怎么选 |
| `uma-engine` | core, device, vision, brain | 禁止 | 流程、状态、消费记录、日常 |
| `uma-server` | core, engine | 禁止 | 本机 HTTP 和 WebSocket 接口 |
| `uma-desktop` | core, engine, server | 允许（系统接口） | 桌面窗口、启动检查 |

`frontend/` 是 React 界面，只通过接口和后端交互。

养成 AI 的推演程序 `uaf-search.exe` 以预编译组件形式随安装包分发（见 `licenses/training-ai/`），主程序把它当成独立子进程启动。

## 写代码

- 读不到的值就是“不知道”，不能当成 0，也不能编一个填上。
- 花资源的操作（训练、买技能、花训练值重抽因子、用道具）按“先登记、再点击、再核对结果”执行。没核对清楚之前不重复点。普通翻页不用登记。
- 卡住时先找原因：是没认出来、状态没跟上，还是点了没反应。不要靠加等待时间、重复点击或放宽识别范围来绕过去。
- 不为假想的情况加开关、包装层或重复检查。用不到的代码直接删。
- 单个 `.rs` 文件不超过 500 行。
- UAF 模型的输入（1,634 个数的顺序和含义）、53 个动作的顺序和模型文件是固定的，改动等于换模型，需要重新训练和验证。

## 界面文字

- 用玩家的话和游戏里的原词，不出现代码名、模型名和算法术语。这些放在“设置 > 诊断信息”。
- 后端只返回稳定的英文代码，中文写在 `frontend/src/lib/messages.ts`。
- 出错时说清三件事：发生了什么、有什么影响、怎么办。

## 不能进仓库的东西

- 游戏截图、立绘、技能图标、音频和游戏数据库文件。README 用的软件界面截图除外。
- 账号、玩家 ID、昵称、令牌、个人路径。
- 来自反编译的同类工具，或许可证与 GPL-3.0 不兼容的代码。颜色、坐标这类数值也一样，要用自己的截图量，并写明怎么量的。
- 没有写明来源的数据。

## 提交前检查

```powershell
python tools/check_guardrails.py
python -m unittest discover -s tools -p "test_*.py"
cd frontend; npm ci; npm run build; cd ..
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --no-fail-fast
```

自动测试和截图回放只能说明代码符合预期。改了识别或流程，还要在模拟器上实际跑过，并在说明里写清跑了什么。
