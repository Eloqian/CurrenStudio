import test from "node:test";
import assert from "node:assert/strict";
import { createDefaultConfig } from "../src/lib/defaults.ts";
import { pageFromText, pageToText } from "../src/lib/configShare.ts";
import { betterTrial, factorScore, ratesFor, setRate, trialRoll } from "../src/lib/factorScore.ts";

const old = () => ({
  ...createDefaultConfig().factor_targets,
  green_weight: 20, white_weight: 7, white_weights: { 孤狼: 30 },
  star_percent: { blue: [10, 50, 90], red: [20, 40, 80], white: [0, 37, 125] },
});
const factor = (kind, name, stars) => ({ kind, name, stars });
const green = (n) => factor("green", "固有技能", n);
const white = (n) => factor("white", "孤狼", n);

test("old pages and profiles keep custom white percentages for green until the first edit", () => {
  const source = createDefaultConfig();
  source.factor_targets = old();
  for (const text of [pageToText("factors", source), JSON.stringify({ bundle: { old: source } })]) {
    const config = pageFromText("factors", text).apply(createDefaultConfig());
    const targets = config.factor_targets;
    assert.deepEqual([1, 2, 3].map((stars) => factorScore(targets, green(stars))), [0, 7.4, 25]);
    targets.star_percent = setRate(targets, "white", 1, 60);
    assert.deepEqual(ratesFor(targets, "green"), [0, 37, 125]);
    assert.equal(factorScore(targets, white(2)), 18);
    assert.equal(factorScore(targets, factor("white", "未指定", 1)), 7);
    const copied = pageToText("factors", config);
    assert.deepEqual(pageFromText("factors", copied).apply(createDefaultConfig()).factor_targets, targets);
    targets.star_percent = setRate(targets, "green", 1, 60);
    assert.equal(Object.hasOwn(targets.star_percent, "green"), false);
    targets.star_percent = setRate(targets, "green", 2, 140);
    assert.deepEqual(ratesFor(targets, "white"), [0, 60, 125]);
    assert.equal(factorScore(targets, green(3)), 28);
  }
});

test("each of the twelve fields updates only its own color and star", () => {
  const colors = ["blue", "red", "green", "white"];
  for (const color of colors) {
    for (let star = 0; star < 3; star++) {
      const base = old();
      const rate = ratesFor(base, color)[star] + 1;
      const edited = { ...base, star_percent: setRate(base, color, star, rate) };
      for (const c of colors) {
        const expected = [...ratesFor(old(), c)];
        if (c === color) expected[star] = rate;
        assert.deepEqual(ratesFor(edited, c), expected);
      }
      assert.deepEqual(base, old());
    }
  }
});

test("a malformed green setting rejects the entire import", () => {
  for (const green of [null, [], [1, 2], [3, 1, 4], [0, 2, 1001], [1, 2.5, 3], [1, 2, 3, 4]]) {
    const source = createDefaultConfig();
    source.factor_targets = old();
    source.factor_targets.star_percent.green = green;
    assert.equal(pageFromText("factors", pageToText("factors", source)), null);
  }
});

test("green changes the winning roll independently and remains visible before whites", () => {
  const t = { ...old(), green_weight: 40 };
  const common = [factor("blue", "speed", 1), factor("red", "mile", 1)];
  const left = [...common, green(3), white(1)];
  const right = [...common, green(1), white(3)];
  assert.ok(betterTrial(trialRoll(t, left), trialRoll(t, right)));
  t.star_percent.green = [100, 100, 100];
  assert.ok(betterTrial(trialRoll(t, right), trialRoll(t, left)));
  const shown = trialRoll(t, [...common, white(3), green(1)]);
  assert.deepEqual(shown.factors.map((f) => f.kind), ["blue", "red", "green", "white"]);
  assert.equal(shown.total, 97.5);
});

test("trial ties use hundredths, then blue, red, then the leftmost roll", () => {
  const t = { ...old(), green_weight: 1, white_weights: { 孤狼: 1 } };
  t.star_percent = { blue: [0, 1, 2], red: [0, 2, 4], white: [10, 20, 30] };
  const left = trialRoll(t, [white(3)]);
  const right = trialRoll(t, [green(1), white(2)]);
  assert.equal(left.total, right.total);
  assert.equal(betterTrial(right, left), false);
  const blue = trialRoll(t, [factor("blue", "speed", 2)]);
  const red = trialRoll(t, [factor("red", "long", 2)]);
  assert.ok(betterTrial(blue, red));
  t.star_percent.green = [100, 100, 100];
  assert.ok(betterTrial(red, trialRoll(t, [green(2)])));
});
