//! Bridges pure-vision Skill Shop OCR observations to GameCatalog IDs and Breeder DP planning.

use std::collections::{BTreeMap, BTreeSet};

use uma_core::{SkillBuyRule, SkillPrefConfig};

use crate::game_catalog::{CatalogSkill, GameCatalog};
use crate::skill_dp::{
    PurchaseStep, SkillOption,
    SkillSnapshot,
};

use crate::skill_preferences::PurchaseTraits;
use crate::SkillShopVisit;

mod lookup;
#[path = "skill_match_upgrades.rs"]
mod upgrades;
pub(crate) use upgrades::{VisionQuote, actionable_steps, precedes};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedSkillOffer {
    pub name_ocr: String,
    pub cost: Option<u32>,
    pub hint_discount_pct: Option<u8>,
    pub acquired: bool,
    pub buyable_now: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VisionSkillPlan {
    pub selected_names: Vec<String>,
    pub selected_skill_ids: Vec<u32>,
    pub total_cost: u32,
    pub utility: i64,
    pub unmatched_ocr: Vec<String>,
    pub unread_price_offers: Vec<String>,
    pub degradation_reason: Option<String>,
    pub warnings: Vec<String>,
}

const TRAD_TO_SIMP: &[(char, char)] = &[
    ('亂', '乱'), ('來', '来'), ('個', '个'), ('備', '备'), ('傳', '传'), ('傾', '倾'), ('優', '优'), ('勁', '劲'), ('動', '动'), ('務', '务'),
    ('勝', '胜'), ('勞', '劳'), ('勢', '势'), ('勵', '励'), ('匯', '汇'), ('協', '协'), ('問', '问'), ('單', '单'), ('國', '国'), ('圍', '围'),
    ('園', '园'), ('圓', '圆'), ('團', '团'), ('執', '执'), ('堅', '坚'), ('場', '场'), ('壓', '压'), ('夢', '梦'), ('奧', '奥'), ('奪', '夺'),
    ('奮', '奋'), ('實', '实'), ('審', '审'), ('專', '专'), ('對', '对'), ('導', '导'), ('屬', '属'), ('嵐', '岚'), ('帶', '带'), ('廣', '广'),
    ('強', '强'), ('彈', '弹'), ('彎', '弯'), ('後', '后'), ('從', '从'), ('復', '复'), ('徹', '彻'), ('愛', '爱'), ('態', '态'), ('應', '应'),
    ('戰', '战'), ('換', '换'), ('擁', '拥'), ('擊', '击'), ('擋', '挡'), ('據', '据'), ('擴', '扩'), ('攝', '摄'), ('攪', '搅'), ('敵', '敌'),
    ('斷', '断'), ('於', '于'), ('時', '时'), ('會', '会'), ('條', '条'), ('業', '业'), ('構', '构'), ('標', '标'), ('樣', '样'), ('樹', '树'),
    ('機', '机'), ('檢', '检'), ('歷', '历'), ('歸', '归'), ('殺', '杀'), ('毀', '毁'), ('氣', '气'), ('決', '决'), ('沒', '没'), ('渾', '浑'),
    ('湧', '涌'), ('準', '准'), ('滯', '滞'), ('滾', '滚'), ('滿', '满'), ('漢', '汉'), ('漲', '涨'), ('潔', '洁'), ('潛', '潜'), ('澤', '泽'),
    ('濟', '济'), ('為', '为'), ('無', '无'), ('熱', '热'), ('燈', '灯'), ('爭', '争'), ('獎', '奖'), ('獨', '独'), ('獲', '获'), ('獵', '猎'),
    ('獸', '兽'), ('現', '现'), ('環', '环'), ('產', '产'), ('畫', '画'), ('異', '异'), ('當', '当'), ('療', '疗'), ('發', '发'), ('盡', '尽'),
    ('監', '监'), ('盤', '盘'), ('矯', '矫'), ('確', '确'), ('種', '种'), ('稱', '称'), ('積', '积'), ('穩', '稳'), ('窮', '穷'), ('競', '竞'),
    ('筆', '笔'), ('節', '节'), ('範', '范'), ('簡', '简'), ('紅', '红'), ('純', '纯'), ('細', '细'), ('終', '终'), ('組', '组'), ('結', '结'),
    ('絕', '绝'), ('給', '给'), ('統', '统'), ('絲', '丝'), ('經', '经'), ('綠', '绿'), ('維', '维'), ('網', '网'), ('緊', '紧'), ('線', '线'),
    ('練', '练'), ('緻', '致'), ('縮', '缩'), ('總', '总'), ('織', '织'), ('繞', '绕'), ('繪', '绘'), ('繳', '缴'), ('繼', '继'), ('續', '续'),
    ('罰', '罚'), ('羅', '罗'), ('義', '义'), ('聯', '联'), ('聲', '声'), ('職', '职'), ('聽', '听'), ('脈', '脉'), ('脫', '脱'), ('腳', '脚'),
    ('臉', '脸'), ('臨', '临'), ('與', '与'), ('興', '兴'), ('舉', '举'), ('舊', '旧'), ('萬', '万'), ('葉', '叶'), ('著', '着'), ('蓋', '盖'),
    ('藍', '蓝'), ('藥', '药'), ('處', '处'), ('號', '号'), ('術', '术'), ('衝', '冲'), ('補', '补'), ('裝', '装'), ('裡', '里'), ('製', '制'),
    ('複', '复'), ('襲', '袭'), ('見', '见'), ('規', '规'), ('視', '视'), ('親', '亲'), ('覺', '觉'), ('覽', '览'), ('觀', '观'), ('觸', '触'),
    ('計', '计'), ('訊', '讯'), ('討', '讨'), ('訓', '训'), ('記', '记'), ('訪', '访'), ('設', '设'), ('許', '许'), ('評', '评'), ('詞', '词'),
    ('試', '试'), ('詩', '诗'), ('話', '话'), ('該', '该'), ('詳', '详'), ('認', '认'), ('語', '语'), ('誠', '诚'), ('誤', '误'), ('說', '说'),
    ('調', '调'), ('談', '谈'), ('請', '请'), ('論', '论'), ('諸', '诸'), ('諾', '诺'), ('謀', '谋'), ('講', '讲'), ('謝', '谢'), ('證', '证'),
    ('識', '识'), ('譯', '译'), ('議', '议'), ('護', '护'), ('讀', '读'), ('變', '变'), ('讓', '让'), ('讚', '赞'), ('財', '财'), ('貨', '货'),
    ('責', '责'), ('貴', '贵'), ('買', '买'), ('費', '费'), ('賀', '贺'), ('資', '资'), ('賞', '赏'), ('賦', '赋'), ('賴', '赖'), ('賺', '赚'),
    ('賽', '赛'), ('贈', '赠'), ('贊', '赞'), ('贏', '赢'), ('趕', '赶'), ('躍', '跃'), ('軀', '躯'), ('軌', '轨'), ('軍', '军'), ('軒', '轩'),
    ('較', '较'), ('載', '载'), ('輔', '辅'), ('輕', '轻'), ('輝', '辉'), ('輩', '辈'), ('輪', '轮'), ('輸', '输'), ('轉', '转'), ('轟', '轰'),
    ('辦', '办'), ('辯', '辩'), ('農', '农'), ('這', '这'), ('連', '连'), ('週', '周'), ('進', '进'), ('運', '运'), ('過', '过'), ('達', '达'),
    ('違', '违'), ('遙', '遥'), ('遞', '递'), ('遠', '远'), ('適', '适'), ('遲', '迟'), ('遷', '迁'), ('選', '选'), ('遺', '遗'), ('邁', '迈'),
    ('還', '还'), ('邊', '边'), ('邏', '逻'), ('鄉', '乡'), ('鄰', '邻'), ('醫', '医'), ('釋', '释'), ('針', '针'), ('鈴', '铃'), ('銀', '银'),
    ('銅', '铜'), ('銘', '铭'), ('銳', '锐'), ('銷', '销'), ('鋒', '锋'), ('鋼', '钢'), ('錄', '录'), ('錦', '锦'), ('錫', '锡'), ('錯', '错'),
    ('鍛', '锻'), ('鍵', '键'), ('鎖', '锁'), ('鎮', '镇'), ('鏡', '镜'), ('鐘', '钟'), ('鐵', '铁'), ('長', '长'), ('門', '门'), ('閃', '闪'),
    ('閉', '闭'), ('開', '开'), ('閒', '闲'), ('間', '间'), ('閣', '阁'), ('閱', '阅'), ('闊', '阔'), ('關', '关'), ('闡', '阐'), ('陣', '阵'),
    ('陰', '阴'), ('陸', '陆'), ('陽', '阳'), ('隊', '队'), ('階', '阶'), ('際', '际'), ('隨', '随'), ('險', '险'), ('隱', '隐'), ('隻', '只'),
    ('雙', '双'), ('雜', '杂'), ('雞', '鸡'), ('離', '离'), ('難', '难'), ('雲', '云'), ('電', '电'), ('霧', '雾'), ('靈', '灵'), ('靜', '静'),
    ('韻', '韵'), ('響', '响'), ('頁', '页'), ('頂', '顶'), ('項', '项'), ('順', '顺'), ('須', '须'), ('預', '预'), ('頑', '顽'), ('頓', '顿'),
    ('頗', '颇'), ('領', '领'), ('頭', '头'), ('頻', '频'), ('題', '题'), ('額', '额'), ('顏', '颜'), ('願', '愿'), ('顛', '颠'), ('類', '类'),
    ('顧', '顾'), ('顯', '显'), ('風', '风'), ('飛', '飞'), ('飢', '饥'), ('飯', '饭'), ('飲', '饮'), ('飽', '饱'), ('飾', '饰'), ('養', '养'),
    ('餘', '余'), ('館', '馆'), ('馬', '马'), ('馭', '驭'), ('馳', '驰'), ('馴', '驯'), ('駁', '驳'), ('駐', '驻'), ('駕', '驾'), ('駛', '驶'),
    ('駝', '驼'), ('駭', '骇'), ('駱', '骆'), ('駿', '骏'), ('騎', '骑'), ('騙', '骗'), ('騷', '骚'), ('驅', '驱'), ('驕', '骄'), ('驗', '验'),
    ('驚', '惊'), ('驟', '骤'), ('體', '体'), ('髮', '发'), ('鬥', '斗'), ('鬧', '闹'), ('鬱', '郁'), ('魯', '鲁'), ('鮮', '鲜'), ('鯉', '鲤'),
    ('鯨', '鲸'), ('鳥', '鸟'), ('鳳', '凤'), ('鳴', '鸣'), ('鴨', '鸭'), ('鴻', '鸿'), ('鵝', '鹅'), ('鶴', '鹤'), ('鷹', '鹰'), ('麗', '丽'),
    ('麥', '麦'), ('麵', '面'), ('黃', '黄'), ('點', '点'), ('黨', '党'), ('齊', '齐'), ('齋', '斋'), ('齒', '齿'), ('龍', '龙'), ('龜', '龟'),
];

pub(crate) fn to_simplified_char(ch: char) -> char {
    if matches!(ch, '〇' | '◯') {
        return '○';
    }
    if matches!(ch, '✕' | '✖') {
        return '×';
    }
    match TRAD_TO_SIMP.binary_search_by_key(&ch, |&(t, _)| t) {
        Ok(idx) => TRAD_TO_SIMP[idx].1,
        Err(_) => ch,
    }
}

/// Normalizes a CN skill title from catalog or PP-OCRv4 while keeping `○` and `◎` distinct.
pub fn normalize_skill_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for mut ch in raw.trim().chars() {
        if ('\u{FF01}'..='\u{FF5E}').contains(&ch) {
            ch = char::from_u32(ch as u32 - 0xFEE0).unwrap_or(ch);
        }
        ch = to_simplified_char(ch);
        if matches!(
            ch,
            '♪' | '★' | '☆' | '♥' | '♡' | '・' | '·' | '•' | '!' | '?' | ',' | '，' | '.' | '。'
                | '~' | '～'
        ) || ch.is_whitespace()
        {
            continue;
        }
        out.push(ch);
    }
    // 神圣☆最后冲—(ﾟ∀ﾟ)—刺！: the reader keeps next to nothing of the face, as in "（°）".
    // Brackets and dashes that belong to other titles stay.
    if let Some((head, rest)) = out.split_once('(')
        && let Some((face, tail)) = rest.split_once(')')
        && face.chars().all(|c| matches!(c, 'ﾟ' | '∀' | '°'))
    {
        return format!("{}{}", head.trim_end_matches('—'), tail.trim_start_matches('—'));
    }
    out
}

