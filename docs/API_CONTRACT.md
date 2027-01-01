# Curren Studio 本机控制接口

本文定义 UAF 单剧本公开版的目标契约，供前后端同步实现。

## 配置结构

`GET /api/config` 返回以下 JSON 对象。字段右侧是新安装的默认值。对象的默认值由其下各行组成。数组元素中的“必填”表示添加该条目时必须提交该字段。五项属性依次为速度、耐力、力量、毅力、智力。回合从 1 开始，UAF 全程 78 回合。

取消了的设置项在设置文件、方案、方案包和请求里仍能读入，读入后丢掉，也不再返回。名单在 `crates/uma-core/src/config/retired.rs`。其他不认识的字段照常拒绝。

下列类型描述 JSON 的取值范围。布尔值为 `true` 或 `false`。整数 `u8` 为 0–255，`u16` 为 0–65535，`u32` 为 0–4294967295，`u64` 为 0–18446744073709551615，`i8` 为 −128–127，`i32` 为 −2147483648–2147483647，`i64` 为 −9223372036854775808–9223372036854775807。JavaScript 客户端只写可精确表示的整数。`string` 是 UTF-8 文本，`char` 是一个 Unicode 字符。`T?` 允许显式 `null`，`T[]` 是 JSON 数组，`T[5]` 固定五项，`map<K,V>` 是 JSON 对象，整数键用十进制字符串表示。所有配置对象的键均必填，包括默认值为 null 的键、数组内的对象和空列表。GET 返回全部默认值或已保存的完整配置。未注明额外限制的字符串没有固定词表，整数以该类型为界。字段旁注明的“生效”范围描述使用该设置时的行为。

### 设备、服务与批次

```text
device
  mumu_root                string  = "C:\\Program Files\\Netease\\MuMuPlayer-12.0"   # JSON 路径，这里没有 MuMuManager.exe 时改用正在运行的 MuMu 的安装文件夹并保存
  instance_index           i32     = -1     # 自动发现，非负数指定实例
  instance_player_name     string? = null   # MuMu 实例显示名
  app_package              string  = "com.bilibili.umamusu"
  app_cloned_index         i32     = 0      # Android 应用分身序号
  capture_fps              u32     = 20     # 配置上限取 1–60，运行时最高 30 帧/秒
server
  control_api_port         u16     = 18936  # 本机控制端口，0 请求系统分配
policy
  max_runs                 u32     = 1      # 取值 1–999，同一次手动启动的养成局数。养成途中改小，正在进行的一局仍会做完
  allow_free_factor_reroll bool    = false
```

### 开局与继承

```text
prep
  trainee_id                        u32?         = null    # 在角色列表里找到后点选，以页面上方的名字为准
  borrow_card_id                    u32?         = null
  fallback_borrow_card_ids          u32[]        = []
  deck_preset                       u8?          = null    # 1–10，按页面下方的圆点认，改过名字也可以
  preserve_current_parents_and_deck bool         = false   # 角色、种马和自己的卡都不动，借的卡空了就按下面的设置再借
  tp_recovery                       TpRecovery   = "wait"
  require_mlb_friend                bool         = false
  prefer_friend_only                bool         = false
  max_friend_picker_refreshes       u8           = 10
  double_tp_event                   bool         = false   # 活动期间开启选双倍、关闭选单倍。活动结束后不起作用，不用关
  event_difficulty_tier             u8           = 0       # 0 普通模式，1 挑战训练员技能考试
  stop_before_start                 bool         = false   # 停在最后的开局确认，不花 TP。只有无界面程序的设置文件里有用，桌面软件读自己的设置和方案时总是当作 false
  stop_before_skills                bool         = false  # 到买技能的回合、养成结束页、进化页各停一次，继续后不再停
  stop_before_factors               bool         = false
  time_saver_mode                   bool         = false
  legacy_self_filter                ParentFilter = 见下
  legacy_friend_filter              ParentFilter = 见下

ParentFilter
  reset_before_apply        bool          = true
  blue_stats                Stat[]        = []
  blue_min_stars            StarFloor     = "any"
  blue_include_ancestors    bool          = false
  red_aptitudes             AptitudeTag[] = []
  red_min_stars             StarFloor     = "any"
  red_include_ancestors     bool          = false
  unique_trainee_id         u32?          = null
  unique_min_stars          StarFloor     = "any"
  unique_include_ancestors  bool          = false
  favorite_marks            Favorite[]    = []
```

`TpRecovery` 可取 `wait`、`drink_only`。`wait` 不用任何道具：TP 不够时关掉回复弹窗，按每 10 分钟 1 点等自然恢复，到点后自己开局。等待期间 `latest_flow_intent` 是 `Wait`，`reason` 固定为 `await natural TP`，不算卡住。`drink_only` 先用能量饮料，药用完后同样等自然恢复，不花萝卜和宝石。旧配置里的 `allow_carrots` 按 `drink_only` 读入。道具列表里没有读到能用的能量饮料时，或出现萝卜、宝石不足和充值、购买的提示时，只点“取消”或“关闭”，然后等自然恢复。使用确认弹窗写明是哪种能量饮料、持有数正好少 1 时才点“确定”，不看它是怎么打开的。点了 20 秒持有数还没变，就按没用掉处理，再点一次。

`trainee_id` 不为空时，脚本在角色列表里从当前位置往下找，到底后再往回找一遍。点了以后页面上方的名字不对，就换下一个看起来像的，整个列表都没有时报告 `trainee_missing`。从主页开始的运行只在角色列表页核对名字；从最终确认页开始、那里又读不到这个名字时，先回主页重选一次。游戏自己的筛选不会改动，被筛掉的角色找不到。

`event_difficulty_tier` 为 1 时，每局开始前在「选择养成模式」里选训练员技能考试。活动期间以外游戏不弹出这个选择，这时按普通模式开局，不会停下。弹窗里的选项读不出来，或没有要选的那一项时，看 4 秒后点“确定”，沿用游戏上次的选择。运行从编成页或最终确认页开始时，先回主页，才能看到这个选择。

没有设置种马条件时，用游戏里已经选好的一对。只有缺种马、「继续」不能点时才点「自动选择」。`preserve_current_parents_and_deck` 打开时，「继续」和「开始养成！」能点就点，不要求认出每位种马和每张卡；「继续」是暗的，报告 `parent_missing`。

设置了借来的种马条件，但当天次数用完或好友里没有符合的，第二位改用自己的种马；第二位本来就有的保持不动。自己的种马按筛选结果从前往后选，选不上的跳过，一位都没有时报告 `parent_missing`。

借来的卡在列表里点选时已经核对过。回到编成页后，只有第 6 格是空的，或显示另一张卡，才重新打开列表。刷新按钮读不到时继续看，刷新次数真正用完才报告 `borrow_card_missing`。

`RpRecovery` 仅可取 `wait`、`drink_only`。补 TP、RP、闹钟、因子重抽、招募及商店均禁止使用萝卜。`Stat` 可取 `speed`、`stamina`、`power`、`guts`、`wit`。`StarFloor` 可取 `any`、`at_least2`、`only3`。`AptitudeTag` 可取 `turf`、`dirt`、`sprint`、`mile`、`medium`、`long`、`front`、`pace`、`late`、`end`。`Favorite` 对应游戏内收藏标记，可取 `unset`、`carrot`、`rice`、`juice`、`chocolate`、`cake`、`diamond`、`spade`、`heart`、`club`、`shoe_pink`、`shoe_green`、`shoe_yellow`、`shoe_blue`、`shoe_red`、`handshake`。

### 训练、赛事与事件

```text
training
  groups                 StatGroup[]   = [{"label":"五维 600 · 追总评","targets":[600,600,600,600,600],"priorities":[1,1,1,1,1]}]
  deficit_penalty_x10    u16           = 60     # 0–120，除以 10，读取旧设置时超出按 120
  overflow_discount_pct  u8            = 100    # 生效 0–100，除以 100
  skill_pt_scale_pct     u16?          = 100    # 生效 20–300，显式 null 时按 135% 计算
StatGroup
  label                  string        必填
  targets                u16[5]        必填     # 0–2000，读取旧设置时超出按 2000，0 表示此维无目标，最多五组
  priorities             u8[5]         必填
scenario_extras
  uaf_model                     UafModel = "shared_r83_search_fast"  # 总是写出，旧文件里没有时用默认值，下一次计算就生效
  uaf_search_threads            u8|null  = null                      # 推演程序的线程数，1–16。null 用处理器线程数的四分之一，最少 2，最多 8。只影响快慢
races
  enable_optional_g1        bool              = false
  enable_fan_farming        bool              = false
  target_fans               u32               = 0
  preferred_style           Style             = "auto"
  max_alarms_per_run        u8                = 0
  target_races_by_turn      map<u16,u32>      = {}     # 键 0..77，值为正的赛事 ID
  skip_won_repeats          bool              = false
  max_alarms_per_race       u8                = 0     # 0 表示采用每局上限。免费闹钟也算一次
  alarm_phase               all | years1_to3 | finals_only | g1_only = "all"   # 免费闹钟同样遵守。g1_only：决赛和认不出等级的比赛不重赛
  per_race_style_overrides  map<u32,Style>    = {}
  single_front_style        Style?            = null
  min_aptitude_grade          char?           = null
  min_surface_aptitude_grade  char?           = null
  min_distance_aptitude_grade char?           = null
  debut_style               Style?            = null
  finals_style              Style?            = null
  smart_optional_race       bool              = false
  goal_check_lead_turns     u8                = 3
  follow_reservations       bool              = false
  allow_consecutive         bool?             = true   # 连续参赛提示：true 参加，false 不参加，null 停下来问。目标赛事和养成目标当天需要的比赛总是参加
events
  prefer_energy             bool              = true
  overrides                 map<u32,i64>      = {}     # 事件 ID → 选项下标，从 0 开始
  pause_on_unknown          bool              = false
  vitality_rules            bool              = false
```

当多个选项先于标题出现时，最多等 4 张新画面再作答。单项指定优先于通用设置。标题缺失、没匹配到或有多个候选时，卡莲还会按顺序核对所有选项的完整文字，忽略标点。只有事件唯一、选项行数一致且与已知角色和标题没有冲突，才可据此采用该事件的指定。另一事件的每一行都包含这些文字时，可能漏读了前后缀，不凭这些短句作答。这条核对不改变动态选项的行号映射。仍然无法判断时按既有策略处理，包括固定选项和 `pause_on_unknown`。

训练目标按速、耐、力、根、智顺序填写，默认五项都是 600、优先级都是 1，`overflow_discount_pct` 和 `skill_pt_scale_pct` 都是 100，`deficit_penalty_x10` 是 60。

UAF 养成固定使用 R9。旧字段 `scenario_extras.uaf_model` 现在只表示推演档位，默认快速，改了以后从下一次计算起生效。值里的 `r83` 是为了读旧设置留下的，不代表模型版本。两档都从软件文件夹的 `resources/models` 读取 `uaf_shared_r9.onnx` 和 `uaf-search-r9/uaf-search.exe`，安装包里带着，两个文件都需要同名的 `.sha256` 文件。推演程序目录里的网络、权重、数据库和校验表需要整套保留，程序启动时会逐个核对。

网络先给所有可选动作打分，两档都取最好的五个往后推演到养成结束，差别只在推演次数：快速每个动作最多 1,024 次，完整最多 4,096 次。明显落后的动作会提前停下。

卡组可以带都留岐凉花以外的友人和团队卡，也可以带几张。送给程序的 1,634 个数里，这类卡的进度（卡槽第 5 位）只有两种值：训练页上看到团队卡的友情训练时为 1（情热中），其他时候为 -1/3（看不出）。程序对看不出的进度在每条推演里各抽一次，不当作 0。

| 设置值 | 推演程序参数 | 决策来源 |
| --- | --- | --- |
| `shared_r83_search_fast` | `--profile fast` | `uaf_search_r9` |
| `shared_r83_search` | `--profile full` | `uaf_search_r9` |

载入旧设置或方案时，`shared_r82_search` 对应完整。`classic`、`shared_r82`、`shared_r82_search_fast`、`shared_r83` 和缺省值对应快速。保存时只写入表中的两个值。无法识别的值会报错。原有的赛程、卡组和技能设置不变。

推演程序必须报告 `r9`、所选档位和匹配的模型校验值。加载失败时，开始养成会返回 409 `uaf_solver_model_unattached`，详情包含失败原因。脚本不会改用旧网络或跳过推演。运行中关掉 `parity.official_auto` 而没有可用的网络时，保存后以同一原因暂停。日常任务和 `parity.official_auto` 仍可使用。

