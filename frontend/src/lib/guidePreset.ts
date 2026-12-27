import type { AppConfig } from "../types/studio";

/**
 * Skills and factors for a breeding parent of the January 2027 cup: Kyoto turf 3000 m, clockwise,
 * autumn, good ground, hindering skills banned. After the guides of 年酱775 and 是炮姐呀.
 */
const HIGH = [201591, 200492, 201412, 202612, 201581, 200352, 200382, 200742, 202072, 201202, 201692];
const MID = [200012, 200192, 200152, 200062, 200142, 202161, 201172, 201182, 200462, 201611, 201661, 210101, 210261, 210262, 200752, 200362, 202012, 201392, 201382, 202472, 202152, 202622, 202662, 202452, 202562, 202122, 202592, 202422];
const LOW = [200332, 202802, 202682, 202552, 202722, 202582, 200512, 200511];
/** Skills that hinder others do nothing in that cup. */
const BANNED = [200441, 200442, 200481, 200482, 200691, 200692, 200761, 200762, 200771, 200772, 200781, 200791, 200801, 200811, 200821, 200831, 200841, 200851, 200861, 200871, 200881, 200891, 200901, 200911, 200921, 200931, 200941, 201011, 201012, 201021, 201022, 201081, 201082, 201091, 201092, 201151, 201152, 201161, 201162, 201221, 201222, 201231, 201232, 201302, 201371, 201372, 201441, 201442, 201511, 201512, 202131, 202132, 202351, 202352, 202361, 202362, 202541, 202542];
const BEST_WHITES = ["优俊少女爱好者", "回避失速优俊少女", "十万马力", "满溢的热情", "登山家"];
const GOOD_WHITES = ["顺时针", "秋季优俊少女", "良场地", "京都赛场", "非标准距离", "自制力", "长距离直线", "长距离弯道", "加快步伐", "翘尾巴", "游戏到此为止！", "比赛的真谛·耐", "太阳的睿智", "阳之庇佑", "弯里横", "直线能手", "影打", "居中弯道", "居中直线", "紧追不放", "马力全开", "开始行动", "翻涌的热情", "锐利脚步", "锁定", "无畏之心", "十万火急", "不顾一切", "我行我素"];

const levels = (ids: readonly number[], level: number) => ids.map((id) => [id, level] as const);
const scores = (names: readonly string[], score: number) => names.map((name) => [name, score] as const);

export const GUIDE_SKILLS: Partial<AppConfig["skill_prefs"]> = {
  surface: "turf",
  buy_rule: "configured_only",
  leftover_rule: "by_type",
  must_buy_skill_ids: [],
  end_only_skill_ids: [],
  skill_order: [],
  banned_skill_ids: BANNED,
  skill_priorities: Object.fromEntries([...levels(HIGH, 3), ...levels(MID, 2), ...levels(LOW, 1)]),
  skill_types: {
    // Several white skills leave more white factors than one gold skill at the same price.
    order: [
      { color: "blue", general: true, style: true, distance: true },
      { color: "yellow", general: true, style: true, distance: true },
      { color: "green", general: false, style: true, distance: false },
      { color: "gold_blue", general: true, style: true, distance: true },
      { color: "gold_yellow", general: true, style: true, distance: true },
      { color: "gold_red", general: false, style: false, distance: false },
      { color: "red", general: false, style: false, distance: false },
    ],
    styles: ["late"],
    distances: ["long"],
  },
};

export const GUIDE_FACTORS: Partial<AppConfig["factor_targets"]> = {
  // The wanted blue counts 100 and the wanted red 50, the others half of it, so that no single white
  // factor outweighs a blue one of three stars. Checked on 41 recorded rolls.
  blue_weights: [50, 100, 100, 50, 50],
  red_weights: { turf: 25, dirt: 25, sprint: 25, mile: 25, medium: 25, long: 50, front: 25, pace: 25, late: 25, end: 25 },
  green_weight: 5,
  groups: [],
  white_weight: 5,
  white_weights: Object.fromEntries([...scores(BEST_WHITES, 40), ...scores(GOOD_WHITES, 15)]),
};
