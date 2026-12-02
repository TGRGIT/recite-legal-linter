/**
 * The linter, over there: a request/reply channel to the Web Worker that holds the
 * WebAssembly module. Every call the page makes into the linter goes through `call`, so
 * this is the one place the page and the module meet.
 */

/**
 * Start the worker. `onCrash(message)` is for a worker that died of something no call
 * was waiting on; it has to reach the reader wherever they are.
 */
export function createLinter({ onCrash }) {
  const worker = new Worker('/assets/lint-worker.js', { type: 'module' });
  const pending = new Map();
  let nextId = 0;

  worker.onmessage = ({ data }) => {
    const entry = pending.get(data.id);
    if (!entry) return;
    pending.delete(data.id);
    if (data.error) entry.reject(new Error(data.error));
    else entry.resolve(data.result);
  };
  worker.onerror = (event) => onCrash(event.message ?? 'unknown error');

  return function call(op, payload) {
    const id = nextId++;
    return new Promise((resolve, reject) => {
      pending.set(id, { resolve, reject });
      worker.postMessage({ id, op, payload });
    });
  };
}
