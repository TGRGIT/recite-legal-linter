/**
 * The linter, over there: a request/reply channel to the Web Worker that holds the
 * WebAssembly module. Every call the page makes into the linter goes through `call`, so
 * this is the one place the page and the module meet.
 */

/** What `onCrash` is told when the worker never started. */
export const NOT_LOADED = 'it could not be loaded, because this site was deployed without it or the connection dropped';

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
  // A worker whose own module could not be fetched dies with a bare `error` event: no
  // message, no file, no line. That is a site deployed without its WebAssembly modules,
  // or a connection that dropped while they loaded, and it is worth saying which.
  worker.onerror = (event) => onCrash(event.message || NOT_LOADED);

  return function call(op, payload) {
    const id = nextId++;
    return new Promise((resolve, reject) => {
      pending.set(id, { resolve, reject });
      worker.postMessage({ id, op, payload });
    });
  };
}
