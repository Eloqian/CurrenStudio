import assert from "node:assert/strict";
import test from "node:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";
import { missingHints } from "../src/lib/followHints.ts";

test("a missing first encounter never directs the player to take an outing", () => {
  const [msg] = missingHints([{ code: "friend_encounter", blocking: true }]);
  assert.match(msg, /凉花.*羁绊/);
  assert.doesNotMatch(msg, /外出|名单/);
});

async function renderer(t) {
  const vite = await createServer({
    configFile: false, server: { middlewareMode: true, hmr: false, watch: null },
    esbuild: { jsx: "automatic" }, optimizeDeps: { noDiscovery: true },
  });
  globalThis.document = { documentElement: { setAttribute() {} } };
  t.after(async () => { delete globalThis.document; await vite.close(); });
  return vite;
}

async function renderPanel(t) {
  const vite = await renderer(t);
  const { FollowPanel } = await vite.ssrLoadModule("/src/components/home/FollowPanel.tsx");
  return (data) => renderToStaticMarkup(createElement(FollowPanel, {
    follow: { phase: "ready", turn: 2, advice: null, missing: [], next: null, ...data },
  }));
}

test("follow shows an agreed action or both labelled choices including swaps", async (t) => {
  const render = await renderPanel(t);
  const pick = { kind: "train", slot: 2, swaps: [], options: [], reasons: [] };
  const swap = { ...pick, kind: "consult", slot: 0, swaps: [{ from: "red", to: "blue" }] };
  const common = render({ advice: { ...pick, reasons: [{ code: "encounter_agrees" }] } });
  assert.match(common, /练力量/);
  assert.match(common, /两种情况/);
  const late = render({ turn: 56, advice: { ...pick, reasons: [{ code: "history_comparison" }] } });
  assert.match(late, /练力量.*本局记录不全/);
  assert.doesNotMatch(late, /给不了训练建议|重开|重新开始/);
  const both = render({ encounter_choices: [pick, swap] });
  assert.match(both, /没练过.*练力量.*练过.*商量.*练速度/);
  assert.doesNotMatch(both, /打开外出|正在计算|手动选/);
});

