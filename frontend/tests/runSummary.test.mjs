import assert from "node:assert/strict";
import test from "node:test";
import { careerShown, currentTask } from "../src/lib/runSummary.ts";

const session = (status, daily, state = "running") => ({
  run_status: { state }, active_tool: null, follow: null,
  daily_active: daily, daily_progress: [{ kind: "club_shoes", status: { status } }],
});

test("a stopped daily task can stay in history without hiding the next career", () => {
  for (const status of ["active", "paused", "deferred"]) {
    for (const state of ["running", "paused"]) {
      const resumed = session(status, false, state);
      assert.equal(currentTask(resumed), "养成");
      assert.equal(careerShown(resumed), true);
      assert.equal(careerShown(session(status, true, state)), false);
    }
  }
  assert.equal(careerShown(session("active", false, "idle")), false);
});

test("a daily session owns its first frame, pauses and deferred tasks", () => {
  assert.equal(currentTask(session("pending", true)), "日常");
  assert.equal(currentTask(session("deferred", true)), "日常");
  assert.equal(currentTask(session("active", true)), "日常：社团跑鞋");
  assert.equal(currentTask(session("paused", true, "paused")), "日常：社团跑鞋");
  const tool = { ...session("active", false), active_tool: "club_audit" };
  assert.equal(currentTask(tool), "小工具");
  assert.equal(careerShown(tool), false);
});
