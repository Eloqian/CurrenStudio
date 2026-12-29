# 参与开发

欢迎报告问题、补充数据、改进代码。不会写代码也能帮忙：一份说得清楚的问题报告就很有用。

## 报告问题

用 Issues 里的“报告问题”。最有用的三样东西：

- 游戏停在哪个画面，你本来希望软件做什么。
- 主页上写的停下原因，原样抄下来。
- “设置 > 诊断信息”里存成的文件。**关掉软件之前就要存**，关掉后记录就没了。

截图前请**挡住玩家 ID、昵称和好友信息**。不要上传设置文件、方案、消费记录和 AI 文件。

## 补充数据

协助卡、角色、比赛、技能和事件的数据在 `resources/game_data/`，格式见[游戏数据](./docs/GAME_DATA.md)。不会改文件的，用 Issues 里的“补充或纠正数据”告诉我们。

每个数值都要写明从哪里看到的：游戏内页面、官方公告或公开的资料页。只提交你自己核对过的，不接受来源不明的数值和整包导出的游戏数据库。

## 改代码

先读 [AGENTS.md](./AGENTS.md)，里面有代码结构、写法和提交前检查。

## 从源码构建

需要 Rust（版本由 `rust-toolchain.toml` 指定）、Node.js 22.6 以上、Python 3.10 以上和 Visual Studio 的 C++ 生成工具。在仓库文件夹里运行：

```powershell
# 开发运行
python tools/package_release.py --fetch data
$env:CURREN_DATA_DIR = "$PWD\data"
$env:CURREN_INSTALL_ROOT = "$PWD"
cd frontend; npm ci; npm test; npm run build; cd ..
cargo run --release -p uma-desktop

# 打安装包和源码包（结果在 target/package）
python tools/package_release.py --without-ai
# 带预编译养成 AI（从 Releases 的 ai-r9-3 解压）
python tools/package_release.py --ai 放着预编译AI的文件夹
```

设了 `CURREN_DATA_DIR` 后，设置和日志也存在那个文件夹里。打包要在用 git 取得的仓库里运行；源码压缩包里没有提交记录，只能编译和运行，不能打包。

1. 大改动先开 Issue 说一下想法。别的剧本、别的服，以及 README “先说清楚”里写明不做的功能，不会合并。
2. 一次提交只做一件事，附上能重现问题的测试。
3. 提交前跑完 AGENTS.md 里的全部检查。
4. 改了识别或流程，写明在哪个游戏版本上实际跑过、跑了什么。没有条件跑的，直接写“没有实机跑过”。

识别用的回放测试要游戏截图，仓库里没有，需要自己截，见[画面识别](./docs/VISION_CN_720.md)。没有截图也能跑其他测试。

## 不能提交的东西

- 游戏截图、立绘、技能图标、音频和游戏数据库文件。
- 账号、玩家 ID、昵称、token 和带用户名的文件夹路径。
- 编译好的程序和模型文件，例如 `uaf-search.exe`、`*.onnx`。
- 从别的工具反编译得到的代码、颜色和坐标，或者许可证与 GPL-3.0 不兼容的代码。识别用的数值要用自己的截图量，并写明怎么量的。

提交代码即表示你有权提交它，并同意按 GPL-3.0 发布。
