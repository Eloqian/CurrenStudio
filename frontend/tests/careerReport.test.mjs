import assert from "node:assert/strict";
import test from "node:test";
import { curve, duration, keptRoll, luckAt, luckView, segments, signed } from "../src/lib/careerReport.ts";

const sample = (n) => Array.from({length:n}, (_,i) => ({turn:37+i, total:-17*i, joined:i!==0}));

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