test("the training board shows only confirmed portraits and keeps text for older snapshots", async (t) => {
  const render = await renderPanel(t);
  const person = { card_type: 0, bond: 85, hint: true, friendship: true };
  const board = Array.from({ length: 5 }, () => ({
    color: null, gains: [12, 0, 0, 0, 0], level_gain: null, skill_points: 2, failure_rate: 0,
    vitality: null, open: true, partners: [],
  }));
  board[0].partners.push(
    { ...person, name: "甲", portrait: "QUJD" },
    { ...person, name: "理事长", portrait: "REVG", card_type: null, bond: 0, hint: false, friendship: false },
    { ...person, card_type: 3, hint: false, friendship: false },
    { ...person, name: "乙", card_type: 2, hint: false, friendship: false },
    { ...person, card_type: null, bond: null, portrait: "unconfirmed", hint: false, friendship: false },
  );
  const markup = render({ board });
  assert.match(markup, /aria-label="甲，速度，羁绊 85，友情训练，有技能提示"/);
  assert.match(markup, /aria-label="理事长，羁绊 0"/);
  assert.equal(markup.match(/<img src="data:image\/jpeg;base64,/g)?.length, 2);
  assert.match(markup, /cs-training-hint[^>]*>!</);
  assert.match(markup, />毅</);
  assert.match(markup, />力</);
  assert.match(markup, />\?</);
  assert.doesNotMatch(markup, /unconfirmed/);
});

test("a partial board shows progress and the next page, with no training choice", async (t) => {
  const render = await renderPanel(t);
  const board = Array.from({ length: 5 }, (_, i) => ({
    color: null, gains: i < 2 ? [12, 0, 0, 0, 0] : Array(5).fill(null), level_gain: null, skill_points: i < 2 ? 4 : null,
    failure_rate: i < 2 ? 3 : null, vitality: null, open: i !== 4, partners: [],
  }));
  const missing = [2, 3].map((slot) => ({ slot, code: "training_slot", blocking: true }));
  const markup = render({ phase: "collecting", board, missing, next: { code: "view_training", slot: 2 } });
  assert.match(markup, /已看清 2 \/ 4 项训练/);
  assert.match(markup, /aria-valuenow="2".*aria-valuemax="4"/);
  assert.match(render({ phase: "collecting", board, missing }), /已经选中的训练不要再点/);
  assert.match(markup, /点一下力量，只看不确认/);
  assert.doesNotMatch(markup, /练速度|练耐力|建议练这个|正在计算/);
  const advice = { kind: "train", slot: 2, swaps: [], options: [], reasons: [{ code: "history_comparison" }] };
  const searching = render({ phase: "searching", advice });
  assert.match(searching, /练力量/);
  assert.match(searching, /本局记录不全/);
  assert.match(searching, /正在重算/);
});

test("the large and compact automatic views label only estimated choices", async (t) => {
  const vite = await renderer(t);
  const { useStudioStore } = await vite.ssrLoadModule("/src/store/useStudioStore.ts");
  const { AdviceCard } = await vite.ssrLoadModule("/src/components/home/AdviceCard.tsx");
  const { CompactHudView } = await vite.ssrLoadModule("/src/components/layout/CompactHudView.tsx");
  const snapshot = useStudioStore.getInitialState().snapshot;
  Object.assign(snapshot, { run_status: { state: "running" }, latest_ai_advice: { action: { kind: "train_2", train: 2 } } });
  for (const solver_tier of ["uaf_history_comparison", "uaf_nn"]) {
    snapshot.vision_parity = { solver_tier };
    for (const Component of [AdviceCard, CompactHudView]) {
      const markup = renderToStaticMarkup(createElement(Component));
      assert.match(markup, /练力量/);
      assert.equal(markup.includes("本局记录不全"), solver_tier === "uaf_history_comparison");
    }
  }
});

test("ambiguous factors and unread portraits do not give misleading directions", () => {
  const hint = (code, slot) => missingHints([{ code, slot, blocking: true }]).join("");
  assert.doesNotMatch(hint("blue_factors"), /回到|返回/);
  assert.doesNotMatch(hint("training_person", 2), /同一个人|自己选/);
  assert.match(hint("training_level_gain", 1), /耐力/);
  const caps = missingHints(["stat_cap", "blue_factors"].map((code) => ({ code, blocking: true })));
  assert.equal(caps.length, 1);
  assert.match(caps[0], /上限对不上/);
});

test("a deck check keeps the observed rewards and does not imply the board is ready", async (t) => {
  const render = await renderPanel(t);
  const board = Array.from({ length: 5 }, () => ({
    color: null, gains: [12, 0, 0, 0, 0], skill_points: 4, failure_rate: 0,
    level_gain: null, vitality: null, open: true, partners: [],
  }));
  const missing = [0, 1, 2, 4].map((slot) => ({ slot, code: "training_person", blocking: true }));
  const deck = { code: "support_card_id", slot: 5, blocking: true };
  const panel = (items, next) => render({ phase: "collecting", turn: 26, board, missing: items, next });
  const first = panel([...missing, deck], { code: "back_to_lobby" });
  assert.match(first, /已查看 5 \/ 5 项训练.*待核对编成/);
  assert.match(first, /回到养成主界面/);
  assert.doesNotMatch(first, /已看清 1|还没看清|建议练这个|正在计算/);
  const again = panel([missing[0]], { code: "view_training", slot: 0 });
  assert.match(again, /已看清 4 \/ 5 项训练.*点一下速度，只看不确认/);
  board[3].skill_points = null;
  board[4].open = false;
  assert.match(panel([...missing, deck, { code: "training_skill_points", slot: 3, blocking: true }],
    { code: "view_training", slot: 3 }), /已查看 3 \/ 4 项训练/);
});

test("the follow panel names the missing gain without blaming an identified partner", async (t) => {
  const render = await renderPanel(t);
  const board = Array.from({ length: 5 }, (_, i) => ({
    color: "red", gains: [i < 3 ? 0 : null, 6, 23, 114, 12], level_gain: 7, skill_points: 63,
    failure_rate: 0, vitality: -15, open: true, partners: [],
  }));
  const missing = [3, 4].map((slot) => ({ code: "training_gain", slot, blocking: true }));
  const text = render({ phase: "collecting", turn: 75, board, missing });
  assert.match(text, /已看清 3 \/ 5/);
  assert.match(text, /毅力、智力训练的速度增量/);
  assert.doesNotMatch(text, /伙伴头像|建议练这个/);
});

test("follow gives one direction for the current part of the status list", async (t) => {
  const render = await renderPanel(t);
  const missing = [{ code: "conditions", blocking: true }, { code: "aptitudes", blocking: false }];
  const show = (code) => render({ phase: "collecting", next: { code }, missing });
  const open = show("open_details");
  assert.equal(open.match(/打开“?能力详情/g)?.length, 1);
  assert.match(open, /不影响这次建议.*场地.*距离/);
  for (const [code, text] of [
    ["check_status", /停在“状态”页/],
    ["hold", /先停在这一页/],
    ["scroll_up", /往上翻/],
    ["scroll_down", /往下翻/],
  ]) {
    const panel = show(code);
    assert.match(panel, text);
    assert.doesNotMatch(panel, /打开“?能力详情|翻到底/);
    if (code !== "scroll_down") assert.doesNotMatch(panel, /往下翻/);
  }
});

test("the overview has a single instruction even when both levels and tournament results are missing", async (t) => {
  const render = await renderPanel(t);
  const missing = ["sport_level", "tournament_wins"].map((code) => ({ code, blocking: true }));
  const show = (code) => render({ phase: "collecting", next: { code }, missing });
  assert.equal(show("open_overview").match(/打开.*?项目总览/g)?.length, 1);
  assert.match(show("hold"), /先停在这一页.*等级.*大会/);
  assert.doesNotMatch(show("hold"), /打开.*项目总览|对不上/);
  assert.doesNotMatch(show("close_page"), /打开.*项目总览/);
});
