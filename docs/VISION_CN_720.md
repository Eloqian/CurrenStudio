# 画面识别和回归测试

写给要改识别代码的人。只支持竖屏 720 × 1280、320 DPI 的国服画面。以模拟器截图的实际尺寸和系统密度为准，窗口拉大拉小不影响。

高分辨率截图缩小后可以检验坐标和流程，但字形和真机渲染不同，两类样本要分开记录。

## 训练伙伴

训练页的理事长、记者、都留岐凉花依次使用头像索引 102、103、104。只有六个卡号都已识别且没有凉花的 R 或 SSR 卡时，才把 104 作为剧本角色。恢复旧局时，如果凉花的头像清晰、友人徽标与旧卡组矛盾，就重新核对编成。训练背景可能透过头像旁的空白，被识别成属性图标。先比较头像与本局卡组、工作人员的匹配结果，不靠图标或初始羁绊区分凉花的两种身份。

104 取自 2026-12-29 国服的一局本地养成录像（第 38 回合智力训练）。用原生 720 × 1280 帧和 `training.selected_tile.partners[0].portrait`，调用 `CardSignature::from_partner_portrait`，只保留遮去徽标的 16 × 16 RGB 特征。可用 `tools/export_vision_signatures.py` 的 `write_manifest` 重算清单。复核用的玩家窗口截图单独缩回 720 × 1280，没有用于制作特征。

## 技能

商店按按钮和卡片边界定位实体行。标题笔画、末尾圈形、当前点数、该行报价和可撤销标志来自各自的区域。OCR 拆框时先按行合并。没有可读文字框时，笔画索引可以提供名称候选，须用同帧裁剪复读。○、◎ 取自原图，查库禁止用编辑距离补删等级。遇到矛盾名称、残缺的圈形或无法唯一确定的可购 ID，不能授权付款。

确认页要从顶到底核对全部名称和前置技能。如显示金额，须与报价一致。勾选时显示的余额属于暂扣，只有付款后的独立回执可以记账。

索引由 `resources/game_data/skills.json` 里的技能名和开放字体生成。相同汉字词干共用描述符，非纯汉字标题仍由文字识别和技能数据处理。生成工具需要 Python、Pillow、NumPy 和 OpenCV。技能数据更新后，在仓库根目录运行下面的命令，它会更新技能描述符和整份资源清单。字体用 Noto Sans SC Bold。

```powershell
python tools/export_skill_titles.py --font NotoSansSC-Bold.ttf
```

发布时把 `resources/vision_refs` 作为一套资源核验。运行 `uma-desktop.exe --check-init` 与 `uma-desktop.exe --preflight-json`，确认实际加载的目录和缺失项。

## 场景与回执

- 每个新画面仍做全屏文字检测。只有新帧再次检出同一位置且整块像素完全相同，才复用上一帧对应行。局部文字识别按检测顺序合并，任一行报错都不能记成完整帧。
- 训练前需要同回合的体力和病况。大厅等待读数与进入训练后的预览超时分开处理。残缺的蓝色加成框保留未知。羁绊读数与头像身份分开核对。
- 连赛提示缺赛事名时，需要同局同回合已派发的参赛意图，完整提示、双按钮与连赛策略共同决定是否继续。登录冲突、费用冲突和未授权的确认都不能走通用继续。
- 免费闹钟核对库存前后值。因子重抽的价格看按钮旁的报价，确认页只核对前后两个训练值，不要求认出通行证或活动名称。不是这次打开的重抽窗口一律取消。

## 本地回放

`cargo test --workspace` 不需要模拟器、截图或模型，谁都可以跑。标了 `#[ignore]` 的测试要另外准备文件，默认跳过。

想用真正的文字识别模型跑一遍，把 `CURREN_OCR_DLL` 指向 `onnxruntime.dll`，把 `CURREN_OCR_MODELS` 指向识别模型目录，然后运行：

```powershell
cargo test -p uma-vision --test real_ocr -- --ignored
```

其余回放要用游戏截图。截图里有账号信息和游戏素材，所以不放进仓库，需要自己截。截图、日志都放在仓库外，再用环境变量指过去：

| 环境变量 | 放什么 |
|---|---|
| `CURREN_DATA_DIR` | 软件的数据目录，里面有 `sidecars/onnxruntime.dll` 和 `ocr` |
| `CURREN_NATIVE_DIR` | 720 × 1280 的技能商店原图 |
| `CURREN_SHOP_DIR`、`CURREN_REPLAY_DIR` | 技能商店和技能进化的连续截图 |
| `CURREN_DAILY_FRAMES` | 日常页面的截图 |

```powershell
cargo test -p uma-engine --lib vision_skill_shop::cn_shop_tests::replays -- --ignored
cargo test -p uma-engine --lib cn_evolution_replays -- --ignored
cargo test -p uma-engine --test vision_daily_cn -- --ignored
```

这些测试按文件名找截图，需要哪些文件写在各测试的开头。改识别代码时，建议先用自己的截图补一条同类测试，再改代码。

技能商店的验收要核实每一行的技能编号和价格、有没有滑到底、整单核对和点击次数。整局养成的验收还要记下起点、终点、有没有人接管，以及每次暂停的原因。截图回放通过，不能说明整局不用人接管。
