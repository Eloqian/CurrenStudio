import assert from "node:assert/strict";
import test from "node:test";
import { createServer } from "vite";
import { APTITUDE_LABELS } from "../src/lib/labels.ts";
import { blueScores, redScore, setRate } from "../src/lib/factorScore.ts";
import { removeAnswers, setAnswer } from "../src/lib/eventAnswers.ts";
import { createDefaultConfig, createEmptySnapshot } from "../src/lib/defaults.ts";

// Load the real store with the same TS imports as the app. No socket, device,
// notification, or installer is involved. Only a successful write changes disk.
async function settings(t, token) {
  const vite = await createServer({
    configFile: false, server: { middlewareMode: true, hmr: false, watch: null },
    optimizeDeps: { noDiscovery: true },
  });
  const original = globalThis.fetch;
  t.after(async () => {
    await vite.close();
    globalThis.fetch = original;
    delete globalThis.document;
    delete globalThis.window;
  });
  globalThis.document = { documentElement: { setAttribute() {} } };
  globalThis.window = { setTimeout() {} };
  const { useStudioStore: store } = await vite.ssrLoadModule("/src/store/useStudioStore.ts");
  const snapshot = createEmptySnapshot();
  let disk = createDefaultConfig();
  disk.ops.notifications.pushplus_token = token;
  const effects = [];
  const writes = [];
  const replies = [];
  globalThis.fetch = async (url, request) => {
    const { pathname, searchParams } = new URL(url);
    if (pathname === "/api/state") return Response.json(snapshot);
    if (pathname === "/api/config") {
      if (request.method === "GET") return Response.json(disk);
      const edit = JSON.parse(request.body);
      writes.push(edit.ops.notifications);
      const status = await (replies.shift() ?? 200);
      if (status !== 200) return Response.json({ code: "storage_error", detail: "fixture" }, { status });
      if (Number(searchParams.get("rev")) !== snapshot.config_rev) {
        return Response.json({ code: "config_outdated", detail: "fixture" }, { status: 409 });
      }
      disk = edit;
      snapshot.config_rev++;
      return Response.json(snapshot);
    }
    effects.push(pathname);
    return Response.json({ delivered: true });
  };
  store.setState({
    connection: "live", config: structuredClone(disk), snapshot: structuredClone(snapshot),
    bootstrap: { api_base_url: "http://studio.invalid", control_token: "fixture" },
  });
  const edit = (change) => store.getState().updateConfig((c) => ({
    ...c, ops: { ...c.ops, notifications: { ...c.ops.notifications, ...change } },
  }));
  const otherWindow = (overrides) => {
    disk.events.overrides = overrides;
    snapshot.config_rev++;
  };
  return { edit, effects, replies, writes, state: store.getState, saved: () => disk.ops.notifications, otherWindow, events: () => disk.events };
}

for (const action of ["sendTestNotification", "installUpdate"]) {
  for (const old of [null, "previous"]) {
    test(action + " waits for a failed token edit even after a successful toggle, old=" + old, async (t) => {
      const { edit, effects, replies, writes, state, saved } = await settings(t, old);
      let release;
      replies.push(new Promise((resolve) => { release = resolve; }));
      const first = edit({ pushplus_token: "replacement" });
      const second = edit({ notify_every_run_summary: true });
      const click = state()[action]();
      await new Promise((resolve) => setImmediate(resolve));
      assert.equal(writes.length, 1);
      assert.deepEqual(effects, []);
      release(500);
      assert.deepEqual(await Promise.all([first, second, click]), [false, true, undefined]);
      assert.equal(saved().pushplus_token, old);
      assert.equal(saved().notify_every_run_summary, true);
      assert.deepEqual(effects, []);
      assert.equal(state().toast.tone, "error");
      assert.equal(state().toast.detail, "HTTP 500 storage_error");
      state().showToast("error", "different error");
      state().dismissToast();
      await state()[action]();
      assert.deepEqual(effects, []);
      assert.equal(await edit({ pushplus_token: "replacement" }), true);
      await state()[action]();
      assert.equal(saved().pushplus_token, "replacement");
      assert.deepEqual(effects, [action === "installUpdate" ? "/api/update/install" : "/api/control/notify/test"]);
    });
  }
}

test("resaving one failed field does not acknowledge another, dismissing the rollback does", async (t) => {
  const { edit, effects, replies, state } = await settings(t, "saved");
  replies.push(500, 500);
  await edit({ pushplus_token: null });
  await edit({ webhook_url: "https://example.com/not-saved" });
  await edit({ pushplus_token: null });
  await state().installUpdate();
  assert.deepEqual(effects, []);
  assert.match(state().toast.text, /关闭这条提示/);
  state().dismissToast();
  await state().installUpdate();
  assert.deepEqual(effects, ["/api/update/install"]);
});

