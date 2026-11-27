import test from "node:test";
import assert from "node:assert/strict";
import { boundedRead, createReadQueue } from "../src/bounded-read.ts";

test("a hung read aborts and reports timeout even when the underlying IPC never resolves", async () => {
  let requested;
  await assert.rejects(
    boundedRead(signal => {
      requested = signal;
      return new Promise(() => {});
    }, 8),
    { name: "TimeoutError" },
  );
  assert.equal(requested.aborted, true);
  assert.equal(await boundedRead(async () => "ready", 100), "ready");
});

test("navigation stops a pending read and preserves the abort reason", async () => {
  const page = new AbortController();
  const promise = boundedRead(() => new Promise(() => {}), 500, page.signal);
  page.abort();
  await assert.rejects(promise, { name: "AbortError" });
});

test("read queue limits concurrency and skips jobs cancelled before starting", async () => {
  const queue = createReadQueue(2);
  const alive = new AbortController();
  const cancelled = new AbortController();
  const started = [], finish = [];
  const add = (label, signal = alive.signal) => queue(() => {
    started.push(label);
    return new Promise(done => finish.push(done));
  }, signal);
  const first = add("first"), second = add("second"), dropped = add("dropped", cancelled.signal);
  const last = add("last");
  cancelled.abort();
  await assert.rejects(dropped, { name: "AbortError" });
  assert.deepEqual(started, ["first", "second"]);
  finish[0]();
  await first;
  await new Promise(done => setImmediate(done));
  assert.deepEqual(started, ["first", "second", "last"]);
  finish[1](); finish[2]();
  await Promise.all([second, last]);
});
