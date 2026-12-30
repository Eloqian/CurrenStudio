import test from "node:test";
import assert from "node:assert/strict";
import { giveWhite, moveItem, moveWhite, whiteRows } from "../src/lib/factorMoves.ts";

const targets = { white_weights: { 甲: 20, 乙: 20, 丙: 40, 丁: 0 } };

test("a same-score move changes only display order and survives sorted storage", () => {
  const moved = moveWhite(targets, "乙", 20, 0);
  assert.deepEqual(moved, { white_order: ["丙", "乙", "甲", "丁"] });
  const stored = { ...moved, white_weights: { 丙: 40, 丁: 0, 甲: 20, 乙: 20 } };
  assert.deepEqual(whiteRows(stored)[1], { score: 20, names: ["乙", "甲"] });
});

test("a new score changes only the dragged factor, including moves to and from zero", () => {
  const moved = { ...targets, ...moveWhite(targets, "甲", 0, 1) };
  assert.deepEqual(moved.white_weights, { 甲: 0, 乙: 20, 丙: 40, 丁: 0 });
  assert.deepEqual(whiteRows(moved)[2].names, ["丁", "甲"]);
  const next = { ...moved, ...moveWhite(moved, "丁", 40, 0) };
  assert.deepEqual(whiteRows(next)[0].names, ["丁", "丙"]);
  const removed = { ...next, ...giveWhite(next, ["甲"], null) };
  assert.equal(removed.white_order.includes("甲"), false);
  assert.equal(whiteRows(removed).length, 2);
  assert.deepEqual(targets.white_weights, { 甲: 20, 乙: 20, 丙: 40, 丁: 0 });
});

test("no-op and out of range drops do not write a new setting", () => {
  for (const [name, score, at] of [["甲", 20, 0], ["乙", 20, 2], ["乙", 99, 0], ["戊", 40, 0], ["丁", 20, -1]]) {
    assert.equal(moveWhite(targets, name, score, at), null);
  }
});

test("a designated factor can move to either end without duplicating the other choices", () => {
  const order = ["speed", "long", "pace"];
  assert.deepEqual(moveItem(order, "pace", 0), ["pace", "speed", "long"]);
  assert.deepEqual(moveItem(order, "speed", 2), ["long", "pace", "speed"]);
  for (const at of [-1, 0, 3]) assert.equal(moveItem(order, "speed", at), null);
});

test("replaying an accepted drop preserves the score if another window shrank or moved the row", () => {
  const latest = { white_weights: { 甲: 20, 丙: 40, 丁: 0 } };
  const short = moveWhite(latest, "丙", 20, 2, true);
  assert.deepEqual(whiteRows({ ...latest, ...short })[0], { score: 20, names: ["甲", "丙"] });
  const gone = { white_weights: { 甲: 30, 丙: 40, 丁: 0 } };
  assert.deepEqual(moveWhite(gone, "丙", 20, 2, true).white_weights, { 甲: 30, 丙: 20, 丁: 0 });
  assert.equal(moveWhite(gone, "乙", 30, 1, true), null);
});
