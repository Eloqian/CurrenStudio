import assert from "node:assert/strict";
import test from "node:test";
import { curve, duration, keptRoll, luckView, segments, signed } from "../src/lib/careerReport.ts";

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

test("gaps are not drawn or counted as five comparable choices", () => {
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