`Style` 可取 `auto`、`front`、`pace`、`late`、`end`、`runaway`。`RaceGrade` 可取 `g1`、`g2`、`g3`、`op`、`pre_op`、`maiden`。

`target_races_by_turn` 的 JSON 键是从 0 开始的回合数字字符串。例如 `{"45":1018}` 表示在第 46 回合参加编号 1018 的比赛。空表时按额外 G1、粉丝和预约等选项自动选赛。表非空时只参加指定日期的比赛和养成强制赛。普通指定赛无法参加时跳过。出道战没赢时，从下一回合起先跑零胜战，直到取得首胜，再按赛程继续；零胜战当天都不能参加就照常训练；整张赛事一览里没有零胜战，就当作已经取得首胜，按赛程继续。下面两种养成目标会在空闲的日期加比赛，有没有赛程都一样，不会暂停，也不会顶掉玩家当天指定的比赛：

- 粉丝目标：按缺的粉丝数和剩下的日期算。每个日期取当时粉丝够参加、场地和距离都是 B 以上的比赛里第一名粉丝最多的一场，指定了比赛的日期只算那一场。之后的日期少赢任何一场就不够时，当天参赛。先选场地和距离都合适的，再看粉丝数；全赢也不够时，不合适的也参加。现有粉丝没读到时，改用老办法：离截止不超过 `goal_check_lead_turns` 回合，而且之后到截止前没有指定赛。`goal_check_lead_turns` 为 0 时不检查粉丝。
- 名次目标（例如 GⅢ 以上前 3 名 4 次）：来自角色资料的 `place_goals`。之后还能参加的合适日期不多于还差的次数时，当天参赛，选达标的比赛里等级最低的。参赛需要的粉丝不够时，先按上一条攒粉丝。只算亲眼看到的名次；有回合没看到时，按最多还差几次算。游戏弹出“目标达成次数不足”时，以上面写的次数为准；弹窗当天那场比赛只有和亲眼看到的次数对得上才算进去。达标的比赛认不出是哪一场时，当天照常训练，下一天再找。

两种目标都用最后一次读到的适性：继承只会让适性变好，以前合适的现在也合适。没读到的适性不排除任何比赛，否则没读到之前每天都要参赛；跟随不按目标安排比赛，只用同一套计算给出 `goal_due`。

截止回合当天参赛算不算还没有确认，所以两种都不指望那一天，但名次还差时当天仍会参加。

旧设置文件里的 `objective` 会被读过并丢弃，不再写出。`training.scheduled_actions`、`scenario_extras.uaf_prefer_consultation_save`、`scenario_extras.uaf_heat_up_auto_trigger`、`parity.skill_checkpoints` 和 `parity.race_training_overrides` 也一样，这些设置从来没有页面。

`enable_fan_farming` 只在 `target_races_by_turn` 为空、`target_fans` 大于 0 时有用。粉丝数只印在赛事一览里，所以从第一个能自选比赛的回合起打开一览来读，不够就参加粉丝最多的比赛。读到的数字本局一直记着，达到目标后不再为它打开一览。

`allow_consecutive` 为 null 时，自选比赛遇到连续参赛提示会停下，`reason_code` 为 `operator_required`，`detail` 为 `consecutive race requires explicit approval`。提示还开着时点继续，就参加这场；玩家先点了“取消”回到养成主页再点继续，这回合就不参加。

`skip_won_repeats` 是必填布尔值。开启后，本局第二年已确认获得第一名的比赛，如果第三年同一日期指定了相同赛事 ID，就跳过该次自选报名。强制赛仍照常参加。跳过的日期不再计入截止前可用的指定赛，也不计作缺席。GET 返回的原定赛程保留全部日期。

适性下限接受 S、A、B、C、D、E、F、G，大小写均可。场地和距离各自优先采用本项下限，为 `null` 时继承 `min_aptitude_grade`。三个字段均须随完整配置传入。

### 技能与因子

```text
skill_prefs
  buy_timing               after_inheritance | before_races | chosen_turns = after_inheritance  # 等于默认值时省略
  buy_rule                 configured_only | best_value = configured_only                       # 等于默认值时省略
  skill_types              SkillTypes           # 可省略，等于默认值时省略。养成结束后剩下的点数按类型买
  leftover_rule            by_type | best_value = by_type   # 等于默认值时省略。养成结束后剩下的点数按类型买，还是按价值搭配
  end_only_skill_ids       u32[]                = []   # 可省略，空时省略。只在养成结束后买的技能
  skill_order              u32[]                = []   # 可省略，空时省略。同一档里先买哪个
  surface                  turf | dirt          = "turf"  # 养成技能赛事先验的场地
  avoid_double_circle      bool                 = false
  max_discount_only        bool                 = false
  must_buy_skill_ids       u32[]                = []
  banned_skill_ids         u32[]                = []
  mid_run_buy_turns        u16[]                = []
  min_pt_to_buy            u32                  = 0
  pre_race_min_sp          u32?                 = null
  pre_race_spacing_turns   u16                  = 6
  staged_budgets           StagedBudget[]       = []
  skill_priorities         map<u32,i8>          = {}  # 调整技能权重时生效 −4 至 3
  skip_unknown_skills      bool                 = false
  skip_skill_evolution     bool                 = false
SkillTypes
  order                    SkillTypeRow[7]      # 每种颜色正好一次，排在前面的先买
  styles                   (front | pace | late | end | runaway)[] = []   # 空为不限
  distances                (sprint | mile | medium | long)[]       = []   # 空为不限
SkillTypeRow
  color                    gold_blue | blue | green | gold_yellow | gold_red | yellow | red
  general                  bool                 # 买没有跑法和距离限制的
  style                    bool                 # 买限定跑法的
  distance                 bool                 # 买限定距离的
StagedBudget
  min_turn                 u16                  必填
  max_turn                 u16                  必填
  max_spend_pt             u32?                 = null
  reserve_pt               u32                  = 0
  allowed_skill_tiers      u32[][]              = []
  allow_fallback_skills    bool                 = false
factor_targets
  max_tp_per_reroll        u32?                 = null  # 每次重抽最多花多少 TP，null 为不花。萝卜和金币从不使用
  stop_on_target_3star     bool                 = false  # 选定的一组含目标 3 星时，这一局结束回到主页后停下，不再开始下一局
  blue_weights             u32[5]               = [0,0,0,0,0]
  red_weights              map<string,u32>      = {}
  green_weight             u32                  = 10   # 可省略
  white_weights            map<string,u32>      = {}   # 可省略。白因子名 → 权重，○ 可写可不写
  white_order              string[]             = []   # 可省略，空时省略。同分白因子在设置页的显示顺序，没写的排在后面。不参与评分
  white_weight             u32                  = 10   # 可省略。没有单独设置的白因子，几星都是这个分
  star_percent             StarPercent          # 可省略。一、二、三星各得权重的百分之几，和默认相同时不写进文件
  groups                   FactorGroup[]        = []
  order                    string[]             = []   # 可省略。指定因子通行证生效时，养成结束要指定的因子，最多 3 个，前面的不能选就试后面的。speed、stamina、power、guts、wit 或 red_weights 的名字。只用通行证，不花宝石；空着就直接完成
StarPercent                                            # 写入时 blue、red、white 必填。整数 0–1000，星数越多不能越低
  blue                     u16[3]               = [20,30,100]
  red                      u16[3]               = [20,30,100]
  green                    u16[3]               = [50,80,100]  # 固有技能因子。省略时复制本方案的 white
  white                    u16[3]               = [50,80,100]  # 单独设置的白因子
FactorGroup
  min_blue_stars           u8                   = 0
  blue_stats               u8[]                 = []   # 速、耐、力、毅、智的下标 0–4
  min_red_stars            u8                   = 0
  red_tags                 string[]             = []
  required_white_tags      string[]             = []
  min_white_stars          u8                   = 0    # 可省略。白因子至少几星才算数
  min_white_count          u8                   = 0    # 可省略。上面的名字至少有几个，0 为全部。没写名字时按任意白因子计数
  weight                   u32                  = 0
```

每个因子的得分是权重 × 对应星数的百分比 ÷ 100，可能带小数。没有单独设置的白因子不看星数，固定得 `white_weight`。旧方案缺少 `green` 时读取本方案的 `white`，然后两者可独立修改。绿色与白色比例相同就省略 `green`，不同时保存四种比例，需用 0.1.9 或更新版本导入。旧文件里的 `star_points` 能读入，但不再使用，保存时去掉，其他分数不换算。一组因子的总分是各因子得分加上所满足条件组的 weight（取最高一组）。五项 `blue_weights` 全为 0 时各项都按 100，`red_weights` 为空时各项都按 50，否则没写的红因子得 0 分。比较时先看是否满足条件组，再看总分，再比蓝因子得分和红因子得分。完全相同时留最左边的一组，也就是最新的一组。打开 `stop_on_target_3star` 时，满足条件组之后先看有没有目标 3 星，再看总分。

有免费次数时总是先用完再选，因为游戏会保留每一次的结果，所以免费重抽前不看这一组的因子，也不登记；允许花 TP 重抽时先看，因为抽到想要的就不再花。抽到满足条件组或目标 3 星的一组后，不再花 TP 重抽，之前几次抽到的也算。重抽的价格以按钮旁印的为准，确认窗口里前后两个训练值相同就是免费，不同就是差多少花多少。价格超过上限、要花萝卜或金币，或者两处都看不清时，点取消，这一局不再重抽，从已有的几组里选。

没读清的白因子不算分。蓝因子或红因子没读清的一组不参加比较，几组都这样时留下当前显示的一组。最后的确认窗口写着别的蓝、红因子时，取消一次并重新比较，再选到同一组就确定。

目标 3 星指条件组里要求的 3 星蓝因子或红因子。没有条件组时，只有同色里分数最高的那一项算目标，并列最高的都算。只有一种颜色设了分数时，另一种颜色没有目标，两种都没设时任意 3 星蓝因子或红因子都算。

`buy_timing` 决定养成中途什么时候打开技能列表，养成结束后的那一次始终保留。`after_inheritance` 在第 31、55 回合起第一个能打开技能列表的主页各去一次，重启不会重去也不会漏掉。`before_races` 按 `pre_race_min_sp` 和 `pre_race_spacing_turns` 在比赛前去。`chosen_turns` 按同样的办法，从 `mid_run_buy_turns` 里的每个回合起各去一次。目标赛事当天的主页打不开技能列表，会顺延到下一个能打开的回合。三种方式都要求技能点不低于 `min_pt_to_buy`。

`prep.stop_before_skills` 为 true 时，这些回合改为停下来等玩家买，没有点名技能也停。点继续就算买过了：停在技能列表里时程序自己退出去，购物车里还有没确认的技能时会再停一次。养成结束页和进化页各停一次，点继续后程序接着走，进化页上玩家已经勾选的保留。

`skip_skill_evolution` 为 true 时，进化页上每个金技能都选“不进化”再点确定，后面的剧本进化页也不选。为 false 时，某个金技能的进化全部在 `banned_skill_ids` 里，就只给它选“不进化”。一个金技能有两种进化时，先看玩家有没有点名，再看是否适合 `skill_types.styles`、`skill_types.distances` 和 `surface`：设置的每一项都用得上的最先，只有一部分用得上的其次，全都用不上的最后，跑法或距离空着算全部。是否适合无论 `buy_rule` 和 `leftover_rule` 是什么都算；点名只在 `buy_rule` 为 `configured_only` 时算，小于 0 的优先级一直算。还分不出时留已勾选的，再取编号大的。剧本进化页为 false 时也勾选：点名的，以及 `skill_types.styles`、`skill_types.distances` 和 `surface` 至少有一部分用得上的。全都用不上、优先级小于 0、写进 `banned_skill_ids` 或没有数据的不勾。`prep.stop_before_skills` 为 true 时这一页不添也不减，保留玩家勾选的。

`buy_rule` 为 `configured_only` 时，中途只买 `must_buy_skill_ids` 和 `skill_priorities` 中大于 0 的技能：必买最先，再按 3、2、1 的优先级，同级先买得更多、再看价值。继承固有技能只有点名才买。旧文件里的 `buy_inherited_unique` 会被读掉，不再起作用。必买只表示最先买：商店没有、点数不够或写进了 `banned_skill_ids` 时跳过，途中和结束后都不会因此停下。养成结束后先买这些，剩下的点数按类型买其他技能，见“按类型买”。金技能和 ◎ 按下面几段处理。一个都没设置时中途不打开技能列表，`latest_skill_plan.degradation_reason` 为 `no_configured_skills`。`best_value` 始终按价值搭配，途中和结束后都不看 `must_buy_skill_ids`、大于 0 的优先级和 `end_only_skill_ids`，只有 `banned_skill_ids` 和小于 0 的优先级还有用。

