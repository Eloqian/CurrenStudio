# 游戏数据

软件需要知道协助卡有什么效果、比赛在哪一回合、技能多少点。这些数据放在 `resources/game_data/`，随软件附带，都是可以直接打开看的 JSON。数据只对应国服。

`manifest.json` 记录每个文件的来源、许可和 SHA-256。文件或校验值对不上时，软件会提示数据不完整，不会使用。改了数据要一起更新校验值。

每个文件都是 `{"version": 1, "client": "国服版本号", "entries": [...]}`，每条数据占一行，按 `id` 从小到大排列，`id` 不能重复。写明“可省略”以外的字段都必须写，没有效果写 0，不能不写。回合从 1 开始数，全程 78 回合。五维顺序是速度、耐力、力量、毅力、智力。

## cards.json 协助卡

| 字段 | 含义 |
|---|---|
| `id`、`name`、`rarity` | 游戏内编号、卡名、稀有度（1 R，2 SR，3 SSR） |
| `chara_id`、`chara`、`nickname` | 角色编号、角色名、常用简称（可省略） |
| `type` | `speed` `stamina` `power` `guts` `wit` `friend` `group` |
| `effects` | 卡的数值，见下。没整理过的卡写 `null` |

`effects` 不是 `null` 时：

| 字段 | 含义 |
|---|---|
| `source` | 数值从哪来，必填 |
| `unique` | 固有效果 `{"type": 编号, "params": [6 个整数], "from": 从第几次突破起生效}`，没有写 `null`。一开始就有的 `from` 写 0；SSR 要 40 级、SR 要 35 级才解锁的写 2 |
| `hint_skills` | 这张卡能给的技能提示，技能 `id` 列表，没有写 `[]` |
| `levels` | 固定 5 项，依次是未突破到满破 |

有些固有是固定加成，直接加在 `levels` 里，这时 `unique` 写 `null`。还没解锁的那几档不能加。

`levels` 的每一项：

| 字段 | 含义 | 单位 |
|---|---|---|
| `friendship` | 友情加成 | % |
| `mood` | 干劲效果提升 | % |
| `training` | 训练效果提升 | % |
| `stat_bonus` | 五维加成和技能点加成，共 6 个数 | 点 |
| `hint_stat_bonus` | 触发提示时的五维和技能点，共 6 个数 | 点 |
| `wit_recovery` | 智力友情训练回复体力 | 点 |
| `hint_rate` | 提示发生率提升 | % |
| `specialty` | 得意率提升 | 点 |
| `failure_down` | 失败率下降 | % |
| `energy_down` | 体力消耗下降 | % |
| `race_bonus` | 赛后加成 | % |
| `initial_bond` | 开局时的羁绊 | 点 |

卡组里只要有一张卡的 `effects` 是 `null`，AI 就算不了训练：自动养成会停下，跟随建议不给训练建议，界面会写明是第几张卡。

### 收录范围

国服 2.6.0 客户端里有 404 张卡，其中 402 张有数值。两张理事长的友人卡（10109、30207，国服还没开放）和剧本里的理事长怎么一起算还不清楚，AI 暂时用不了。游戏更新后新出的卡要等软件更新，欢迎按上面的格式补，或者提一个 issue。

## trainees.json 角色

`id`、`name`（服装名）、`chara_id`、`chara`、`nickname`（可省略）、`growth`（五维成长加成，%），以及养成目标：

| 字段 | 含义 |
|---|---|
| `race_turns` | 不管剧情怎么走都必须参赛的回合 |
| `race_ids` | 和 `race_turns` 一一对应的比赛 `id`。不同剧情跑不同比赛，或者不在 `races.json` 里时写 0 |
| `branch_races` | 看剧情才知道在哪一回合的比赛。每组是 `[[回合, 比赛 id], ...]`，默认剧情排最前；只有一项表示不一定有这场 |
| `place_goals` | 名次目标：从 `from` 回合起，到 `turn` 回合为止，在 `grade` 以上的比赛里进前 `rank` 名 `count` 次。`from` 是上一个目标的下一回合 |
| `fan_goals` | 粉丝目标，`[[回合, 粉丝数], ...]` |

没有的写 `[]`。总决赛三场每个角色都有，不写。

## races.json 比赛

`id`、`name`、`grade`（`GⅠ` `GⅡ` `GⅢ` `OP` `Pre-OP`）、`track`、`surface`（`草地` `泥地`）、`distance`（米）、`distance_type`（`短距离` `英里` `中距离` `长距离`）、`fans`（参赛需要的粉丝数）、`turns`（可以参赛的回合）、`win_fans`（第一名得到的粉丝数，不含加成）。零胜战和新人战不收录。

26 场 Pre-OP 比赛以前误写成 GⅡ，养成 AI 就是用那份赛程训练的。所以只有送给模型的赛程仍把它们当 GⅡ，其他地方都用真实等级，见 `crates/uma-engine/src/vision_uaf_static.rs`。

养成目标、比赛等级和第一名粉丝数从本机国服客户端的 `master.mdb` 读出：

```powershell
python tools/export_career_goals.py --mdb master.mdb
```

## skills.json 技能

