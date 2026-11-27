/** Bound both the browser request and our wait for an IPC response. */
export async function boundedRead<T>(
  read: (signal: AbortSignal) => Promise<T>,
  timeoutMs: number,
  parent?: AbortSignal,
): Promise<T> {
  parent?.throwIfAborted();
  const controller = new AbortController();
  const abortParent = () => controller.abort(parent?.reason);
  const timer = setTimeout(() => {
    controller.abort(new DOMException("Read timed out", "TimeoutError"));
  }, timeoutMs);
  parent?.addEventListener("abort", abortParent, { once: true });
  let stop: (() => void) | undefined;
  try {
    const expired = new Promise<never>((_, reject) => {
      stop = () => reject(controller.signal.reason);
      controller.signal.addEventListener("abort", stop, { once: true });
    });
    return await Promise.race([
      expired,
      Promise.resolve().then(() => {
        controller.signal.throwIfAborted();
        return read(controller.signal);
      }),
    ]);
  } finally {
    clearTimeout(timer);
    parent?.removeEventListener("abort", abortParent);
    if (stop) controller.signal.removeEventListener("abort", stop);
  }
}

/** A small FIFO for read-only background work. Cancelled jobs never start. */
export function createReadQueue(limit: number) {
  let active = 0;
  const pending = new Set<() => void>();
  function drain() {
    while (active < limit && pending.size) pending.values().next().value!();
  }
  return function enqueue<T>(read: () => Promise<T>, signal: AbortSignal): Promise<T> {
    if (signal.aborted) return Promise.reject(signal.reason);
    return new Promise((resolve, reject) => {
      const cancel = () => {
        pending.delete(start);
        reject(signal.reason);
      };
      const start = () => {
        pending.delete(start);
        signal.removeEventListener("abort", cancel);
        active++;
        void Promise.resolve().then(() => {
          signal.throwIfAborted();
          return read();
        }).then(resolve, reject).finally(() => {
          active--;
          drain();
        });
      };
      pending.add(start);
      signal.addEventListener("abort", cancel, { once: true });
      drain();
    });
  };
}