金技能在 `configured_only` 下满足任一条件才会在中途购买：金技能自己在 `must_buy_skill_ids` 或优先级大于 0；或者它的白技能（○、◎ 也算）是这样设置的，而且金技能自己没有写进 `skill_priorities`。后一种情况沿用白技能的优先级，按画面上的价格付款，白技能还没买时这个价格包含白技能。金技能在 `banned_skill_ids` 里时一定不买。想只买白技能，就禁用金技能，或给它写一个不大于 0 的优先级。

○ 和 ◎ 都设置了时，◎ 排在其他所有设置的技能之后：中途只在买完其他技能还有点数时才买，养成结束后只按它多出来的因子概率和其他技能比较。◎ 是必买，或者只设置了 ◎ 没设置 ○ 时，按自己的优先级买。

`skill_order` 给同一档的技能排先后，途中和结束后都算，`end_only_skill_ids` 也算一档。排了的技能逐个比较：先看第一个能不能买，再看第二个，贵的也不会让给后面几个便宜的；买不起的跳过。同一档里没排的排在后面，仍然先买得更多、再看价值。排了的 ◎ 按自己的位置买，不再等其他技能。没有自己位置的金技能，排在同一档排了的技能之后。只写在这里、没有设置档位的技能不会因此购买。

**按类型买**：`configured_only` 在养成结束后按这个顺序比较，前一档能多买一个就先买，不看价值：

1. 必买，再按优先级 3、2、1。
2. `end_only_skill_ids`。它的金技能没有单独设置时也算。
3. 治好负面技能。
4. `skill_types.order` 里勾选的类型，从前往后。
5. 没勾选、但适合所选跑法和距离的技能。
6. 其他技能，主要是别的跑法和距离专用的，按价值买。

`leftover_rule` 为 `best_value` 时，前 3 步不变，剩下的点数不再走第 4、5 步，全部按价值搭配，不看颜色、跑法和距离。只在 `buy_rule` 为 `configured_only` 时有用。

`order` 的默认值（颜色：通用、跑法、距离）：gold_blue ✓✓✓，blue ✓✓✗，green ✗✓✗，gold_yellow ✓✓✓，gold_red ✗✗✗，yellow ✓✓✓，red ✗✗✗。颜色没写全或写了两次时拒绝保存。金色的绿技能也算 green。同时限定跑法和距离的技能，两项都勾选、都适合才算。能用在两种跑法的技能，选了其中一种就算适合。选了 `runaway` 时，领跑专用的技能算适合。

同一档里先买得更多，再看价值。价格包含白技能的金技能，金的和白的各算在自己的颜色里。没点名的 ◎ 不算新技能，只在第 6 步按多出来的因子概率比较。得 0 分的技能和优先级小于 0 的技能不进第 4、5 步。没点名的金技能，价格里包含禁用的白技能时不买。

`end_only_skill_ids` 里的技能在养成途中一定不买（`best_value` 除外）。唯一的例外是它是金技能的前一步，而且金技能自己是必买或优先级大于 0。同时写在必买或优先级里时，仍然等到结束。

养成结束后的价值按 `factor_targets` 里的白因子得分计算：`white_weights` 的名字就是技能名去掉 ○、◎，没写的技能用 `white_weight`，得 0 分的技能不拿来凑点数。单独设置的技能按各星数的出现概率折算 `star_percent.white`，默认约为权重的 76%，没写的技能不折算。得分只看彼此的比例。必买和优先级大于 0 的技能至少按没单独设置的白因子的两倍计算。两项都没改动时，剩余点数的买法和不设置时一样。

养成结束后如果连续三次都核对不了购物车，会改成一次只买一个技能，每次都核对点数刚好减少。必买技能仍排在最前，但单独买也核对不了的技能会被跳过，必买技能也一样。必买技能那一行一直读不出来时，同样不会停下。没有可买的之后离开技能列表并继续结束养成，`latest_skill_plan.degradation_reason` 为 `skill_points_unspent`，`degradation_detail` 是剩余点数，点数读不到时没有这一项。已经点了付款但看不到结果时不会再付一次，仍按 `consumable_receipt_pending` 或卡住处理。

程序在技能列表里启动时，先返回上一页确认养成是否已经结束，再决定买什么。

### 日常

```text
daily
  team_trials              bool                   = false
  daily_races              bool                   = false
  legend_race              bool                   = false
  club_shoes               bool                   = false
  limited_shop             bool                   = false  # 读取旧设置时一律按 false
  free_gacha               bool                   = false
  claim_presents           bool                   = false
  claim_missions           bool                   = false  # 和 claim_presents 是同一项任务，读取旧设置时任一为 true 就都为 true
  rp_recovery              RpRecovery             = "wait"  # 读取旧设置时一律按 "wait"
  shop_whitelist           string[]               = []
  team_trials_opponent     u8                     = 1
  team_trials_rp_budget    u16                    = 0      # 读取旧设置时一律按 0，国服没有可用的恢复药页面
  daily_race_kind          money | sp             = "money"
  difficulty               u8?                    = null   # 1 简单、2 普通、3 困难、4 高难，不在画面里时滚动列表去找；没开放或找不到时只有这一项 unavailable。null 选识别到的最高可参赛难度
  batch                    u8                     = 10     # 一次用几张票，生效至少 1，当次不超过持有票数；读取旧设置时 1 按 10
  legend_race_slot         u8                     = 1
  limited_legend_race      bool                   = false  # 读取旧设置时一律按 false
  club_request_shoes       bool                   = false
  club_donate_shoe_types   u8[]                   = []
  club_request_shoe_type   u8?                    = null
```

社团请求列表停在优胜锦旗时，卡莲根据标题、底部说明和两个标签的文字与选中状态切回跑鞋。只有列表里出现指定鞋种才选择，请求确认页还要再次核对鞋种。已有请求时查看当前请求状态。

到时间休息、等更新和等网络恢复期间，日常和养成的计时都停住，结束后从原来的画面接着做，和 `auto_relaunch_game` 开没开无关。推迟的任务（`deferred`）在主页等到 `due_ms`，等待不算卡住，也不算空闲。

### 执行设置与殿堂候选

```text
ops
  scheduled_break
    enabled                   bool           = false
    start_hhmm                string         = ""
    end_hhmm                  string         = ""
  periodic_break
    enabled                   bool           = false
    run_minutes               u16            = 135
    rest_minutes              u16            = 35
  sleep_after_minutes         u32?           = null    # 非 null 时大于 0
  network_retry_delay_secs    u64            = 0       # 0–4294967295 秒
  post_run
    stop_at_unix_ms           u64?           = null
    max_consecutive_errors    u32?           = null    # 非 null 时大于 0
    action                    keep_open | idle | pause | close_app = "keep_open"  # 养成的局数做完后执行；只做日常时，日常全部结束后也执行
  auto_relaunch_game          bool           = true    # 游戏退出或页面卡住时重启续跑。养成在取得进展前，同一原因最多重启游戏一次。重启后一直没有出现认识的页面又卡住，或截图连续 90 秒失败时，重启所连接的模拟器实例。断网时先点重试，30 分钟没恢复再重启一次。被顶号始终停手。日常的画面 30 秒没有进展时（游戏启动的每一页 2 分钟），每一项任务最多重启一次，重启后接着做同一项，再卡住才暂停。关闭时直接暂停
  device_backend              mu_mu_ipc | adb_fallback = "mu_mu_ipc"
  notifications
    pushplus_token            string?        = null    # 可选；PushPlus 推送加微信通知 token（旧配置文件缺少时按 null 处理）
    webhook_url               string?        = null    # 可选；支持任意 https:// 或本机 http://（localhost / 127.0.0.1 / [::1]）回调
    notify_3star_factor       bool           = false   # 确定保留的那一组里有 3 星蓝因子或红因子时通知，一局一次；绿因子和白因子不算
    notify_every_run_summary  bool           = false
    notify_lifecycle          bool           = false
  active_profile              string         = "default"
  download_pictures           bool           = true    # 自动下载游戏图片包（旧配置文件缺少时按 true 处理）。关掉会停下正在进行的下载，已经装好的图片照常显示。它属于软件，不属于方案：读取、导入和切换方案都保持现在的值，只能用 /api/config 改
  close_to_tray               bool           = false   # 点窗口的 × 时收进任务栏右下角的图标，不关软件（旧配置文件缺少时按 false 处理，关着时不写进文件）。和 download_pictures 一样属于软件，不属于方案
veteran_retain
  keep_blue_stats             u8[]           = []     # 0–4
  min_blue_stars              u8             = 3      # 0–3
  keep_red_tags               string[]       = []
  min_red_stars               u8             = 3      # 0–3
  min_eval_rank               string?        = null
  protect_favorited           bool           = true
```

定时休息启用时，时间用 24 小时制 `HH:MM`，起止须不同，可跨午夜。周期休息启用时，运行、休息分钟数均大于零。通知回调支持任意远程 `https://` 地址，以及本机 `http://`（主机限 `localhost`、`127.0.0.1`、`[::1]`），不接受带用户名密码或重定向；PushPlus 固定发往 `https://www.pushplus.plus/send` 并校验响应 JSON 的 `code == 200`。方案名由非空 ASCII 字母、数字、下划线、连字符组成，排除 Windows 设备名 `AUX/CON/PRN/NUL/COM1–9/LPT1–9` 与路由名 `import/export`，比较忽略大小写。殿堂筛选只展示候选，评分识别顺序从 G 至 SS+（含各档 +）、UG、UF、UE、UD，无法确认时保留。非空等级字符串去掉首尾空白，空字符串保存为 `null`。

养成换局、进入新回合、确认完成商量、学技能、进化或重抽因子会清除之前的卡点记录。只有模拟器接受重启命令才记为已重启。重启后回到标题或主页、操作没生效、仅据恢复页面推断的回执，都不会清除卡点记录。训练页的缺项变化算同一原因。技能列表重扫后仍无法读取且无法继续时，重启原因记为 `skill_list_unread`，重进技能页保留本回合这次进店已花的点数。消费待核对时不重复支付。

截图连续 90 秒返回错误时同样重启模拟器，不要求先重启过游戏；`auto_relaunch_game` 关闭、次数用完或有真实消费待核对时暂停并报 `capture_disconnected`。运行中自己关掉模拟器，也会重新打开并登录（每次开始最多三次），别的设备上的登录会被顶下线，想换设备玩要先停止。截到的是别的画面时不属于这种情况，按“游戏已退出”处理。

游戏弹出“服务器维护中”并带“返回标题页面”时不暂停：每 10 分钟点一次“返回标题页面”再登录，直到能进去；日常任务的时限和次数从每次登录重新算起。登录会把别的设备上的登录顶下线，想换设备玩要先暂停。期间 `ops_decision` 是 `WaitForServer`，`waiting` 是 `await server maintenance`。有真实消费待核对、没有这个按钮或是别的维护提示时暂停并报 `server_maintenance`；要到商店更新客户端时报 `game_update_required`。

重启模拟器只对 `mu_mu_ipc` 连接的那一个实例执行：关闭、等进程退出、启动、等系统就绪、重新连接截图和点击，游戏随后按“游戏已退出”打开。每次卡住最多一次，从开始或继续算起最多三次，之后仍卡住报 `watchdog_stall`。期间 `run_status` 保持 `running`，`capture.last_error` 非空。有真实消费待核对时不重启。暂停、停止、交还操作或断开连接立即生效，之后不再启动模拟器，实例可能停在关闭状态，需要自己打开并重新连接。关闭、启动或重新连接失败时暂停并报 `emulator_restart_failed`，`detail` 写明是哪一步。

### 自主训练养成及细项

```text
parity
  official_auto               bool            = false     # 用游戏自带的“自主训练养成”代替脚本自己训练
  official                                                # 整项可缺省，旧文件按默认值读入
    policy                    balanced | stamina | sprint = "balanced"  # 自主训练方针：重视平衡、重视耐力、重视短途赛
    race_plan                 u8?             = null      # 开局前启用游戏里存的“我的参赛计划1–8”，null 沿用当前赛程。找不到或是空的时停下并报 race_plan_missing，不开局
    load_race_plan            bool            = true      # 游戏问“确定要读取‘我的参赛计划’吗？”时选确定还是取消。指定了 race_plan 时不看这一项：问的是同一套才确定
  alarm_date_policy
    enabled                   bool            = false     # 关闭时库存及免费闹钟均不用
    date_mode                 unlimited | denylist | allowlist = "unlimited"
    denylist_turns            (u16?)[]        = []
    allowlist_turns           (u16?)[]        = []
    denylist_uaf_tournament   bool            = false
    allowlist_uaf_tournament  bool            = false
  daily
    legend_runner_sort        keep_current | evaluation_desc = "keep_current"
    free_gacha_max_scans      u8              = 15        # 生效 1–50
    team_trials_parfait       off | on_boost_chance | always | on_gift_opponent | boost_or_gift = "off"
    club_donate_unlimited     bool            = false
    limited_shop_max_price    u32?            = null
    limited_shop_max_total_spend u32?            = null
  event_reward_mode           smart | smart_avoid_skills | always_first | always_second = "smart"
```