impl GameCatalog {
    /// The allowed followups in the same family that buying `bought` unlocks
    /// (cured purple debuff -> `○`, white -> gold upgrade, or `○` -> `◎` when permitted).
    /// `curated_only` restricts them to `must_buy_skill_ids` and the active stage's curated tiers.
    fn matching_followups<'a>(
        &'a self,
        bought: &'a CatalogSkill,
        prefs: &'a SkillPrefConfig,
        visit: SkillShopVisit,
        curated_only: bool,
    ) -> impl Iterator<Item = &'a CatalogSkill> {
        let wishes_only = prefs.buy_rule == SkillBuyRule::ConfiguredOnly && !visit.post_career;
        let stage = visit.turn.and_then(|t| {
            prefs
                .staged_budgets
                .iter()
                .find(|s| (s.min_turn..=s.max_turn).contains(&t))
        });
        let active_tiers = stage.filter(|s| !s.allowed_skill_tiers.is_empty());
        let restrict_to_curated = curated_only || !stage.is_some_and(|s| s.allow_fallback_skills);
        self.skills.values().filter(move |next| {
            upgrades::precedes(bought, next)
                && next.cost > 0
                && !prefs.banned_skill_ids.contains(&next.id)
                && next.id / 100_000 != 9
                && (!prefs.avoid_double_circle || !next.name.ends_with('◎'))
                && (!restrict_to_curated
                    || active_tiers.is_none_or(|st| {
                        prefs.must_buy().contains(&next.id)
                            || st.allowed_skill_tiers.iter().flatten().any(|&id| id == next.id)
                    }))
                && (!wishes_only || self.wish_tier(prefs, next).is_some()
                    || active_tiers.is_some_and(|st| st.allowed_skill_tiers.iter().flatten().any(|&id| id == next.id)))
        })
    }

    fn any_followup(&self, purchased_ids: &[u32], prefs: &SkillPrefConfig, visit: SkillShopVisit, curated_only: bool) -> bool {
        purchased_ids.iter().filter_map(|&id| self.skill_by_id(id))
            .any(|bought| self.matching_followups(bought, prefs, visit, curated_only).next().is_some())
    }

    /// Returns true if a purchased skill could unlock a curated/must-buy tier upgrade or cure.
    pub fn has_curated_skill_followup(
        &self,
        purchased_ids: &[u32],
        prefs: &SkillPrefConfig,
        visit: SkillShopVisit,
    ) -> bool {
        self.any_followup(purchased_ids, prefs, visit, true)
    }

    pub fn has_unlocked_skill_followup(
        &self,
        purchased_ids: &[u32],
        prefs: &SkillPrefConfig,
        visit: SkillShopVisit,
    ) -> bool {
        self.any_followup(purchased_ids, prefs, visit, false)
    }

    /// The least points a followup of a skill bought for `paid` can take. The next ring
    /// has the discount of the first one. Rounding down keeps it from being missed by a
    /// point. The discount of any other followup is its own: 45% of its base cost at least.
    pub fn min_unlocked_followup_cost(
        &self,
        bought_id: u32,
        paid: u32,
        prefs: &SkillPrefConfig,
        visit: SkillShopVisit,
    ) -> Option<u32> {
        let bought = self.skill_by_id(bought_id)?;
        let ring = self.ring(bought, '○', '◎').map(|ring| ring.id);
        self.matching_followups(bought, prefs, visit, false)
            .map(|next| {
                let (part, whole) = if ring == Some(next.id) { (paid, bought.cost.max(1).unsigned_abs()) } else { (45, 100) };
                next.cost.unsigned_abs().saturating_mul(part) / whole
            })
            .min()
    }
}

