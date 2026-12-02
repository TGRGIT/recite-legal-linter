/**
 * The linter, off the main thread.
 *
 * Nothing here reaches the network beyond the same-origin modules it imports. It exists
 * so that a 400-page brief cannot freeze the page: WebAssembly runs to completion once
 * entered, so the only way to keep the interface answering is to enter it somewhere else.
 */

import init, {
  lint, lint_from, lint_document_from, rewrite, catalog, build_info, lookup_plan, lookup_cites,
  connect,
} from '/pkg/recite.js';

let ready = null;

function boot() {
  ready ??= init().then(() => ({
    catalog: JSON.parse(catalog()),
    build: JSON.parse(build_info()),
  }));
  return ready;
}

// ── the PDF reader, when it is wanted ─────────────────────────────────────

/**
 * The reader is its own WebAssembly module, fetched the first time somebody drops a PDF.
 *
 * It costs about half a megabyte — most of what the linter itself costs — because a PDF
 * has no paragraphs in it and finding them takes a PDF library. Somebody checking a
 * `.docx` should not be made to download that, so this import is where it happens rather
 * than at the top of the file.
 */
let reader = null;
function pdfReader() {
  reader ??= import('/pkg/pdf/recite_pdf.js')
    .then(async (module) => {
      await module.default();
      return module;
    })
    .catch((err) => {
      reader = null;                  // so that a retry is not stuck with the failure
      throw new Error(`the PDF reader could not be loaded: ${err.message}`);
    });
  return reader;
}

/**
 * The last file read, held so that changing a setting re-lints without reading the PDF
 * again — the same bargain the linter strikes with its compiled configuration. Name,
 * length and — for a document fetched from Drive or SharePoint — its revision, because
 * the page hands the bytes over afresh every time and there is one file open at a time,
 * and a Refresh brings a new revision under the same name that may be the same length.
 */
let last = null;

async function readPdf(bytes, filename, revision) {
  const { read } = await pdfReader();
  const key = `${filename}:${bytes.length}:${revision ?? ''}`;
  if (last?.key !== key) last = { key, reading: read(bytes) };
  return last.reading;
}

self.onmessage = async (event) => {
  const { id, op, payload } = event.data;
  try {
    const meta = await boot();
    switch (op) {
      case 'boot':
        reply(id, meta);
        break;

      case 'lint': {
        const { bytes, filename, configToml, currentYear, lookups, provenance } = payload;
        // A PDF is read by the other module first; the fetch of that module is awaited
        // before the clock starts, because downloading it is not checking the document.
        const isPdf = /\.pdf$/i.test(filename);
        if (isPdf) await pdfReader();
        const t0 = performance.now();
        // `lookups` is whatever CourtListener has already answered for this document,
        // carried back rather than digested so that a re-lint keeps it without asking
        // again. Empty on every lint but the one after a verification.
        const carried = JSON.stringify(lookups ?? []);
        // Where the document came from, when the page fetched it rather than read a
        // dropped file. Empty for a file, and the report then carries no provenance.
        const from = provenance ? JSON.stringify(provenance) : '';
        const json = isPdf
          ? lint_document_from(await readPdf(bytes, filename, provenance?.revision), filename, configToml, currentYear, carried, from)
          : lint_from(bytes, filename, configToml, currentYear, carried, from);
        const report = JSON.parse(json);
        report.elapsedMs = performance.now() - t0;
        reply(id, report);
        break;
      }

      // Rebuild the file with the citations the writer chose. Not a lint: it reads the
      // document, maps each edit back onto the bytes it came from, and splices. Only the
      // formats that kept their source can answer — a .docx and a PDF refuse.
      case 'rewrite': {
        const { bytes, filename, edits } = payload;
        reply(id, { text: rewrite(bytes, filename, JSON.stringify(edits)) });
        break;
      }

      // What a CourtListener lookup would send. The module has no socket and cannot
      // get one — recite's HTTP client is compiled out of this build — so the page
      // carries the bytes to the relay and back, and both ends of that are decided
      // here by the same code the command-line tool runs. The answers come back in
      // through `lint`, because what they produce is findings.
      case 'lookupPlan':
        reply(id, JSON.parse(lookup_plan(JSON.stringify(payload.keys))));
        break;

      // The full citation for every opinion those answers found, written the way the
      // reader's manual writes one. Asked for separately from the lint, and only when
      // somebody opens the panel: it is a presentation of the database's answer rather
      // than a finding about the document, and a re-lint on every settings change
      // should not pay for it. The configuration goes over because the tables decide
      // the reporter's spelling and whether its court is implied — and because passing
      // the same key the lint just used means the compiled configuration is reused
      // rather than rebuilt.
      case 'lookupCites': {
        const { configToml, currentYear, lookups } = payload;
        reply(id, JSON.parse(lookup_cites(configToml, currentYear, JSON.stringify(lookups ?? []))));
        break;
      }

      // One step of the Google Drive / Microsoft 365 protocol: which link is which
      // document, what to ask for, what an answer means, where a token may go. The page
      // has the `fetch` and the tokens; the deciding is Rust's, shared with the command
      // line, and this is where the page reaches it.
      case 'connect':
        reply(id, JSON.parse(connect(payload.op, JSON.stringify(payload.args ?? {}))));
        break;

      // Building the reporter alternation costs an order of magnitude more than
      // scanning a short document, and the linter keeps the last one it compiled. Doing
      // it against an empty document while the visitor is still choosing a file means
      // the first real report is the document's own cost and not the regex engine's.
      case 'warm':
        lint(new Uint8Array(), 'warm.txt', payload.configToml, payload.currentYear, '');
        reply(id, { ok: true });
        break;

      // The page has closed the document. The reading held above is the whole text of
      // somebody's brief, and there is no reason to keep it once they have finished
      // with it — the promise this page makes is about where a document goes, but not
      // holding on to one after it is closed is the same promise kept properly.
      case 'forget':
        last = null;
        reply(id, { ok: true });
        break;

      default:
        throw new Error(`unknown op ${op}`);
    }
  } catch (err) {
    self.postMessage({ id, error: String(err?.message ?? err) });
  }
};

function reply(id, result) {
  self.postMessage({ id, result });
}