`official_auto` 打开后，脚本照常选马、继承和协助卡，在“最终确认”切到“自主训练养成”并选好方针，再点“开始养成！”。TP 不够时与普通开局走同一套规则。之后停在主页等待，从“自主训练养成”弹窗读一次“还有 h:mm:ss”，到点再多等 2 分钟；读不到时按开局后 50 分钟算，已经过了 50 分钟就 2 分钟后再看。每看一次弹窗都按新读到的时间重算。等待期间 `latest_flow_intent` 是 `Wait`，`reason` 固定为 `await official auto career`，不算卡住。快照的 `waiting` 是同一个值，画面在动、没看清时也保持不变，界面应显示它。养成结束后的技能、因子、返回主页和计数与普通养成相同，`policy.max_runs`、技能和因子设置照常生效；训练目标、赛程和途中买技能的时机不起作用。“优先技能”和参赛计划的内容在游戏里设置。

等待期间玩家可以打开游戏里的任何页面，脚本不点、不关，也不重启；到点后还停在那里才会离开。等待时重启软件或游戏，只凭主页“自主训练中”的气泡接着等，不会再开一局。`official_auto` 关闭而游戏里正有一局自主训练时，同样等它结束，按现在的技能和因子设置收尾，下一局再按设置来。遇到不认识的页面、“最终确认”上读不出两个标签，或养成页到点后不动，与其他卡住的页面一样：重启游戏一次，再凭主页气泡判断；同一页又卡住才暂停并报 `watchdog_stall`。“删除数据”按钮从不绑定。维护之前的养成作废、弹出“养成数据删除确认”时暂停并报 `career_save_void`，由玩家自己决定。

以下页面没有实机截图，只按客户端里的原文识别：“最终确认”右侧标签页和三个方针的圆圈、“自主训练养成开始确认”、养成进行中的画面、“自主训练养成完成”、“自主训练养成结果”。有截图的是左侧标签页、主页气泡“自主训练中”和带剩余时间的弹窗。“连接冲突错误”的断线正文、“数据更新”、“继承错误”和“养成数据删除确认”也没有截图，按客户端原文识别；主页的训练通行证到期提示同样没有截图，两个按钮的文字和颜色都对上才点“关闭”。

输了比赛按这个顺序决定是否重赛：日期未知就不重赛，再看 `max_alarms_per_race` 和 `alarm_phase`，然后先用当天的免费闹钟，最后看 `max_alarms_per_run` 和日期名单。同一场用过几次由程序从自己确认参赛时数起，画面上没有；比赛途中暂停、改过设置或操作交还过，这一场就不再重赛，下一场重新数起。`max_alarms_per_run` 只限库存闹钟：重赛页“还剩 N 次”折算出的已用次数，减去这一局用过的免费次数。没有剩余次数、没有可点的重赛按钮或弹出购买窗口时一律取消。

点了闹钟而重赛页 20 秒没有变化、剩余次数也没变时，按没点上处理并再点一次。游戏回到标题后重新打开养成、直接到了养成主页时，这一次按已用掉计算，`receipt_note` 以 `-reopened` 结尾。

闹钟日期名单各自生效前 10 项，列表中 `null` 为空槽，有效回合为 14–72。启动软件后的会话状态为 `idle`，开始和恢复运行由用户发起。

## 连接与生命周期

桌面端每个用户只运行一个实例。再次启动时，已经打开的那个会显示窗口，联系不上它才提示已经在运行。首个实例监听 `127.0.0.1`，使用 `server.control_api_port`。端口为 0 时由系统分配，指定端口被占用时显示提示并结束启动。前端始终使用启动信息中的 URL。打开窗口和连接设备后，运行状态初始为 `idle`。用户按开始才启动养成或日常。

Tauri 调用 `get_bootstrap_info()`。`open_in_browser()` 用默认浏览器打开同一个界面，地址是 `http://127.0.0.1:<端口>/#launch=<启动码>`，启动码 60 秒内有效，只能用一次。浏览器窗口使用片段里的单次启动码请求 `POST /_ui/bootstrap`，请求体是 `{code:string}`。两者返回 `{api_base_url:string, ws_control_url:string, ws_frames_url:string, control_token:string, version:string, preflight:PreflightReport}`，`version` 是软件版本。受保护的 HTTP 请求发送 `Authorization: Bearer <control_token>` 或 `X-Uma-Token`。WebSocket 用首帧认证。查询参数携带凭据返回 401。HTTP 和 WebSocket 升级均校验本机 Host 和浏览器 Origin。

预检的 `elevated_admin, dpi_pmv2_enabled, webview2_detected, msvc_crt_loadable, ort_dll_found, ocr_models_found, game_data_found, scene_signatures_found, support_signatures_found, skill_models_found, uaf_model_found` 均为布尔值。`webview2_version` 是字符串或 null，`resolved_paths` 是本机诊断用的字符串字典，`missing_hints` 是缺失组件代码数组。`msvc_crt_loadable` 表示 Visual C++ 运行库齐全，并且不低于 14.40；太旧时不加载 ONNX Runtime，因为它会让整个软件直接退出。`ocr_models_found` 表示文字识别已经启动，只有文件不算；为 false 时养成、日常和小工具都不能开始，返回 409 `text_recognition_missing`。`skill_models_found` 表示养成技能资源通过清单校验。`uaf_model_found` 表示所选的网络（以及所选档位的推演程序）已经通过校验并装入。game_data_found 表示随包的五张游戏数据表已全部校验并装入引擎。小窗使用 `set_hud_compact_mode({compact:boolean})`。桌面停靠使用 `dock_window({mode:"split"|"attach"})`。

## HTTP

账本复核使用快照的 active_consumable_instance_id；保留该笔交易的设备归属，即使当前捕获已经断开。

所有 JSON 请求发送 `Content-Type: application/json`。表中的“快照”指下节的完整对象。

| 方法与路径 | 请求与成功响应 |
|---|---|
| GET /api/health | 公开。返回 `{ok:true, service:"curren-studio", version:string}`。 |
| GET /api/bootstrap | 本机已认证请求，返回与启动信息相同结构的预检与连接信息。 |
| GET /api/state | 返回快照。 |
| GET /api/config | 返回完整 AppConfig。 |
| POST /api/config | 提交完整 AppConfig，持久化后返回快照。可以带 `?rev=<config_rev>`，说明是在哪一版设置上改的；设置在那之后变过就返回 409 `config_outdated`，什么也不存，重新读取后再改一次。缺少顶层或嵌套字段、出现未知字段或字段值非法均返回 400。可空字段须显式提交 null。 |
| GET /api/instances | 本机模拟器列表。每项含 `index,name,player_name,root_permission,android_version,is_main,is_process_started,is_android_started,pid,main_wnd,render_wnd,adb_host_ip,adb_port`。窗口句柄为十六进制字符串，可选值为 null。`device.mumu_root` 下没有 MuMuManager.exe 时，用正在运行的 MuMu 的安装文件夹，并写回 `device.mumu_root`，界面需要重新读取设置。连接模拟器时同样处理。 |
| POST /api/control/device | `{action:"connect"|"disconnect", instance_index?:number}`。连接可指定实例，返回快照。 |
| POST /api/control/follow | `{enabled:boolean}`。返回完整快照。运行养成、日常、小工具或任务暂停期间返回 409 `session_conflict`。未连接设备返回 502 `device_unavailable`。设备已连接且空闲时重复启关无副作用。 |
| POST /api/control/run | `{action:"start"|"pause"|"stop"}`。start 从空闲开始养成，暂停期间用于恢复当前任务。pause 挂起当前任务并让出输入，stop 结束当前任务，返回快照。 |
| POST /api/control/daily | `{action:"start"|"start_then_career"|"stop", config?:DailyTaskConfig}`。省略 config 时使用当前设置，返回快照。start_then_career 在日常完成后运行同一实例的养成，局数从 0 重新算，和直接开始养成一样。只做日常时，有几项没做成也以 complete 结束；start_then_career 则以 `daily_incomplete` 暂停，不接着养成。哪几项没做成见 daily_progress。 |
| POST /api/control/daily/reset | 忘掉今天已经做完的日常，返回快照。没有运行日常时，已保存的今日进度也一起清掉，已补充的 RP 和商店花费保留。有消费待核对时返回 409 `consumable_receipt_pending`。 |
| POST /api/control/transactions/resolve | `{tx_id:number,action_key:string,instance_id:string,account_id?:string,outcome:"confirmed_completed"|"confirmed_not_applied",evidence:string}`。只在空闲或暂停时由操作者核对。字段有误返回 400，身份、交易或会话状态冲突返回 409。日常核对先保存日常进度，写盘失败返回 500 并保留待核对交易。成功返回快照，设备保持停手。 |
| POST /api/control/tool | 请求 `{action:"start",tool:"story"|"club_audit"}` 或 `{action:"stop"}`，返回快照。阅读未读剧情使用内置的分类和重试参数。运行中的小工具支持通用暂停、恢复和停止。 |
| GET /api/club-report | 返回 `{members:[{name:string,fans:number,delta:number或null}],csv:string}`。首次统计的增量为 null。 |
| GET /api/veterans/candidates | 返回当前殿堂列表画面的 `{frame_id:number|null,items:[{name:string|null,rating:string|null,factors:{blue_stars:number|null,red_stars:number|null,blue_stat:number|null,red_tag:string|null},reason_code:string,detail:string}]}`。无已确认画面时返回 null 和空列表。此请求只读取已观测结果。 |
| GET /api/catalog/search | 必填 `kind=trainees|supports|skills|courses|factors|shop_skills|events`，可选 `q,id,card_type,rarity,category,limit`。limit 默认 50，返回 `{kind,items:[]}`。courses 的 `turns` 数组从 0 开始，与指定赛程的键一致。factors 列出可能出现的白因子，每项为 `{name:string,category:"skill"|"race"|"scenario"}`，name 是游戏里印的名字，可直接作 `white_weights` 的键和 `required_white_tags`。这一类没有编号，只看 `q` 和 `limit`，全部取回须把 limit 设到 400。shop_skills 一次返回商店里能买的全部技能，不看其他参数，每项为 `{id,name,color,effect,icon,styles,distances}`，color、styles、distances 的取值与 `skill_types` 相同，后两个为空表示不限。effect 是技能主要做什么：`stat_speed`、`stat_stamina`、`stat_power`、`stat_guts`、`stat_wit`、`stats`（多项属性）、`speed`、`recovery`、`acceleration`、`lane`、`start`、`vision`，对付对手的 `slow`、`no_acceleration`、`restless`、`drain`、`blind`，以及 `special`。icon 是游戏里的图标编号。events 只列有选项的事件，按标题、角色名和协助卡名查找，最多 200 个，每项为 `{id,name,owner:"scenario"|"trainee"|"support",owner_name,choices:[]}`。choices 按画面从上到下排，第几个就是 `events.overrides` 里的选项 ID（从 0 开始），字段见 [GAME_DATA](./GAME_DATA.md)。 |
| GET /api/catalog/skill-icon/{icon} | 返回 PNG。先读设置文件旁边由玩家自己放的 `skill_icons/<icon>.png`，没有再读下载的图片包，仓库和发行包都不带。都没有时返回 404 `skill_icon_missing`，界面改用自己画的图标。 |
| GET /api/catalog/art/{kind}/{id} | kind 为 `trainees` 或 `supports`。返回 WebP，先读设置文件旁边由玩家自己放的 `card_art/<kind>/<id>.webp`，没有再读下载的图片包，仓库和发行包都不带。都没有时返回 404 `catalog_art_missing`，界面用名字的第一个字代替。 |
| POST /api/catalog/art-pack/retry | 无请求体。下载失败后重新开始，返回快照。正在下载、已经装好、已关闭或没有下载地址时没有作用。 |
| GET /api/profiles | `{active:string,profiles:string[]}`。 |
| GET /api/profiles/{name} | 读取命名方案，返回 AppConfig。每套本地方案各自保留通知设置，包括已经清空的密钥。 |
| POST /api/profiles/{name} | AppConfig，返回 `{saved:string,profiles:string[]}`。可带 `?rev=当前 config_rev`，版本过期时返回 409 `config_outdated`，不写入方案或主设置。 |
| DELETE /api/profiles/{name} | `{deleted:string,profiles:string[]}`。 |
| GET /api/profiles/{name}/share | 返回 `{name:string,bundle:Record<string,AppConfig>}`。当前方案以已生效的主设置为准，其余方案读取各自的存档。自动重置 `ops.notifications` 与 `device`，适合分享给他人。 |
| GET /api/profiles/export | `{bundle:string}`，字符串是按方案名索引 AppConfig 的 JSON 对象。 |
| POST /api/profiles/import | `{bundle:string\|Record<string,AppConfig>}`，返回 `{profiles:string[]}`。忽略导入文件的通知设置。同名方案保留本机该方案的通知设置，新方案沿用当前方案的。文件中 `device` 为默认值时，模拟器和设备后端也按相同规则沿用。 |
| GET /api/race-schedules | 返回 `{schedules:Record<string,Record<string,number>>}`，读取跨方案共用的命名赛程。 |
| POST /api/race-schedules/{name} | `{target_races_by_turn:Record<string,number>}`，返回 `{saved:string,schedules:...}`。 |
| DELETE /api/race-schedules/{name} | 返回 `{deleted:string,schedules:...}`。 |
| POST /api/update/check | 查询 `{repository}/releases/latest` 重定向，返回 `{current:string,newer:string\|null,release_url:string}`；失败返回 502 `update_check_failed`。 |
| POST /api/update/download | `{version:string}`，在后台下载这一版的安装包，返回快照，进度见 `update`。已经下载好或正在下载同一版时没有作用。版本号不对或不比现在新返回 400 `invalid_request`，不是安装版返回 409 `update_manual_only`。 |
| POST /api/update/cancel | 无请求体，停止下载，返回快照。 |
| POST /api/update/install | 无请求体。启动安装程序并关闭软件，返回快照。正在养成、做日常、用小工具或跟随时返回 409 `session_conflict`；模拟器正在连接或已经在更新时返回 409 `device_busy`；还没下载好返回 409 `update_not_ready`；文件变了、写不进或启动不了时返回 409 `update_wrong_file`、`update_not_saved`、`update_not_started`。 |
| GET /api/notices | 拉取仓库 `notice.json` 并按当前版本和链接白名单过滤，返回 `{items:AppNotice[]}`；失败返回 502 `notice_fetch_failed`。 |
| GET /api/logs | `{events:[{ts_ms,instance_id,run_id,commit_seq,scene,action_summary,stall_level,note}],dropped_events:number}`。 |
| POST /api/logs/clear | `{ok:true}`。清空内存里的日志、养成诊断历史和暂停现场，保留实际养成状态与存档。 |
| GET /api/diagnostics/export | 本地诊断 JSON 文档 `{program_version,exported_at_ms,dropped_events,evicted_events,engine_snapshot,events,career}`。文字里的完整路径只留文件名，`engine_snapshot.follow.event` 设为 null，省去画面上的事件原文。 |
| POST /api/control/notify/test | 使用当前配置测试已填写的通知渠道（PushPlus / Webhook），返回 `{delivered:boolean}`。可带 `?rev=当前 config_rev`，过期返回 409 `config_outdated`，不发送。 |