pub(crate) struct BuiltVisionSnapshot {
    pub snapshot: SkillSnapshot,
    pub offer_order: Vec<VisionQuote>,
    pub purple_debuff_ids: Vec<u32>,
    pub unmatched_ocr: Vec<String>,
    pub unread_price_offers: Vec<String>,
}

pub(crate) fn build_vision_snapshot(
    catalog: &GameCatalog,
    current_sp: u32,
    offers: &[ScannedSkillOffer],
    prefs: &SkillPrefConfig,
) -> BuiltVisionSnapshot {
    let mut learned = BTreeSet::new();
    let mut unmatched_ocr = Vec::new();
    let mut unread_price_offers = Vec::new();
    let mut resolved_options = BTreeMap::new();
    let mut locked = Vec::new();
    let mut offer_order = Vec::new();
    let mut purple_debuff_ids: Vec<u32> = Vec::new();

    for offer in offers {
        if offer.buyable_now && !offer.acquired && offer.cost.is_none() {
            unread_price_offers.push(offer.name_ocr.clone());
        }
        let Some(skill) = catalog.find_skill_by_ocr(&offer.name_ocr, !offer.acquired) else {
            unmatched_ocr.push(offer.name_ocr.clone());
            continue;
        };
        if offer.acquired {
            learned.insert(skill.id);
            continue;
        }
        // The second ring is only offered once the first one is learned.
        if let Some(first) = catalog.ring(skill, '◎', '○')
            && prefs.buy_rule == SkillBuyRule::ConfiguredOnly
        {
            learned.insert(first.id);
        }
        let Some(cost) = offer.cost else {
            continue;
        };
        if cost > current_sp {
            continue;
        }
        if resolved_options.contains_key(&skill.id) {
            continue;
        }
        let is_purple_debuff = skill.rate < 0 || skill.grade < 0;
        if offer.buyable_now && is_purple_debuff && !prefs.banned_skill_ids.contains(&skill.id) {
            purple_debuff_ids.push(skill.id);
        }
        let option = SkillOption {
            traits: PurchaseTraits {
                double_circle: skill.name.ends_with('◎'),
                inherited_unique: skill.id / 100_000 == 9,
                max_discount: offer.hint_discount_pct.is_some_and(|d| (40..=100).contains(&d)),
            },
            option_id: offer.name_ocr.clone(),
            family_id: if skill.group_id > 0 {
                skill.group_id.to_string()
            } else {
                format!("skill-{}", skill.id)
            },
            final_skill_id: skill.id,
            purchase_path: vec![PurchaseStep {
                skill_id: skill.id,
                cost,
            }],
            cost,
            replaces_skill_ids: BTreeSet::new(),
        };
        if offer.buyable_now {
            offer_order.push(VisionQuote::new(&option));
            resolved_options.insert(skill.id, option);
        } else {
            locked.push((skill, option));
        }
    }

    locked.extend(upgrades::hidden_rings(catalog, prefs, &resolved_options, &locked));
    upgrades::attach_paths(catalog, &learned, &mut resolved_options, locked, &mut offer_order);
    let snapshot = SkillSnapshot {
        skill_pt: current_sp,
        options: resolved_options.into_values().collect(),
    };
    BuiltVisionSnapshot {
        snapshot,
        offer_order,
        purple_debuff_ids,
        unmatched_ocr,
        unread_price_offers,
    }
}

#[cfg(test)]
#[path = "skill_match_tests.rs"]
mod tests;