`id`、`name`、`group`（同一族技能的编号）、`rarity`、`rate`、`grade`（评价分）、`cost`（基础技能点）、`order`（游戏内排序）、`category`、`icon`（图标编号）、`styles`（限定的跑法：`front` `pace` `late` `end`）、`distances`（限定的距离：`sprint` `mile` `medium` `long`）、`surfaces`（限定的场地：`turf` 草地，`dirt` 泥地）。没有限制写 `[]`。大逃在游戏里也算领跑，写 `front`。

`rate` 小于 0 是负面技能。

`icon` 决定颜色：1 开头的五位数是绿色，2002、2003、2011 开头是蓝色，其他 2 开头是黄色，3 开头是红色。最后一位 1 是普通，2 是金色。其他图标不算任何颜色。去掉最后一位就是技能做什么，例如 2002 是回体力，2004 是加速，对应关系见 `crates/uma-brain/src/skill_types.rs`。

`icon`、`styles`、`distances`、`surfaces` 从本机国服客户端的 `master.mdb` 读出，只有技能的每种发动条件都有限制时才写：

```powershell
python tools/export_skill_types.py --mdb master.mdb
```

## events.json 事件

`id`、`name`、`trigger`（谁触发的）、`choices`。`choices` 按画面上选项的顺序排列，每个选项是一个列表，放它可能出现的几种结果。

事件 809044007「也在你的心中点亮明灯」的两个选项按 2026 年 12 月的国服录屏核对。上排是「有个超级可爱的魅力人物……」，下排是「有一个品味爆棚的人……」。选项顺序和效果保持不变。

每种结果有 `option`（选项文字），以及下面这些有才写的字段：

`energy_delta` 体力，`mood_delta` 干劲，`stats` 五维，`stats_sum` 五维合计（含随机项），`skill_pt` 技能点，`bond_delta` 羁绊，`hint_lv` 和 `skill_names` 技能提示，`has_skill_hint`，`learned_skills` 直接学会的技能（写国服技能名，不用花技能点），`conditions` 获得的状态（国服客户端的状态编号，见下），`conditions_by_chance` 状态只是有可能获得，`has_good_buff`、`has_bad_buff`，`buff_tier` 选答案时按哪一档算（`Good` `PracticeGood` `Charm` `Cutler` `Bad`；`Charm` 也包括引人瞩目，不能拿来当状态名），`ends_chain` 连续事件中断，`cures_illness` 治好负面状态，`unique_lv_up` 固有技能升级，`max_energy_delta` 体力最大值（不会回复体力，和 `energy_delta` 分开写），`sport_level_delta` U.A.F. 全部竞技等级，`opens_outings` 以后可以一起外出，`failure` 失败时的结果，`has_unparsed_effects` 还有没整理的效果，`notes` 给玩家看的文字，写数值表达不了的效果（例如“随机一种属性 +10”），不参与自动选答案。`stats_sum` 有一部分不知道落在哪一维时，也写在 `notes` 里。

用到的状态编号：1 熬夜倾向，2 爱偷懒，4 长胖倾向，6 拙于练习，7 才能出众，8 惹人喜爱◯，9 引人瞩目，10 善于练习◯，25 积极乐观，26 幸运体质，27 炽热誓言·短距离，28 坚定不移的誓言·短距离，29 炽热誓言·英里，30 坚定不移的誓言·英里，32 放松的心得，102 热情领域：引领众人的始祖，103 热情领域：不断缔造传奇的人们。`conditions` 有两个编号又写了 `conditions_by_chance` 时，只会获得其中一个。

都留岐凉花的事件按满破的协助卡记。游戏给的不一定出现的好处（例如“随机治好 1 个负面状态”）写在 `failure` 之外，没出现时的结果写在 `failure` 里。

下面这些来自 GameTora 公开的日服资料，还没有在国服的“选项效果”窗口里核对过，遇到时欢迎核对（斜杠后是第几个选项）：

- 连续事件中断：809008004/2、820023001/2、820029001/3、830007002/2、830048001/2、830058002/2、830063002/2、830074002/2、830169001/2、830174002/2，830112001/1 失败时。
- 以后可以一起外出：809001004/1、809006004/1 成功时、809006004/2。
- 全部效果：801103002/1、820060002、830174002、830189002。

比赛胜利、入围、落败和其他约 900 个选项原来没有效果，2026 年 12 月按 [BWiki](https://wiki.biligame.com/umamusume/) 上的数值补上。只取了数值，文字是我们自己写的，还没有逐条在游戏里核对。Wiki 和游戏的“选项”窗口不一致时以游戏为准：例如新年的抱负，Wiki 写国服 +10，游戏里是 +25。还有约 60 个选项没有查到效果。

没有收录的事件按固定规则处理，不会停下来，除非打开了“遇到不认识的事件时停下”。跟随建议遇到没收录的事件不给建议。2.6.0 新增的卡还没有事件数据。

## 更新数据

一次改动写清楚改了哪张卡或哪场比赛、国服哪个版本、从哪里看到的。改完运行：

```powershell
python tools/update_manifest.py resources/game_data
cargo test -p uma-brain game_data
```

不接受整包导出的游戏数据库文件。