### 旧方案的本机设置

0.1.7 及以前保存的方案，如果设备为默认值，读取时沿用当前模拟器和设备后端。只有设备和通知都为默认值时才同时沿用当前通知设置。旧分享方案与这两项都留空的本地方案在文件里没有区别。

0.1.8 逐份处理旧方案。读取时不改文件，保存或同名导入时把生效的设置写入该方案。显式使用默认设备的本地方案会在 `profiles` 文件夹内附带同名的 `.curren-local-v1` 标记，标记只写版本号，备份和恢复时应随方案一同保留。它让主动清空的通知保持为空，也让旧版本后来导入的其他方案继续按原规则读取。每个文件独立原子替换，分享导出不含该标记。

## 诊断文件

“复制”和“存成文件发给别人”都读取同一接口。仅用户导出时生成，不向普通状态快照或养成存档写入诊断历史，不自动上传。关闭软件后不保留内存里的诊断记录。

- `events` 保留最近 256 条日志，包括等待。`evicted_events` 统计上次清空后被新日志挤出的条数，`dropped_events` 沿用记录器启动以来未能入队的条数。
- `career.first_hud` 是本次启动或清空后第一次读到的有效回合，`run_first_hud` 是当前这段跟踪的第一次。它们和 `tracking_from_turn1` 含义不同。第 62 回合接手也可能恢复从第 1 回合跟踪的存档。
- `checkpoint_open.result` 为 `absent | malformed | invalid | read_error | loaded`。读到文件只表示等待核对。`checkpoint` 给出是否启用、待核对的回合与来源、最近保留的回合及删除是否仍待完成。
- `last_write` 记录最新保存结果，`last_write_problem` 保留最近一次异常。结果为 `saved | skipped | invalid | write_error | retraction_error`。换回合时如果五维全部未知，结果是 `skipped`，`reason_code` 为 `missing_stats`，保留上一份可核对的存档。只有校验失败并丢弃旧档时才有 `discarded_turn`。
- `first_check`、`last_check` 分别保留首次和最近一次读档核对。来源 `startup | start | preparation | suspended` 对应软件启动、开始时复核、进过准备页或挂起后恢复。结果 `restored` 表示采用存档，拒绝原因包括 `scenario_mismatch | instance_mismatch | deck_mismatch | trainee_mismatch | new_preparation | turn_earlier | invalid_turn | stats_mismatch`。保留当时存档和画面里的回合、属性、角色和协助卡编号。实例不同时只给实例序号及回合，不带出另一实例的编成。
- `timeline` 保留最近 64 次状态变化，包括开始、暂停、继续、跟随开关、读档、回合跳跃、跟踪重置和重启。`recent_inputs` 单独保留最近 64 次发送给模拟器的操作尝试。`frame_id`、`width`、`height` 记录当时的画面编号和像素尺寸，`x`、`y` 是这张画面内的目标坐标（滑动记起点）。结果 `sent | possible_contact | error` 只表示设备调用结果，不能证明游戏已经结算。
- `recent_event_choices` 单独保留最近 64 次事件选项的操作尝试，记录与 `recent_inputs` 中的对应条目相同。其他训练和翻页操作不会挤掉这些记录。每条事件操作包含 `event_choice`。`event_id` 是匹配的事件编号，`configured_index` 是该事件单独指定的选项，`title_read` 为 true 但 `event_id` 为 null，可能是没有匹配，也可能是仍有多个同名事件。此时 `configured_index` 为 null 不能说明玩家没指定过。唯一匹配且未指定时，只有 `configured_index` 为 null。`selected_index` 是本次点击在画面上的行号，两个下标都从 0 开始。`source` 记录选择依据，例如 `override`、`catalog`、`fixed_second` 或 `fallback_first`。`title_read` 表示是否读到标题。导出不含事件标题和选项原文。
- `current` 为导出时的跟踪状态，`last_pause.reading` 和 `last_restart.reading` 为自动暂停和尝试重启前保留的读数。每份读数含编成、羁绊、蓝因子、已结束大会的各项胜负、项目等级、友人进度、待核对行动、五项训练、缺项代码和最近的页面信息。未知读数为 null。训练及卡槽从 0 开始，NPC 依次为理事长、记者、未带协助卡的都留岐凉花。训练掩码从低位起按速、耐、力、根、智排列。`target_mask` 表示当前开放格，`swept_mask` 表示已采集格，`unread_mask` 只记录本轮自动扫描暂时跳过的格。暂时跳过不会改变开放状态或缩小模型需看的范围。交给玩家后清除扫描顺序，保留已读格。
- `page.previews` 是本回合各训练最近看到的原始读数，可能不完整。`board.tiles` 是已采用的训练及判定后的伙伴身份。两处的 `card_type` 分别来自原始识别和身份判定。`page.last_assembly` 是自动养成最近一次组装的候选输入，`tier` 表示当时是缺项、搜索中还是已有决定。`page.last_evolution` 保留进化页的滚动条、勾选、标题读取和按钮状态，不保留识别文字。

## 快照与原因代码

字段名为 JSON 原名。`?` 表示可省略，`|null` 表示字段存在但当前没有对应观察值。整数以 JSON number 编码。五维属性固定为速、耐、力、根、智，UAF 颜色固定为 blue、red、yellow。

```ts
type Identity = {instance_id:string, run_id:string, source_epoch:number, commit_seq:number}
type StateSource = "vision"|"none"
type MissingItem = {code:string, slot?:number, blocking:boolean}
type SportColor = "blue"|"red"|"yellow"
type FollowKind = "train"|"consult"|"rest"|"outing"|"race"|"tournament"
  |"outing_friend"|"outing_alone"|"style"|"retry"|"give_up"|"close"
type FollowSwap = {from:SportColor, to:SportColor}
type FollowReason = {code:string, value?:number}
type FollowOption = {kind:FollowKind, slot:number|null, label:string|null, swaps:FollowSwap[], behind:number|null, chosen:boolean}
type FollowAdvice = {kind:FollowKind, slot:number|null, label:string|null, swaps:FollowSwap[],
  reasons:FollowReason[], options:FollowOption[]}
type FollowStep = {code:string, slot?:number}
type FollowStatus = {phase:"waiting"|"collecting"|"searching"|"ready", turn:number|null,
  advice:FollowAdvice|null, encounter_choices?:[FollowAdvice, FollowAdvice], next:FollowStep|null, missing:MissingItem[],
  event:FollowEvent|null, goal:FollowGoal|null,
  goal_due:"first_win"|"fans"|"places"|null, infirmary:boolean, board:FollowTile[]|null}
// 正在进行的名次目标：到第 deadline 回合为止，在 grade 以上的比赛里进前 rank 名 count 次。done 是已经达成的次数，有回合没看到时为 null
type FollowGoal = {grade:RaceGrade, rank:number, count:number, done:number|null, deadline:number}
// 画面上的事件，只列选项，不替玩家选。每一行都在，没读清时 label 是读到的部分，可能为空；answer 是这个选项在 CatalogEvent.choices 里的位置
// id 为 null 时看 missing：有 trainee_identity 表示同名事件每个角色效果不同，还不知道是哪个角色；没有则是资料里没有这个事件
type FollowEvent = {id:number|null, name:string, options:{label:string, answer:number|null}[]}
// board 固定五项，按速、耐、力、毅、智排；只在主界面、训练页和商量页给出。没看到的数字是 null，open=false 是这回合不能选
type FollowTile = {color:SportColor|null, level_gain:number|null, gains:(number|null)[], skill_points:number|null,
  failure_rate:number|null, vitality:number|null, partners:FollowPartner[], open:boolean}
// name 是已核实的角色名或工作人员身份。portrait 可缺省，为当次训练画面裁出的 48×48 JPEG 的 Base64 字符串。
// 头像只供本机跟随面板使用，不写入养成存档，不包含在诊断导出里。
type FollowPartner = {card_type:number|null, bond:number|null, hint:boolean, friendship:boolean, name?:string, portrait?:string}
type SessionRunStatus = {state:"idle"|"running"|"complete"} | {state:"paused", reason_code:string, detail:string, missing:MissingItem[]}
type CaptureSessionState = {
  connected:boolean, instance_index:number, instance_id:string|null, backend:string|null,
  width:number, height:number, viewport_ver:number, last_frame_id:number|null,
  last_scene:string, last_frame_stable:boolean, last_error:string|null
}
type Game = {
  identity:Identity, source:StateSource, scene:string, turn:number, max_turn:number, input_rev:number,
  vital:number, mood:number, skill_pt:number, five_status:[number,number,number,number,number],
  has_illness:boolean, conversion_phase:string, conversion_ready:boolean, fresh:boolean,
  validity:{five_status:[boolean,boolean,boolean,boolean,boolean], vital:boolean, mood:boolean,
    turn:boolean, skill_pt:boolean, illness:boolean}|null
}
type ActionAdvice = {train:number, kind:string, label:string}
type DecisionAdvice = {
  identity:Identity, input_rev:number, source:"model", engine:string, action:ActionAdvice,
  candidates:{action_key:string,label:string,train:number,score:number,stdev:number,raw_rating_mean:number|null}[],
  elapsed_ms:number
}
type DailyKind = "team_trials"|"daily_races"|"legend_race"|"club_shoes"|"limited_shop"|"presents_and_missions"|"free_gacha"
type Progress = {kind:DailyKind, attempts:number, consumed_count:number, status:
  {status:"pending"|"active"|"completed"} |
  // skipped_closed：竞技场每周统计期间没开放，reason_code 是 weekly_count。不算没做成，后面的养成照常开始；同一天再次开始日常会再看一次
  {status:"skipped_no_work"|"skipped_no_tickets"|"skipped_closed",reason_code:string,detail:string} |
  {status:"deferred",due_ms:number,reason_code:string,detail:string} |
  {status:"paused"|"unavailable",reason_code:string,detail:string}}
type FlowIntent =
  | {kind:"tap",x:number,y:number,reason:string}
  | {kind:"swipe",x1:number,y1:number,x2:number,y2:number,duration_ms:number,reason:string}
  | {kind:"long_press",x:number,y:number,duration_ms:number,reason:string}
  | {kind:"consumable_tap",x:number,y:number,consumable:string,action_key:string,reason:string}
  | {kind:"wait",ms:number,reason:string} | {kind:"stop",reason:string}
type SkillPlanSummary = {total_cost:number,score:number,purchase_order:{skill_id:number,cost:number}[],
  note:string,degradation_reason?:string,degradation_detail?:string,warnings?:string[]}
type FactorChoice = {chosen:number,rolls:FactorChoiceRoll[]}
type FactorChoiceRoll = {index:number,title:string|null,total:number,qualified:boolean,group_points:number,
  factors:{kind:"blue"|"red"|"green"|"white",name:string,stars:number,points:number}[]}
type StreamMetrics = {encoded_frames:number,dropped_frames:number,last_frame_id:number|null,
  last_publish_seq:number,last_bytes:number,encode_ms_last:number,active_subscribers:number}
type UafTurnState = {sport_levels:(number|null)[],color_totals:(number|null)[],consultations_remaining:number|null,
  training_colors:("blue"|"red"|"yellow"|null)[],heat_active:(boolean|null)[],input_rev:number}
type VisionStatus = {solver_tier:string,swept_slots:number,target_slots:number,deck_identified:boolean,
  tracking_from_turn1:boolean,missing_fields:string[],degradation_reason?:string,degradation_detail?:string,
  missing_cards:{card_id:number,limit_break:number}[]}
type ConsumableTx = {tx_id:number,kind:string,action_key:string,commit_seq:number,
  state:"intended"|"dispatched"|"reconciled",receipt_note:string|null}
type EnginePublicSnapshot = {
  config_rev:number,
  active_source:StateSource,source_epoch:number,target_instance_index:number,
  active_tool:"story"|"club_audit"|null,follow:FollowStatus|null,run_status:SessionRunStatus,capture:CaptureSessionState,game:Game|null,
  active_consumable:ConsumableTx|null,active_consumable_instance_id?:string,
  active_consumable_unverified_endpoint:boolean,frame_stream:StreamMetrics,latest_ai_advice:DecisionAdvice|null,
  latest_skill_plan:SkillPlanSummary|null,latest_factor_choice:FactorChoice|null,
  career:CareerView,
  latest_flow_intent:FlowIntent|null,waiting:string|null,ops_decision:string|null,daily_active:boolean,daily_progress:Progress[],
  watchdog_stall:{level:"healthy"|"minor"|"major"|"critical",elapsed_ms:number,scene:string,reason:string}|null,
  sidecars_ready:{ocr_engine:boolean,game_catalog:boolean,uaf_model:boolean,skill_models:boolean},
  vision_parity:VisionStatus|null,uaf:UafTurnState|null,art_pack:ArtPackStatus,
  update:UpdateStatus
}
type ArtPackStatus = {state:"none"|"loading"|"ready"|"failed"|"off", version:number|null,
  received_bytes:number, total_bytes:number, reason_code:string|null}
type UpdateStatus = {state:"none"|"loading"|"ready"|"installing"|"installed"|"failed", version:string|null,
  received_bytes:number, total_bytes:number, reason_code:string|null, can_install:boolean}
```

