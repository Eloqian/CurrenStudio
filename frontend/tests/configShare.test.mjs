import test from "node:test";
import assert from "node:assert/strict";
import { createDefaultConfig, DEFAULT_SKILL_TYPES } from "../src/lib/defaults.ts";
import { pageFromText, pageToText } from "../src/lib/configShare.ts";
import { ranksToText } from "../src/lib/skillRanks.ts";

function example() {
  const cfg = createDefaultConfig();
  Object.assign(cfg.skill_prefs, {
    surface: "dirt", must_buy_skill_ids: [13, 14], end_only_skill_ids: [15], banned_skill_ids: [16],
    skill_priorities: { 17: 2, 18: 2, 19: -1 }, skill_order: [14, 13, 18, 17],
    buy_rule: "configured_only", buy_timing: "before_races", pre_race_min_sp: 650, leftover_rule: "best_value",
    skill_types: { order: [...DEFAULT_SKILL_TYPES.order].reverse(), styles: ["pace", "runaway"], distances: ["long"] },
    skip_skill_evolution: true, mid_run_buy_turns: [31, 55],
    staged_budgets: [{ min_turn: 1, max_turn: 40, max_spend_pt: null, reserve_pt: 40, allowed_skill_tiers: [[13]], allow_fallback_skills: false }],
  });
  Object.assign(cfg.factor_targets, {
    blue_weights: [3, 1, 0, 2, 0], red_weights: { long: 50, pace: 0 }, green_weight: 5, white_weight: 8,
    white_weights: { 甲: 40, 乙: 40, 丙: 0 }, white_order: ["甲", "乙"], order: ["pace", "speed", "long"],
    star_percent: { blue: [0, 50, 100], red: [10, 25, 100], green: [0, 70, 150], white: [40, 80, 100] },
    max_tp_per_reroll: 15, stop_on_target_3star: true,
    groups: [{ min_blue_stars: 3, blue_stats: [2], min_red_stars: 1, red_tags: ["32"],
      required_white_tags: ["甲"], min_white_stars: 0, min_white_count: 0, weight: 10 }],
  });
  cfg.policy.allow_free_factor_reroll = true;
  cfg.prep.stop_before_skills = true;
  cfg.prep.stop_before_factors = true;
  cfg.device.instance_player_name = "private-device";
  cfg.ops.notifications.pushplus_token = "private-key";
  cfg.ops.active_profile = "private-name";
  return cfg;
}

for (const page of ["skills", "factors"]) {
  test(page + " can be copied alone or taken from a profile, without carrying other settings", () => {
    const source = example();
    const before = createDefaultConfig();
    before.prep.stop_before_start = true;
    before.policy.max_runs = 12;
    before.races.target_races_by_turn = { 55: 142 };
    const expected = structuredClone(before);
    if (page === "skills") {
      expected.skill_prefs = source.skill_prefs;
      expected.prep.stop_before_skills = true;
    } else {
      expected.factor_targets = source.factor_targets;
      expected.prep.stop_before_factors = true;
      expected.policy.allow_free_factor_reroll = true;
    }
    const copy = pageToText(page, source);
    assert.doesNotMatch(copy, /private-|notification|mumu_root|device|target_races_by_turn/);
    const file = JSON.stringify({ name: "sample", bundle: { sample: source } });
    for (const text of [copy, file]) {
      const incoming = pageFromText(page, " \n" + text + "\r\n");
      assert.deepEqual(incoming.apply(structuredClone(before)), expected);
      if (page === "factors") assert.match(incoming.confirmLabel, /15 TP/);
    }
  });

  test(page + " replaces omitted defaults, without retaining the previous page's optional fields", () => {
    const defaults = createDefaultConfig();
    const pageKey = page === "skills" ? "skill_prefs" : "factor_targets";
    const next = pageFromText(page, pageToText(page, defaults)).apply(example());
    assert.deepEqual(next[pageKey], defaults[pageKey]);
  });

  test(page + " ignores malformed text, mixed pages, unknown versions and multiple profiles", () => {
    const cfg = example();
    const other = page === "skills" ? "factors" : "skills";
    const share = pageToText(page, cfg);
    const version = page === "skills" ? "卡莲技能" : "卡莲因子";
    for (const value of ["", "{", "null", "[]", "赛程 17-2", share.slice(0,-1), pageToText(other, cfg),
      JSON.stringify({ ...JSON.parse(share), [version]: 2 }), JSON.stringify({ bundle: { a: cfg, b: cfg } })]) {
      assert.equal(pageFromText(page, value), null);
    }
  });
}

test("a bad field cannot partially overwrite a page", () => {
  for (const [page, key, changes] of [
    ["skills", "skill_prefs", [
      { surface: "grass" }, { skill_order: [11, 11] }, { skill_priorities: { bad: 1 } }, { skill_types: { ...DEFAULT_SKILL_TYPES, order: [] } },
      { must_buy_skill_ids: [0] }, { skip_skill_evolution: "on" }, { min_pt_to_buy: undefined }, { staged_budgets: [null] },
    ]],
    ["factors", "factor_targets", [
      { blue_weights: [0, 1] }, { red_weights: { bad: 1 } }, { white_weights: { 甲: -1 } },
      { white_weights: JSON.parse('{"__proto__":2}') }, { order: ["speed", "speed"] }, { groups: [{}] },
      { max_tp_per_reroll: 101 }, { star_percent: { blue: [3, 2, 1], white: [10, 20, 30], red: [4, 30, 100] } },
    ]],
  ]) {
    for (const change of changes) {
      const broken = example();
      Object.assign(broken[key], change);
      assert.equal(pageFromText(page, pageToText(page, broken)), null);
    }
  }
});

test("earlier skill lists merge by name, including punctuation and explicit order", () => {
  const catalog = [{ id: 13, name: "甲，乙" }, { id: 14, name: "丙○" }, { id: 16, name: "丁" }];
  const plain = ranksToText(example().skill_prefs, catalog);
  const before = createDefaultConfig();
  before.skill_prefs.must_buy_skill_ids = [55];
  before.skill_prefs.skip_skill_evolution = true;
  const merged = pageFromText("skills", plain + "\n低：未知技能", catalog).apply(before);
  assert.deepEqual(merged.skill_prefs.must_buy_skill_ids, [55, 14, 13]);
  assert.deepEqual(merged.skill_prefs.skill_order, [14, 13]);
  assert.deepEqual(merged.skill_prefs.banned_skill_ids, [16]);
  assert.equal(merged.skill_prefs.skip_skill_evolution, true);
  assert.equal(pageFromText("skills", "高：没有这个技能", catalog), null);
  assert.equal(pageFromText("factors", plain, catalog), null);
  const repeated = pageFromText("skills", "必买：丙○＞丙○＞甲，乙", catalog).apply(createDefaultConfig());
  assert.deepEqual(repeated.skill_prefs.skill_order, [14, 13]);
  assert.ok(pageFromText("skills", pageToText("skills", repeated)));
});
