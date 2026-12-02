/**
 * Just enough DOM for the interface modules to run under `node --test`.
 *
 * The walkthrough's state machine is where its bugs were — a pick recorded as a
 * decision, a decision that overwrote the picks, a field with no way to commit what you
 * typed — and every one of them is reachable only by building the card and pressing
 * something on it. Testing that against the real `el()` means a `document`, and the
 * subset it uses is small enough to write out: elements, text, attributes, listeners,
 * and a `style` object that records what was assigned to it.
 *
 * Deliberately not a browser. It does not lay anything out, it does not bubble events,
 * and `click` invokes the listeners on one node. Anything needing more than that belongs
 * in a browser rather than in a stub that pretends to be one.
 */

class Node {
  constructor(tag) {
    this.tagName = tag.toUpperCase();
    this.children = [];
    this.attributes = new Map();
    this.listeners = new Map();
    this.style = {};
    // `el()` writes `data-` attributes through this rather than through `setAttribute`,
    // and the panel uses one to carry the document type down to the stylesheet. An
    // absent `dataset` is not a missing feature here, it is a TypeError.
    this.dataset = {};
    this.className = '';
    this.hidden = false;
    this.disabled = false;
    this.value = '';
    this._text = null;
  }

  get textContent() {
    if (this._text !== null) return this._text;
    return this.children.map((c) => c.textContent).join('');
  }

  set textContent(value) {
    this._text = String(value);
    this.children = [];
  }

  setAttribute(name, value) {
    this.attributes.set(name, String(value));
    if (name === 'disabled') this.disabled = true;
    if (name === 'hidden') this.hidden = true;
    if (name === 'value') this.value = String(value);
  }

  getAttribute(name) {
    return this.attributes.has(name) ? this.attributes.get(name) : null;
  }

  addEventListener(type, fn) {
    if (!this.listeners.has(type)) this.listeners.set(type, []);
    this.listeners.get(type).push(fn);
  }

  appendChild(child) {
    this.children.push(child);
    if (this._text !== null) this._text = null;
    return child;
  }

  /**
   * The *native* `Element.append`, which is not `dom.js`'s helper of the same name.
   *
   * The difference is the whole reason this is written out: the native one stringifies
   * whatever it is given, so a `null` child — which is how every conditional section in
   * this codebase is written — lands on the page as the four characters `null`. The
   * helper in `dom.js` drops it, which is why `el()` can take conditionals directly and
   * a bare `node.append(…)` cannot. A stub that quietly dropped nulls would make the
   * two look identical and let that bug through, as it did once.
   *
   * Measured in a browser rather than assumed: `d.append(null, undefined, false, 'x')`
   * gives four children and the text `nullundefinedfalsex`. Nothing is skipped.
   */
  append(...children) {
    for (const child of children) {
      this.appendChild(child instanceof Node || child instanceof Text ? child : new Text(child));
    }
  }

  prepend(...children) {
    const before = this.children;
    this.children = [];
    this.append(...children);
    this.children.push(...before);
  }

  // What the picker reaches for and a stub has no use for: focus and selection, scrolling,
  // and matching against selectors it never needs to answer.
  focus() {}
  select() {}
  scrollIntoView() {}
  closest() { return null; }
  querySelectorAll() { return []; }

  get classList() {
    const names = () => this.className.split(/\s+/).filter(Boolean);
    return {
      add: (...c) => { this.className = [...new Set([...names(), ...c])].join(' '); },
      remove: (...c) => { this.className = names().filter((n) => !c.includes(n)).join(' '); },
      toggle: (c, on = !names().includes(c)) => {
        this.className = (on ? [...new Set([...names(), c])] : names().filter((n) => n !== c)).join(' ');
        return on;
      },
      contains: (c) => names().includes(c),
    };
  }

  replaceChildren(...children) {
    this.children = [];
    this._text = null;
    this.append(...children);
  }

  dispatch(type, event = {}) {
    for (const fn of this.listeners.get(type) ?? []) fn({ preventDefault() {}, ...event });
  }
}

class Text {
  constructor(value) { this.data = String(value); this.children = []; }
  get textContent() { return this.data; }
}

/** Every element under `node`, itself included, in document order. */
export function descendants(node) {
  const out = [];
  const visit = (n) => {
    if (n instanceof Node) out.push(n);
    for (const child of n.children ?? []) visit(child);
  };
  visit(node);
  return out;
}

/**
 * The control under `node` whose text is exactly `text`.
 *
 * Buttons and inputs only. A `<div>` holding one button has the same `textContent` as
 * the button and comes first in document order, so matching any element at all finds
 * the box rather than the thing inside it — and a box is never disabled, which makes an
 * assertion about a disabled button quietly pass.
 */
export function byText(node, text) {
  return descendants(node)
    .find((n) => /^(BUTTON|INPUT|A)$/.test(n.tagName) && n.textContent === text) ?? null;
}

/** The first element under `node` whose text contains `text`. */
export function containing(node, text) {
  return descendants(node).find((n) => n.textContent.includes(text)) ?? null;
}

export function click(node) {
  if (!node) throw new Error('nothing to click');
  if (node.disabled) throw new Error(`that control is disabled: ${node.textContent}`);
  node.dispatch('click');
}

export function type(field, value) {
  field.value = value;
  field.dispatch('input');
}

/** Install the stub as the global `document`, and hand back a detached root. */
export function install() {
  globalThis.document = {
    createElement: (tag) => new Node(tag),
    createElementNS: (_ns, tag) => new Node(tag),
    createTextNode: (value) => new Text(value),
    querySelector: () => null,
  };
  return new Node('section');
}

/**
 * A `<dialog>`: `showModal` opens it, and `close` fires `close` only when it was open,
 * which is the one behaviour of the real element the picker depends on.
 */
export function dialog() {
  const d = new Node('dialog');
  d.open = false;
  d.showModal = () => { d.open = true; };
  d.close = () => {
    if (!d.open) return;
    d.open = false;
    d.dispatch('close');
  };
  return d;
}