`daily_active` 表示当前任务是日常，暂停等待继续时也为 true。停止日常或转入养成后为 false。`daily_progress` 保留上次进度，不能用来判断当前任务。

`config_rev` 在设置每次变化后加 1。软件窗口和浏览器可以同时开着，数字比自己手里的大就重新读一次 `/api/config`。要先读快照里的数字，再读设置。

`update` 是软件自身的更新。`version` 是这个状态说的那一版。`installed` 只在从软件里更新后第一次打开时出现；装完打开的仍是旧版时，为 `failed` 和 `update_not_installed`。`can_install` 为 false 表示这一份不是用安装程序装的，或者开在浏览器窗口里，只能手动更新。

每个发行版带一份 `update.json`：`{"signed":"…","signature":"…"}`。`signed` 是一段 JSON 文本 `{"version","size","sha256"}`，`signature` 是对这段文本的 Ed25519 签名（十六进制）。公钥和下载地址写在 `crates/uma-engine/src/self_update/source.rs`。签名不对、版本对不上、大小或 SHA-256 不一致，安装包都不会留下。可以加别的下载地址，那里要有同样的文件；信不信只看签名，不看地址。

安装包放在设置文件旁边的 `update`，启动前再核对一次。软件用 `/S /RESTART /D=<安装位置>` 启动它，然后自己关掉；安装程序最多等一分钟，换好文件后重新打开软件，没装成也会打开原来的版本。

`art_pack` 是游戏图片包的状态。桌面端启动后在后台下载，不影响启动、识别和操作。`none` 是这个版本还没有下载地址，也没装过这一版图片包；`loading` 时看 `received_bytes` 和 `total_bytes`，下载中大约每半秒推送一次；`failed` 时 `reason_code` 说明原因；`off` 是玩家关掉了 `ops.download_pictures`。`version` 是已经装好的图片包，任何状态下都可能有值：换新版时旧图片一直能用，新的装完才换。`version` 变了，之前返回 404 的图片就可能有了，界面要重新请求。

图片包装在设置文件旁边的 `art_pack/<版本>`，不会改动玩家自己的 `skill_icons` 和 `card_art`。大小和 SHA-256 与程序里写定的不一致，就整包不用。包里只允许按编号命名的图片，所以不会写到这个文件夹外面。每次启动最多试三轮，都失败就等下次启动或玩家点重试。地址、版本和校验值只写在 `crates/uma-engine/src/art_pack/source.rs`，图片包用 `tools/build_art_pack.py` 生成。

商量的 `receipt_note` 以 `uaf-consult-` 开头，后面写明在哪一页核对成功：训练页 `settled`，商量窗口 `inmodal`，养成主页 `lobby`。训练页和商量窗口核对五格颜色，次数读到时也要一致。主页不显示颜色，次数必须读到，并且正好比商量前少 1。

跟随只在本次连接内生效，重启时为 null。开启后 run_status 为 idle，开始养成、日常或小工具时自动关闭。跟随从不点击。waiting 表示当前画面没有要玩家决定的事。collecting 表示还在收集必需读数或事件标题与选项。首次查看本回合的训练时，只有全部可选格都已读全才会推演。searching 表示正在计算，推演没有回音时下一张截图继续查询。ready 时给出当前建议或按友人初遇分开的两条建议。

同一局、同一回合、训练限制、项目颜色和商量进度都没变，原动作也仍合法时，补读或重算期间可保留原建议。完整推演的上次动作带 `last_reading`，比较结果保留 `history_comparison` 或 `encounter_agrees`，条件建议保留 `encounter_choices`。改变养成目标、切换推演档位、更换模型或模型不可用时，同步撤下原建议和商量计划。重算期间不提供新的分差、`latest_ai_advice` 或胡度预测。换回合、确认已行动或盘面不同会撤下旧建议。人物晃动或切换训练的一瞬间（不超过 0.6 秒）保留原建议。

已经读到的内容会存盘，中途重开程序可以接着用。隔了不止一回合时先报 `career_changed`，请玩家打开「编成信息」核对。角色、卡组不同，或项目等级比存盘时低，就按新的一局从头记。

advice 适用于所有页面，turn 是它所属的回合。`latest_ai_advice` 只在训练建议由模型算出时有值，事件页没有 advice，`event` 给出事件和选项，效果用 id 查事件资料。技能商店、技能进化和因子页没有建议，由玩家自己决定。

跟随时，若只差确认有没有和都留岐凉花一起训练过，且已知外出次数为零、外出按钮无角标或名单确认没有她，会对两种情况分别做完整推演。动作和商量步骤一致时，`advice` 直接给出共同建议，原因含 `encounter_agrees`。不一致时，`advice` 留空，`encounter_choices` 按没练过、练过的顺序各给一条建议。两种结果都不写入友人进度或胡度，读到新羁绊后恢复正常推演。证据不足且还不能比较时，`friend_encounter` 提示查看她在训练格里的羁绊。只有看到外出按钮的角标才提示打开名单。

| advice.kind | 含义 | slot / label / swaps / options |
|---|---|---|
| `train` | 进行这项训练 | slot 为训练格。options 每项训练、休息、外出各一行，选中的排第一，behind 为推演到终局比选中的约少多少评分，选中的为 0，一开始就排除、没有推演的为 null |
| `consult` | 先商量，再练 slot | swaps 为要换的颜色，按顺序，最多两步。其余同上 |
| `rest`、`outing` | 休息、外出 | options 同上 |
| `race`、`tournament` | 这回合去比赛、参加大会 | label 为比赛名，不知道时为 null |
| `outing_friend`、`outing_alone` | 外出名单里选友人、选担当。名单上有都留岐凉花时指她；没有她、只有一位别的友人时指那位；有团队卡、或有几位别的友人时选担当 | |
| `style` | 更改跑法 | label 为 front、pace、late、end、runaway |
| `retry`、`give_up` | 用闹钟重赛、接受结果。名次页看不出这次是否免费，`retry` 在那一页没有 reasons，next 为 `open_retry` | |
| `close` | 不用这一页，关掉 | |

卡组带友人时，`outing` 之后的名单页再给出跟谁去。商量和训练是一次选定的：换完颜色后，只要回合、剩余次数和五格颜色都和预计的一样，就直接建议原定的训练，不用重新看，和自动养成一样；此时 options 为空，reasons 带 `chosen_with_swap`。有任何一项不同，就重新看一遍训练再给建议。behind 取每一项最后参加的那轮推演，和选中的一项在同一轮里比。同一局面换一批随机数，分差会变动十几到三十几分，界面把 30 分以内写成“差不多”。能参加比赛的回合多一行 `race`，按当天级别最高的比赛推演，behind 就是比赛亏损，比建议的还好时为负。它不参与建议，也没有算进粉丝和养成目标。

同回合切换养成主页和训练页时，单次有分歧的五维或项目等级增量不会直接覆盖已读值。后续画面再次读到相同修正值时更新，不额外等待。商量改变盘面时重新读取项目增量。已读到主页体力条时，`FollowTile.vitality` 表示练后和练前两个显示百分比的差值，先计算练后体力再取整。

跟随不读设置里的角色、赛程、自选 G1、刷粉丝和按回合指定的休息、外出。角色和卡组只认画面：开局的编成页和最终确认页、养成里的「编成信息」，事件标题旁的头像也能认出角色。重开程序、重新连接或重新打开跟随之后，如果训练里出现不在卡组里的卡，或者事件标题旁是别的角色，会报 `career_changed`，请玩家打开「编成信息」；那一页和记住的不同，就按新的一局从头记。只有游戏当天只让比赛的回合（目标比赛、U.A.F. 大会）会直接建议比赛。其他回合照常给训练建议，要不要为养成目标比赛由玩家决定，比赛列表里也不指定选哪场。主界面和训练页的 `goal_due` 只是提醒：`first_win` 还没赢过，`fans` 粉丝可能赶不上目标，`places` 名次目标剩下能跑的日期不多了（没读到粉丝数时，按所有比赛都能参加来算，这样也不够才提醒）。`infirmary` 也只是提醒：身上有坏状态，保健室亮着，去不去由玩家决定，训练建议照常给。

reasons 是画面上与这个选择有关的事实，不是模型的解释。code：`stat_gain`（五维合计）、`failure_rate`（%）、`friendship`、`linked`（同色训练数，含商量后）、`heat`、`consultations_left`、`chosen_with_swap`（和商量一起选定）、`vitality`（%）、`least_failure_rate`（各训练中最低 %，0 时不给）、`rested_gain`（休息后的下一回合每项训练多升 3 级）、`mood`（1–5）、`goal_race`、`tournament`、`no_consultation`、`free_retry`、`stored_clock`。give_up 用闹钟规则的原因码：`alarm_disabled`、`alarm_race_date_unknown`、`alarm_race_usage_unknown`、`alarm_race_cap_reached`、`alarm_not_a_g1`、`alarm_denied_by_phase`、`alarm_no_retry_left`、`paid_prompt`、`alarm_no_retry_button`、`alarm_run_cap_reached`、`alarm_denied_by_date_or_stage`、`alarm_allowlist_empty`、`alarm_not_in_allowlist`。

