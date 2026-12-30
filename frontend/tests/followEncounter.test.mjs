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

test("follow shows an agreed action or both labelled choices including swaps", async (t) => {
  const vite = await createServer({
    configFile: false, server: { middlewareMode: true, hmr: false, watch: null },
    esbuild: { jsx: "automatic" }, optimizeDeps: { noDiscovery: true },
  });
  globalThis.document = { documentElement: { setAttribute() {} } };
  t.after(async () => { delete globalThis.document; await vite.close(); });
  const { FollowPanel } = await vite.ssrLoadModule("/src/components/home/FollowPanel.tsx");
  const pick = { kind: "train", slot: 2, swaps: [], options: [], reasons: [] };
  const swap = { ...pick, kind: "consult", slot: 0, swaps: [{ from: "red", to: "blue" }] };
  const render = (data) => renderToStaticMarkup(createElement(FollowPanel, {
    follow: { phase: "ready", turn: 2, advice: null, missing: [], next: null, ...data },
  }));
  const common = render({ advice: { ...pick, reasons: [{ code: "encounter_agrees" }] } });
  assert.match(common, /练力量/);
  assert.match(common, /两种情况/);
  const both = render({ encounter_choices: [pick, swap] });
  assert.match(both, /没练过.*练力量.*练过.*商量.*练速度/);
  assert.doesNotMatch(both, /打开外出|正在计算|手动选/);
});

test("after a swap, only unread linked alternatives are named and advice stays ready", async (t) => {
  const vite = await createServer({
    configFile: false, server: { middlewareMode: true, hmr: false, watch: null },
    optimizeDeps: { noDiscovery: true },
  });
  t.after(() => vite.close());
  const { luckPreviewHint } = await vite.ssrLoadModule("/src/lib/followAdvice.ts");
  const board = ["blue", "red", "blue", "blue", "blue"].map((color, i) => ({
    color, open: i !== 4, gains: [0, 2, null, 3, 0],
  }));
  const advice = { kind: "train", slot: 0, reasons: [{code: "chosen_with_swap"}] };
  const follow = { board, phase: "ready", advice, next: null };
  assert.match(luckPreviewHint(follow), /力量、毅力/);
  assert.doesNotMatch(luckPreviewHint(follow), /速度|耐力|智力/);
  assert.equal(luckPreviewHint({...follow, advice:{...advice, reasons:[]}}), null);
  assert.equal(luckPreviewHint({...follow, advice:{...advice, kind:"consult"}}), null);
  assert.equal(luckPreviewHint({...follow, phase:"collecting"}), null);
  board[3].gains[2] = 0;
  assert.doesNotMatch(luckPreviewHint(follow), /毅力/);
  board[2].gains[2] = 0;
  assert.equal(luckPreviewHint(follow), null);
  assert.equal(follow.advice.slot, 0);
  assert.equal(follow.next, null);
});
