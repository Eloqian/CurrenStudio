import assert from "node:assert/strict";
import test from "node:test";
import { createServer } from "vite";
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
      assert.equal(Number(searchParams.get("rev")), snapshot.config_rev);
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
  return { edit, effects, replies, writes, state: store.getState, saved: () => disk.ops.notifications };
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