test("a failed edit cannot silently become the basis for saving or switching profiles", async (t) => {
  const { edit, effects, replies, state } = await settings(t, "saved");
  replies.push(500);
  const write = edit({ pushplus_token: null });
  await state().saveProfileAs("copy");
  await state().switchProfile("other");
  assert.equal(await write, false);
  assert.deepEqual(effects, []);
  assert.equal(state().config.ops.active_profile, "default");
  assert.equal(state().config.ops.notifications.pushplus_token, "saved");
});

test("a successful retry already in the same queue permits one test notification", async (t) => {
  const { edit, effects, replies, state, saved } = await settings(t, "saved");
  replies.push(500);
  const first = edit({ pushplus_token: "first" });
  const second = edit({ pushplus_token: "second" });
  await state().sendTestNotification();
  assert.deepEqual(await Promise.all([first, second]), [false, true]);
  assert.equal(saved().pushplus_token, "second");
  assert.deepEqual(effects, ["/api/control/notify/test"]);
});

test("export cannot replace a save failure with a stale download", async (t) => {
  const { edit, effects, replies, state } = await settings(t, "saved");
  replies.push(500);
  const saving = edit({ pushplus_token: "replacement" });
  await state().exportProfileForShare("default");
  assert.equal(await saving, false);
  assert.deepEqual(effects, []);
  assert.match(state().toast.text, /暂未导出/);
  assert.equal(state().toast.detail, "HTTP 500 storage_error");
  assert.doesNotMatch(JSON.stringify(state().toast), /replacement|fixture/);
});

test("adding, editing and deleting answers replay only the targeted events after a 409", async (t) => {
  const { state, otherWindow, replies, writes, events } = await settings(t, null);
  const save = (change) => state().updateConfig((c) => ({ ...c, events: { ...c.events, ...change(c.events) } }));
  const lamp = 809044007;
  const busy = 809044001;
  const outing = 809044004;
  for (const [edit, expected] of [
    [setAnswer(busy, 0), { [lamp]: 0, [outing]: 1, [busy]: 0 }],
    [setAnswer(busy, 1), { [lamp]: 0, [outing]: 1, [busy]: 1 }],
    [removeAnswers([busy, outing]), { [lamp]: 0 }],
  ]) {
    assert.ok(await save(setAnswer(lamp, 1)));
    const sent = writes.length;
    let release;
    replies.push(new Promise((resolve) => { release = resolve; }));
    const pending = save(edit);
    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(writes.length, sent + 1);
    otherWindow({ ...events().overrides, [lamp]: 0, [outing]: 1 });
    release(200);
    assert.ok(await pending);
    assert.equal(writes.length, sent + 2);
    assert.deepEqual(events().overrides, expected);
    assert.deepEqual(state().config.events.overrides, expected);
  }
});

const blue = (i, score) => (t) => ({ blue_weights: blueScores(t).map((old, index) => index === i ? score : old) });
const red = (tag, score) => (t) => ({
  red_weights: Object.fromEntries(Object.keys(APTITUDE_LABELS).map((key) => [key, key === tag ? score : redScore(t, key)])),
});
const stars = (color, i, percent) => (t) => ({ star_percent: setRate(t, color, i, percent) });

for (const [label, seed, first, next] of [
  ["blue weights", null, blue(0, 60), blue(1, 70)],
  ["red weights", null, red("long", 30), red("mile", 70)],
  ["two rates of one colour", stars("blue", 1, 32), stars("blue", 0, 10), stars("blue", 2, 130)],
  ["rates initially omitted", null, stars("green", 0, 20), stars("white", 2, 130)],
  ["rates previously shared", stars("blue", 2, 120), stars("green", 0, 20), stars("white", 1, 83)],
]) {
  test("an unrelated factor edit cannot clear the previous failure: " + label, async (t) => {
    const { state, replies, effects } = await settings(t, null);
    const save = (edit) => state().updateConfig((c) => ({ ...c, factor_targets: { ...c.factor_targets, ...edit(c.factor_targets) } }));
    if (seed) assert.ok(await save(seed));
    replies.push(500);
    assert.deepEqual(await Promise.all([save(first), save(next)]), [false, true]);
    assert.equal(state().toast?.tone, "error");
    await state().installUpdate();
    assert.deepEqual(effects, []);
    assert.ok(await save(first));
    await state().installUpdate();
    assert.deepEqual(effects, ["/api/update/install"]);
  });
}
