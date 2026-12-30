import assert from "node:assert/strict";
import test from "node:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";
import { curve, duration, forecastAxis, forecastView, keptRoll, luckAt, luckView, segments, signed } from "../src/lib/careerReport.ts";

const sample = (n) => Array.from({length:n}, (_,i) => ({turn:37+i, total:-17*i, joined:i!==0}));

test("old reports have no estimate and the first real forecast can stand on its own", () => {
  assert.equal(forecastView([]), undefined);
  assert.equal(forecastView(sample(8)), undefined);
  const old = sample(2);
  const point = {turn: 39, total: -17, joined: false, projected_score: 29740};
  const view = forecastView([...old, point]);
  assert.deepEqual(view.points, [point]);
  assert.equal(view.start, 39);
  assert.equal(view.score, 29740);
  assert.equal(view.change, undefined);
  assert.equal(view.recent, undefined);
  for (const scores of [[29740], [29740,29740], [29300,31000]]) {
    const [top, mid, bottom] = forecastAxis(scores);
    assert.ok(top > mid && mid > bottom && top > Math.max(...scores) && bottom < Math.min(...scores));
  }
});

test("forecasts show the change across unknown actions and races without inventing dates", () => {
  const trail = [30000, 30080, 29900, 30300, 30400, 30430, 30150].map((score,i) => ({
    turn: [1,2,3,4,11,13,14][i], total: 0, projected_score: score,
    joined: false, gap: i === 0 ? undefined : i === 4 ? "skill_points" : "preview_missing",
  }));
  const before = structuredClone(trail);
  const view = forecastView(trail);
  assert.equal(view.score, 30150);
  assert.equal(view.change, 150);
  assert.equal(view.recent, 70);
  assert.equal(view.low.turn, 3);
  assert.equal(view.high.turn, 13);
  assert.equal(view.uncertainSpend, true);
  assert.equal(luckAt(view.points, 11.8, true).turn, 11);
  assert.equal(luckAt(view.points, 12.3, true).turn, 13);
  assert.equal(luckView(trail).score, undefined);
  assert.deepEqual(trail, before);
});

async function app(t) {
  const vite = await createServer({
    configFile: false, server: { middlewareMode: true, hmr: false, watch: null },
    esbuild: { jsx: "automatic" }, optimizeDeps: { noDiscovery: true },
  });
  t.after(() => vite.close());
  return vite;
}

test("the home page and small window keep the original luck title when following", async (t) => {
  const vite = await app(t);
  globalThis.document = { documentElement: { setAttribute() {} } };
  t.after(() => { delete globalThis.document; });
  const { LuckRibbon } = await vite.ssrLoadModule("/src/components/home/LuckRibbon.tsx");
  const points = [
    {turn: 1, total: 0, joined: false, projected_score: 30000},
    {turn: 2, total: 25, joined: true, projected_score: 30064},
    {turn: 3, total: 25, joined: false, gap: "preview_missing", projected_score: 30123},
  ];
  const render = (options) => renderToStaticMarkup(createElement(LuckRibbon, { points, follow: true, ...options }));
  for (const compact of [false, true]) {
    const html = render({ compact });
    assert.match(html, /本局胡度.*30,123.*较开局.*\+123/);
    assert.match(render({ compact, follow: false }), /本局胡度.*\+25/);
  }
  assert.match(render({}), /展开胡度走势/);
  assert.match(render({ final: true }), /最终胡度.*30,123/);
  assert.match(render({ points: points.slice(1) }), /接手后胡度.*较首次/);
  assert.match(render({ points: sample(3) }), /接手后胡度.*−34/);
});

test("a reason belongs to the gap hovered, without changing scores or exposing unknown codes", async (t) => {
  const vite = await app(t);
  const { describeLuckGap } = await vite.ssrLoadModule("/src/lib/messages.ts");
  const points = sample(4);
  points[2] = { turn: 40, joined: false, total: -17, gap: "linked_trainings" };
  points[3] = { turn: 41, joined: false, total: -17, gap: "skill_points" };
  assert.match(describeLuckGap(luckAt(points, 39).gap), /同色/);
  assert.match(describeLuckGap(luckAt(points, 40.5).gap), /技能点/);
  assert.equal(describeLuckGap(undefined), undefined);
  assert.equal(describeLuckGap("future_reason"), undefined);
  assert.equal(luckView(points).score, -17);
  assert.equal(luckView(points).recent, undefined);
  assert.deepEqual(segments(points).map(s => s.length), [2, 1, 1]);
});

test("receiving a partial career needs five changes before it has a trend", () => {
  for(let n=0;n<=5;n++){
    const view=luckView(sample(n));
    assert.equal(view.recent,undefined);
    assert.equal(view.score,n>1?-17*(n-1):undefined);
    assert.equal(view.start,n?37:undefined);
  }
  const full=luckView(sample(6));
  assert.equal(full.recent,-85);
  assert.equal(full.low.turn,42);
  assert.equal(full.high.turn,38);
  assert.equal(signed(full.score),"−85");
  assert.equal(signed(0),"0");
  assert.equal(signed(17),"+17");
});

test("gaps separate measured curves and do not count as five comparable choices", () => {
  const trail=sample(12);
  trail[6]={turn:43,total:trail[5].total,joined:false};
  assert.deepEqual(segments(trail).map(group=>group.length),[6,6]);
  assert.equal(luckView(trail.slice(0,8)).recent,undefined);
  assert.equal(luckView(trail).recent,-102);
  assert.equal(luckView(trail.slice(0,7)).through,42);
  assert.equal(luckView(trail).broken,true);
  for(const group of segments(trail))assert.doesNotMatch(curve(group.map(p=>[p.turn,p.total])),/NaN|Infinity/);
  assert.equal(curve([[3,4]]),"M3 4");
});

test("hovering a gap selects the unchanged baseline without creating a measurement", () => {
  const trail = [
    {turn: 10, total: 0, joined: false},
    {turn: 13, total: -380, joined: true},
    {turn: 15, total: -380, joined: false},
    {turn: 16, total: -380, joined: false},
    {turn: 17, total: -140, joined: true},
  ];
  assert.equal(luckAt(trail, 11), trail[0]);
  assert.equal(luckAt(trail, 13), trail[1]);
  for (const turn of [13.1, 14, 14.9, 15]) assert.equal(luckAt(trail, turn), trail[2]);
  assert.equal(luckAt(trail, 15.2), trail[3]);
  assert.equal(luckAt(trail, 16.9), trail[4]);
  assert.deepEqual(segments(trail).map((g) => g.length), [2, 1, 2]);
  assert.equal(luckView(trail).score, -140);
  assert.equal(luckView(trail).recent, undefined);
});

test("the retained roll may differ from the highest score and need not be at its index", () => {
  const rolls=[{index:4,total:600},{index:1,total:950}];
  assert.equal(keptRoll({factors:{chosen:4,rolls}}),rolls[0]);
  assert.equal(keptRoll({factors:{chosen:2,rolls}}),undefined);
  assert.equal(keptRoll({factors:null}),undefined);
});

test("no recorded duration is different from a short run", () => {
  assert.equal(duration(null),"—");
  assert.equal(duration(61000),"01:01");
  assert.equal(duration(3661000),"01:01:01");
});