next 只给一步，是补齐缺项或完成建议最近的一次点击：

| next.code | 玩家要做的 |
|---|---|
| `open_training`、`back_to_lobby` | 打开训练页、返回养成主页 |
| `view_training` | 点一下 slot 这项训练看数值。不会指向已选中的训练，再点一次会直接开始。没认出选中哪项时不会出现，同一项一回合最多请玩家看两次 |
| `hold` | 停在当前画面，不要点。slot 为正在看的训练 |
| `open_details`、`open_overview`、`open_formation`、`open_outing` | 打开「能力详情」、项目总览、菜单里的「编成信息」、外出名单。项目总览仍能补充等级、总等级或大会胜负时给 `hold` |
| `check_status` | 能力详情已打开，状态列表还看不清。确认选中「状态」页，等文字显示完整 |
| `scroll_up`、`scroll_down` | 状态列表没读到开头或翻过了未读项时往上翻，当前页已读且未到底时往下翻。两屏需要保留重叠条目，画面还没稳定时给 `hold` |
| `close_page` | 关掉这一页 |
| `select_swap`、`confirm_swap`、`cancel_swap` | 商量窗口：选 swaps 第一步的颜色、确定、选错了先取消 |
| `select_race`、`enter_race`、`confirm_race` | 在列表里选中 label、参赛、确认 |
| `open_retry` | 点重赛按钮，下一页才显示剩余次数 |

一回合里看过的训练不用再看。商量窗口只看不换时也都保留。

latest_factor_choice 是最近一次读完整的因子评分。重抽期间只有当前这一组，到比较页后包含全部几组，chosen 是得分最高一组的 index。蓝因子的 name 为 speed、stamina、power、guts、wit，红因子为 red_weights 的键，绿因子和白因子为游戏里的名字。

养成中和结算后使用同一份胡度记录。界面继续读取 `turn`、`total` 和 `joined`。

```text
CareerView {
  luck:LuckPoint[], scoring:boolean, previous:CareerReport|null, today:[number,number]|null
}
LuckPoint { turn:number, projected_score?:number, total:number, joined:boolean, gap?:string }
CareerReport {
  number:number|null, trainee_id:number|null, first_turn:number|null,
  elapsed_ms:number|null, finished_ms:number, stats:[number;5]|null,
  skills:{id:number,cost:number|null}[], skill_spent:number|null, factors:FactorChoice|null, luck:LuckPoint[]
}
```

- `luck` 按回合排列，每回合只记录首份有预测分的正式推演。商量换色后的重复推演不改写已有点。没有推演的回合、只对凉花的两种可能进度分别试算时都不补点。
- `projected_score` 供核对预测使用。取最后一轮基础动作的终局平均估分，加上本局已核实且已从推演所用余额扣除的技能点花费乘 2.02，合计四舍五入。跟随时按该回合读到这笔余额时的累计花费计算，避免推演仍用购买前余额时重复加分。即使上一段无法计入胡度，仍可记录本回合的估分。旧版存档和简报可缺少此字段，不从胡度倒推。
- `total` 是累计胡度。初始基准和无法比较后的新起点标为 `joined=false`，分数沿用上次的值，不把未知按零变化画线。其余点记录有实际行动证据的累计分差，取整显示。胡度的近五次需要连续五次有效比较。
- `gap` 只在无法比较的区间右端记录一个原因。首个基准、有效区间和旧记录没有这个字段。读到未知代码时保留原分数和虚线。代码包括 `interrupted`（缺少连续记录）、`action_unknown`（行动不明）、`result_unread`（未读全结果）、`preview_missing`（训练预览不全）、`linked_trainings`（同色训练多解）、`result_conflict`（观测矛盾）、`action_not_evaluated`（行动没有唯一对应的推演收益）、`objective_changed`（目标改变）和 `skill_points`（技能点无法核对）。
- 跟随只用紧接着的下一回合中有日期的养成主页和训练页补读结果。固定比赛可跨过，赛后奖励不能补证赛前的训练。相谈次数、训练颜色、等级增量和五维未变时，可以复用该回合初次推演时读全的预览。预览冲突、相谈后同色备选收益未读全或仍有多项符合时无法确认。未完成的核对只存在本局内存，不能通过存档续接。
- 胡度按未取整的预测分计算。两次基础动作的预测分之差，减去实际行动的预期收益，再加回两次之间确认花费的技能点乘 2.02。实际行动的收益取该行动和基础动作最后共同参与的一轮排序分之差。相谈和最终训练合算一次。胡度与终局预测都不参与训练选择或任何停止条件。
- 跟随时，训练页尚未稳定就切换项目，须有对应的失败率气泡才能提前改记选中格。主页和训练页用相同规则区分休息、单独外出和医务室。「放松完毕」标题和体力回复结果同时出现时，仍须用下一回合的三色总等级核对休息。
- 手动购买先按确认窗口的报价和购买后空购物车的余额核对。未读到报价时，须在同一回合同一次进店内读到选购前余额、选中技能后的剩余点数和购买成功提示。连续购买的中间空车余额未读到时，上一笔有成功提示且余额首尾相接才合并，最终仍须用空车余额核对。退出商店、换回合或结束跟随时清除待核对的购买。只确认总额时计入 `skill_spent`，不推测技能编号或单项价格。未核实的消费可能使后续估分偏低。
- `today` 是当前模拟器北京时间当日从首回合记录的完赛胡度最低、最高值。没有可用值时为空。`previous` 只在同局结算确认后替换。跟随不增加自动批次计数，`number` 为空。用时从开始记录到回到主页，含暂停。完赛五维必须来自同一结算画面。
- `scoring` 表明当前正在查看本局的因子评分。`previous.factors.chosen` 为最终确认的编号，可能与得分最高的一组不同。跟随模式只收录完整观察到的保留组，跨屏需有重叠行。无法确认保留组时 `previous.factors` 为空。技能只记已核实的扣点，手动购买无法拆分的价格为空。技能购买发出后，养成存档只用订单摘要关联后续回执。重启后核实的购买只有在摘要一致时才能计入该局，不能据此重发操作。只保存最近一局和每日最高、最低值到本机 `latest_career.json`，切换实例不混用。

自动养成缺少本回合画面读数时，`vision_parity.solver_tier` 为 `uaf_reading`。自动和跟随共用缺项对应的页面。自动养成首次补看会核对主页基准，后续只缺训练格时留在训练页补看。专门回到编成、能力详情、项目总览或外出名单补看时，会在对应页面继续读。重启后从首个可检查的画面重新计时。读数缺失本身不会触发暂停或重启。游戏卡住、闪退时沿用 `auto_relaunch_game` 及消费回执保护。无法靠翻页解决的模型、动作或随包数据错误仍可暂停并报告 `uaf_input_incomplete`，`run_status.missing` 列出原因。

DecisionAdvice.source 由本次求解决策直接给出，总是 model。UAF 养成留档同时记录本次决策的来源。

game 代表当前设备的已提交观察。validity 对应位为真才展示该数值。UAF 的 sport_levels 共 15 格，下标等于颜色序号乘 5 再加属性序号。color_totals 与 heat_active 各 3 格，training_colors 共 5 格。相谈等同回合变化递增 input_rev。换实例、换局、切换状态源后，前端按 identity 和 input_rev 关联建议。

停止、暂停和降级由前端按稳定的英文代码翻译。自由文本 reason、note、action_key 仅供诊断和交易核对。所有受控原因码见下一节，detail 是英文诊断，可包含缺失字段路径、报价与观察值等参数。

### 跟随与严格读取的缺项

slot 从 0 数。五维与训练格按速、耐、力、根、智排序（0–4），卡组按编成位置排序（0–5）。运动等级用颜色序号 × 5 + 项目序号（0–14），颜色按蓝、红、黄排序（0–2）。同一回合可以按任意顺序查看训练格。换回合时重新收集训练，角色和卡组可沿用至本局结束。一次只认出部分卡时保留已确认的槽。

| code | slot | 跟随时 blocking | 缺少的信息及查看位置 |
|---|---|---|---|
| `turn_date` | — | 是 | 当前回合。回到养成主页，显示日期。 |
| `vitality` | — | 是 | 体力条百分比。打开养成主页。 |
| `mood` | — | 是 | 干劲。打开养成主页或训练页，显示顶部状态。 |
| `stat_value` | 属性 | 是 | 当前属性数值。显示养成主页或训练页的五维数值。 |
| `skill_points` | — | 是 | 当前技能点。显示养成主页或训练页的技能点。 |
| `training_restriction` | — | 是 | 哪些训练可选。打开训练页，显示完整的五个按钮。 |
| `training_slot` | 训练格 | 是 | 尚未看清选中的训练。依次点开缺的格，停留到详情显示。锁定格无法点开。 |
| `training_person` | 训练格 | 是 | 有伙伴未能确认身份，或同一人出现在超过允许数量的训练上。缺干劲或体力上限时也会独立检查。跟随模式缺编成时先看齐开放训练的收益，再从菜单打开编成信息，用已保存的头像核对。仍未确认时才提示补看相关格。 |
| `training_gain` | 训练格 | 是 | 该格的五维收益。手动选中该格。 |
| `training_skill_points` | 训练格 | 是 | 该格的技能点收益。手动选中该格。 |
| `training_failure_rate` | 训练格 | 是 | 该格的失败率。手动选中该格。 |
| `training_color` | 训练格 | 是 | 该格的项目颜色。在训练页显示五格。 |
| `consultation_count` | — | 是 | 本回合剩余相谈次数。查看养成主页或训练页的相谈按钮。 |
| `trainee_identity` | — | 是 | 当前角色。打开「编成信息」，或在开局显示最终确认页，或等一个养成优俊少女事件。事件页上报它时，见 `FollowEvent.id`。 |
| `deck_overview` | — | 是 | 尚无卡组观察。打开「编成信息」或开局最终确认页。 |
| `career_changed` | — | 是 | 训练里或角色事件里出现了不属于记住的这一局的人。打开「编成信息」核对。没核对前，不再报告按旧卡组判断的其他缺项。 |
| `support_card_id` | 卡槽 | 是 | 该槽的卡片身份。显示该槽的完整头像。 |
| `support_limit_break` | 卡槽 | 是 | 该卡突破档。显示编成或确认页上的突破标记。 |
| `support_card_effects` | 卡槽 | 是 | 已确认卡片身份和突破档，随包卡表缺该卡的效果。对应卡号和突破档见 vision_parity.missing_cards。需要更新数据，翻页无法补齐。 |
| `trainee_growth` | — | 是 | 角色成长率。先用编成信息确认角色，仍缺说明游戏数据没有相应记录。 |
| `race_calendar` | — | 是 | 角色目标赛程或赛事目录。先确认角色，仍缺时检查随包赛事与角色数据。 |
| `model_unavailable` | — | 是 | 养成模型未加载。检查启动预检与模型文件。 |
| `model_inference_failed` | — | 是 | 本次模型推理失败。查看运行诊断。 |
| `no_legal_actions` | — | 是 | 当前输入没有模型可选动作。查看训练页的限制及当前赛程。 |
| `max_vitality` | — | 是 | 体力上限。显示养成主页的完整体力条与右端点。 |
| `stat_cap` | 属性或省略 | 是 | 属性上限。某一项缺失时给出其位置。五项都读出但无法对应任何六匹马的蓝因子组合时，省略位置，回主页核对整组上限。 |
| `sport_level` | 运动项目 | 是 | 该颜色、该项目的等级。打开 UAF 项目总览。按颜色核对同一回合的五个项目和印出的总等级。只缺一项时用总数减去其余四项，结果须在 1–100 且不低于已知等级。缺多项时只有已读项目和记录相符、合计也相符才沿用记录。矛盾的行不写入大会胜负。上回合的行动已知、养成主页或训练页的三色总等级又和推算一致时，不用打开。 |
| `heat_charges` | 颜色 | 是 | 该颜色剩余的热血次数。显示主页或训练页中的热血标记和次数。 |
| `color_totals` | — | 是 | 三种颜色的总等级。显示养成主页。 |
| `previous_turn_action` | — | 可比较 | 上回合是否执行了训练以外的行动。跟随时先看上一回合最后停在哪一页，再用三色总等级核对。若最后停在训练页、三色总等级不变、所选训练的失败率大于零且对应属性下降，按执行过训练处理。分不清训练失败和休息或没看到上一回合时，再用训练页各项目的等级增量判断。上回合没训练会让每项多加 3 级，仍分不清时保留未知。 |
| `tournament_wins` | 已结束大会（0–4） | 是 | 该届大会分色胜数。显示大会结果页。大会不改变等级，所以大会后的下一回合打开总览就能全部确定；再晚只能确定等级还没到目标的项目。 |
| `tournament_wins_lost` | — | 可比较 | 已确认的胜负不动。对未知项结合当前等级、已过回合和可训练天数，比较达标和仍可能错过目标的情况。其他可读页面照常提示。 |
| `training_vital_change` | 训练格 | 否 | 预计体力变化。手动选中该格，显示体力预览。 |
| `training_level_gain` | 训练格 | 冲突时是 | 运动等级增量。项目已确认 100 级时按 0 计。未封顶的增量给出相互矛盾的上回合证据时，必须重读相关格，不能按缺少历史处理。 |
| `training_partner_multiplier` | 训练格 | 否 | 同训伙伴的加成。显示该格的伙伴、羁绊，再核对编成。 |
| `support_bond` | 卡槽 | 是 | 该卡当前羁绊。打开有该伙伴的训练格。 |
| `npc_bonds` | 训练格 | 是 | 理事长、记者或未带支援卡的都留岐凉花在这项训练上，缺少羁绊读数。没带凉花卡时，她的羁绊和所在训练使用模型的第三个 NPC 位置。带了 R 或 SSR 时只使用对应的卡位。 |
| `training_preview` | 训练格 | 是 | 可选的训练里有一格没读全。逐个点开训练。 |
| `aptitudes` | — | 否 | 跟随仅在赛程提醒 `goal_due` 所需的场地或距离适性不全、过期时提示。跑法适性仍单独用于选择跑法，缺项保持未知。 |
| `conditions` | — | 是 | 当前状态效果。打开养成主页的「能力详情」，按 `next` 从「状态」列表顶部逐屏读到末尾。自动养成开始时自己读一次，之后跟着事件文字更新，文字漏读或看不出结果时再打开。 |
| `blue_factors` | — | 可比较 | 开局汇总页读取蓝因子，第一次继承前可用五项上限唯一反推。存在多解或已继承时，用上限约束六匹马的蓝因子组合，按模拟继承增量选择代表情况，不写入本局记录。 |
| `friend_stage` | — | 部分可比较 | 剧本友人（都留岐凉花）的进度、外出次数及固有效果。只有带该友人时需要。从开局起连续观察训练、外出和羁绊得出；中途接手时按外出按钮的标记和羁绊推断，或打开外出名单看一次，看不出就保留未知。已经能外出、而这回合的外出按钮没有标记，说明五次都用完了。卡组里还有别的友人或团队卡时，外出按钮的标记分不出是谁的：和她一起训练过、她的外出还没开放的回合，有标记就要打开名单看一次。 |
| `race_list_unread` | — | 比赛 | 列表在画面上，但分不清哪一场是目标比赛。停在列表上。列表没显示时不报。 |
| `retry_count` | — | 重赛 | 已用的重赛次数。打开重赛页。 |
| `game_data_missing` | — | 是（训练、编成） | 随包游戏数据未加载，无法取得卡片参数。查看启动预检。 |

