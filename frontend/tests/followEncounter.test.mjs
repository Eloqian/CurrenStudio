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

async function renderPanel(t) {
  const vite = await createServer({
    configFile: false, server: { middlewareMode: true, hmr: false, watch: null },
    esbuild: { jsx: "automatic" }, optimizeDeps: { noDiscovery: true },
  });
  globalThis.document = { documentElement: { setAttribute() {} } };
  t.after(async () => { delete globalThis.document; await vite.close(); });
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
