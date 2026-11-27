import test from "node:test";
import assert from "node:assert/strict";
import { matchesAccountProfile, summarizeAccountKeys, readAccountKeyReadiness } from "../src/account-key-readiness.ts";

const ready = {
  platform: "macos", dataDir: "/local/wxid_a",
  databaseKey: { present: true, verifiedDatabases: 22, totalDatabases: 22, keysFile: null },
  imageKey: { present: true, verified: true }, guidance: [],
};
const missing = { ...ready, dataDir: null,
  databaseKey: { present: false, verifiedDatabases: 0, totalDatabases: 22, keysFile: null },
  imageKey: { present: false, verified: false } };

test("account summaries require both full database coverage and verified image keys", () => {
  assert.equal(summarizeAccountKeys(ready).state, "ready");
  assert.equal(summarizeAccountKeys(missing).state, "missing");
  assert.equal(summarizeAccountKeys({ ...ready, imageKey: { present: true, verified: false } }).state, "partial");
  assert.equal(summarizeAccountKeys({ ...ready, databaseKey: { ...ready.databaseKey, verifiedDatabases: 0 } }).state, "partial");
  assert.equal(summarizeAccountKeys({ ...ready, databaseKey: { ...ready.databaseKey, totalDatabases: 23 } }).state, "partial");
});

test("local folder matching excludes unrelated, prefix and double-suffixed accounts", () => {
  assert.equal(matchesAccountProfile("wxid_a", "/local/wxid_a"), true);
  assert.equal(matchesAccountProfile(" wxid_a ", "/local/wxid_a_0aF9"), true);
  for (const dir of ["/local/wxid_ab", "/local/wxid_b_0001", "/local/wxid_a_0001_0002", "/local/wxid_a_zzzz"])
    assert.equal(matchesAccountProfile("wxid_a", dir), false);
  assert.equal(matchesAccountProfile("", "/local/wxid_a"), false);
});

test("a ready configured account does not need to scan local preparation files", async () => {
  const value = await readAccountKeyReadiness(async () => ready, () => assert.fail("unnecessary local scan"));
  assert.equal(value.state, "ready");
});

test("prepared keys can report readiness before being applied to this account", async () => {
  const value = await readAccountKeyReadiness(async () => missing, async () => summarizeAccountKeys(ready));
  assert.equal(value.state, "ready");
  assert.equal(value.verified, 22);
});

test("partial snapshots are never merged into false readiness", async () => {
  const databaseOnly = { ...ready, imageKey: { present: false, verified: false } };
  const imageOnly = { ...ready, databaseKey: missing.databaseKey };
  const value = await readAccountKeyReadiness(async () => databaseOnly, async () => summarizeAccountKeys(imageOnly));
  assert.equal(value.state, "partial");
  assert.equal(value.imageVerified, false);
});

test("check failure stays unknown instead of becoming missing", async () => {
  await assert.rejects(readAccountKeyReadiness(async () => { throw new Error("offline"); }));
  await assert.rejects(readAccountKeyReadiness(async () => missing, async () => { throw new Error("denied"); }));
  const value = await readAccountKeyReadiness(async () => { throw new Error("offline"); }, async () => summarizeAccountKeys(missing));
  assert.equal(value.state, "missing");
});

const { watchPendingImageKey } = await import("../src/account-key-readiness.ts");
const tick = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
const pendingImage = { state: "partial", verified: 22, total: 22, imagePresent: true, imageVerified: false };
const verifiedImage = { ...pendingImage, state: "ready", imageVerified: true };

function timerHarness() {
  const jobs = new Map(); let next = 0;
  return {
    jobs,
    schedule(task, delay) { jobs.set(++next, { task, delay }); return next; },
    clear(id) { jobs.delete(id); },
    fire() { const [id, job] = jobs.entries().next().value; jobs.delete(id); job.task(); },
  };
}

test("saved image keys recheck automatically and stop after verification", async () => {
  const timer = timerHarness(), values = [];
  let reads = 0;
  const watcher = watchPendingImageKey({
    ...timer, read: async () => ++reads === 1 ? pendingImage : verifiedImage,
    onValue: value => values.push(value), onError: () => assert.fail("unexpected failure"),
    onChecking: () => {}, isVisible: () => true,
  });
  await tick();
  assert.equal(timer.jobs.values().next().value.delay, 10000);
  timer.fire();
  await tick();
  assert.equal(reads, 2);
  assert.equal(values.at(-1).imageVerified, true);
  assert.equal(timer.jobs.size, 0);
  watcher.visibilityChanged();
  await tick();
  assert.equal(reads, 2);
  watcher.stop();
});

test("automatic verification pauses while hidden and never overlaps requests", async () => {
  const timer = timerHarness(); let visible = false, reads = 0, resolve;
  const watcher = watchPendingImageKey({
    ...timer, read: () => { reads++; return new Promise(done => { resolve = done; }); },
    onValue: () => {}, onError: () => {}, onChecking: () => {}, isVisible: () => visible,
  });
  assert.equal(reads, 0);
  visible = true; watcher.visibilityChanged(); watcher.visibilityChanged();
  assert.equal(reads, 1);
  resolve(pendingImage); await tick();
  assert.equal(timer.jobs.size, 1);
  visible = false; watcher.visibilityChanged();
  assert.equal(timer.jobs.size, 0);
  visible = true; watcher.visibilityChanged();
  assert.equal(reads, 2);
  watcher.stop();
  resolve(pendingImage); await tick();
  assert.equal(timer.jobs.size, 0);
});

test("verification failures back off without falsely reporting a verified key", async () => {
  const timer = timerHarness(), values = [], errors = []; let reads = 0;
  const watcher = watchPendingImageKey({
    ...timer, read: async () => {
      if (++reads === 2) throw new Error("temporary read failure");
      return reads === 1 ? pendingImage : verifiedImage;
    },
    onValue: value => values.push(value), onError: retrying => errors.push(retrying),
    onChecking: () => {}, isVisible: () => true,
  });
  await tick(); timer.fire(); await tick();
  assert.deepEqual(errors, [true]);
  assert.equal(values.at(-1).imageVerified, false);
  assert.equal(timer.jobs.values().next().value.delay, 30000);
  timer.fire(); await tick();
  assert.equal(values.at(-1).imageVerified, true);
  assert.equal(timer.jobs.size, 0);
  watcher.stop();
});

test("navigation stops pending verification and suppresses late results", async () => {
  const timer = timerHarness(); let resolve, updates = 0;
  const watcher = watchPendingImageKey({
    ...timer, read: () => new Promise(done => { resolve = done; }),
    onValue: () => updates++, onError: () => updates++, onChecking: () => {},
    isVisible: () => true,
  });
  watcher.stop(); resolve(pendingImage); await tick();
  assert.equal(updates, 0);
  assert.equal(timer.jobs.size, 0);
});

test("missing image keys do not start an automatic verification loop", async () => {
  const timer = timerHarness();
  const watcher = watchPendingImageKey({
    ...timer, read: async () => ({ ...pendingImage, imagePresent: false }),
    onValue: () => {}, onError: () => {}, onChecking: () => {}, isVisible: () => true,
  });
  await tick();
  assert.equal(timer.jobs.size, 0);
  watcher.stop();
});