自动养成和跟随都要求本回合全部可选训练的必需读数。普通回合看齐五格，剧情只开放一格时只要求该格，锁定格无需点开。自动养成先看其余格，再按缺项补看。跟随只提示下一步，首次看齐前不返回训练建议或条件建议。已确认的商量计划按实际换色结果继续。

事件和比赛的缺项在对应页面返回。训练建议使用 R9。本回合的必需读数缺失时仍然阻塞。自动养成和跟随共用同一套中途接手逻辑。若只缺已不可回看的大会结果、上回合行动、蓝因子或能列举的友人进度，则比较若干组完整输入。在各组都推演过的动作中，选最坏情况下落后分数最少的一项。没有共同候选时，比较各组首选在所有情况中的最低策略概率。不会选择由赛程负责的参赛动作。

比较时 `vision_parity.solver_tier` 在得到选择后为 `uaf_history_comparison`，保留原始缺项供诊断。跟随的 `advice.reasons` 包含 `history_comparison`，不展示单一情况的分差，也不记入胡度。只有友人初遇不明时仍可显示两条条件建议。

## 前端错误与原因码全集

每个失败的 API 请求（包括鉴权、解析、预检和路由失败）均以相应 HTTP 状态返回 JSON 对象 `{code:string,detail:string}`。detail 始终是英文诊断串，前端按 code 翻译，并在用户打开详情时展示 detail。HTTP 状态按下表映射；重新连接时重新获取 GET /api/state、GET /api/config 并认证 WebSocket。

| HTTP 状态 | code | 适用位置 |
|---|---|---|
| 400 | `invalid_request` | 未知操作、查询参数或请求体结构错误。 |
| 409 | `config_outdated` | 设置在 `rev` 之后变过，没有保存。 |
| 400 | `invalid_config` | 配置或方案字段缺失、多余、类型错误、数值越界、交叉约束非法；detail 给出字段路径。 |
| 400 | `invalid_profile` | 非法方案名称或导入包。 |
| 400 | `invalid_transaction_review` | 账本复核字段或证据不完整。 |
| 401 | `unauthorized`, `invalid_launch_code` | 控制凭据无效、出现在查询参数内，或启动码无效、过期、已用。 |
| 403 | `host_forbidden`, `origin_forbidden` | Host 或 Origin 校验失败。 |
| 404 | `not_found` | 未找到配置方案或路由。 |
| 405 | `method_not_allowed` | 已知路径收到错误 HTTP 方法。 |
| 409 | `uaf_solver_model_unattached` | 开始养成时，所选的养成网络或推演程序缺失、损坏或版本不对。detail 写明原因和文件名。 |
| 409 | `text_recognition_missing` | 文字识别没有启动，什么都不能开始。detail 写明原因。 |
| 409 | `race_schedule_invalid` | 开始养成时设置了赛程，但缺少赛事数据。赛程里个别比赛对不上日期时照常开局，那一场不参加，日志里写明日期和编号。`official_auto` 打开时不检查赛程。 |
| 409 | `consumable_receipt_pending` | 开始养成、日常或小工具，或重置日常时，还有一笔消费没有核对。 |
| 409 | `session_conflict`, `device_busy`, `transaction_conflict` | 当前任务须先停止、实例正连接或运行中不能切换实例、账本记录/身份/当前会话不满足核对条件。 |
| 413 / 415 | `payload_too_large` / `unsupported_media_type` | 请求体超过限制或 JSON 请求缺少对应 Content-Type。 |
| 500 | `storage_error`, `internal_error` | 方案、配置、日常检查点或账本持久化失败；其余服务内部异常。 |
| 502 | `device_unavailable`, `notification_failed` | 无法枚举、连接模拟器，或本机通知测试失败。 |
| 503 | `catalog_unavailable` | 游戏目录未加载。 |

| 载体 | 全部 code | 语义 |
|---|---|---|
| run_status.reason_code（开始后还没有收到过游戏回执时，登录冲突只点一次“返回标题页面”；之后出现才报 `account_takeover`；标题“连接冲突错误”下写的是网络不稳定时按断线处理，正文一直读不出来时不点击、不重启，按 `account_takeover` 暂停） | `user_paused`, `capture_disconnected`, `capture_changed`, `account_takeover`, `paid_prompt`, `consumable_receipt_pending`, `daily_policy_changed`, `daily_deadline`, `daily_no_progress`, `daily_attempt_limit`, `daily_incomplete`, `watchdog_stall`, `emulator_restart_failed`, `race_schedule_invalid`, `text_recognition_missing`, `uaf_solver_model_unattached`, `uaf_input_incomplete`, `observation_incomplete`, `borrow_card_missing`, `parent_missing`, `trainee_missing`, `operator_required`, `veteran_roster_full`, `action_failed`, `factor_target_reached`, `race_plan_missing`, `server_maintenance`, `game_update_required`, `career_save_void`, `borrowed_parent_gone` | 操作者暂停、设备断开或更换、顶号、付费提示、回执待核对、策略发生变化、截止时间、日常无进展或超次数、日常有几项没做成所以没有接着养成、卡住、重启模拟器失败、设置了赛程却缺少赛事数据、文字识别没有启动、日常做完要接养成或运行中关掉自主训练却没有可用的养成网络、观察不足、借卡列表里没有设置的卡且刷新次数已用完、没有符合条件的种马或缺种马、角色列表里没有设置的角色、需人工（包括连续参赛要由玩家决定，以及夹娃娃机）、名人堂优俊少女已达上限（要先转队才能开始下一局）、执行失败、达成因子目标、选定的参赛计划找不到或是空的、游戏维护、要到商店更新客户端、维护使之前的养成作废、借来的种马已不能借用。 |
| daily_progress[].status.reason_code | `no_work`, `no_tickets`, `task_unavailable`, `task_deferred`, `uncalibrated_daily_layout`, `unknown_cost`, `paid_prompt`, `daily_attempt_limit`, `daily_no_progress`, `daily_deadline`, `account_takeover`, `consumable_receipt_pending`, `daily_policy_changed`, `action_failed` | 跳过、暂缓、不可用或暂停；下一次可执行时间由 deferred.due_ms 表示。 |
| vision_parity.degradation_reason | `uaf_solver_model_unattached`, `uaf_input_incomplete`, `uaf_partial_observation`, `uaf_inference_failed`, `uaf_no_legal_actions`, `support_card_missing` | 无可用模型、输入不足、部分可观察、推理失败、无可选动作、缺少卡片效果。已识别的卡号与突破档列在 missing_cards 中。 |
| latest_skill_plan.degradation_reason | `no_configured_skills`, `skill_points_unspent`, `skill_data_missing`, `missing_visual_aptitude_factor_only`, `invalid_skill_snapshot`, `skill_plan_unavailable` | 没有设置技能、离开时还有没用掉的技能点、养成技能数据缺失、适性无法识别、技能快照无效或无法规划。 |
| veterans/candidates.items[].reason_code | `below_retention_threshold` | 当前画面的已确认属性与因子证据低于用户设置的保留条件。无法确认的文本为 null，缺少判断依据时不列入候选。 |
| preflight.missing_hints[] | `msvc_crt_missing_or_old`, `text_recognition_missing`, `ort_missing`, `ocr_models_missing`, `game_data_missing`, `game_data_invalid`, `scene_signatures_missing`, `support_signatures_missing`, `skill_data_missing`, `uaf_solver_model_unattached` | Visual C++ 运行库缺少或太旧、文字识别没有启动，以及 ORT、OCR、目录、特征、技能数据、模型缺失或游戏数据校验失败。 |
| art_pack.reason_code | `art_pack_unreachable`, `art_pack_wrong_file`, `art_pack_not_saved` | 连不上或下载中断、下载到的不是这一版图片包、写不进硬盘。 |
| update.reason_code | `update_unreachable`, `update_wrong_file`, `update_not_saved`, `update_not_started`, `update_not_installed` | 连不上或下载中断、文件或签名不对、写不进硬盘、安装程序启动不了、上次没装成。 |
| WS auth_error.code | `malformed_auth`, `auth_required`, `unauthorized`, `auth_timeout` | 首帧 JSON 无效、首帧类型错误、无效凭据、5 秒内没有认证。 |

## WebSocket

两个通道在连接后的 5 秒内接收文本首帧 `{"type":"auth","token":"<control_token>"}`。成功应答 `{"type":"auth_ok","role":"control"}`。认证失败或超时时应答 `{"type":"auth_error","code":"unauthorized","detail":"..."}` 并关闭。传输已中断时前端只收到断线事件。

| 通道 | 客户端消息 | 服务端消息 |
|---|---|---|
| /ws/control | `{"type":"ping"}` | `{"type":"pong"}` |
| /ws/control | `{"type":"sync"}` | `{"type":"snapshot","data":EnginePublicSnapshot}`。认证后立即发送首个快照，状态变更时推送最新完整快照。 |
| /ws/frames | 认证后接收图像 | 每个二进制消息依次为 4 字节大端头长度、该长度的 UTF-8 JSON、JPEG 字节。只发送订阅后新发布的帧，慢客户端可能跳帧。 |

图像头包含 `{instance_id:string,frame_id:number,publish_seq:number,width:number,height:number,viewport_ver:number,captured_at_ms:number,mime:"image/jpeg"}`。断线后重新认证，控制通道会重新提供完整快照。
