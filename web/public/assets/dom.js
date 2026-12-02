/**
 * Enough DOM helper to build the interface without a framework — and without
 * `innerHTML`, because most of what is rendered here is somebody's brief.
 */

/** `el('p', {class: 'lede'}, 'text', el('b', {}, 'bold'))` */
export function el(tag, props, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props ?? {})) {
    if (value === null || value === undefined || value === false) continue;
    if (key === 'class') node.className = value;
    else if (key === 'text') node.textContent = value;
    else if (key === 'dataset') Object.assign(node.dataset, value);
    else if (key.startsWith('on')) node.addEventListener(key.slice(2), value);
    else if (value === true) node.setAttribute(key, '');
    else node.setAttribute(key, value);
  }
  append(node, children);
  return node;
}

export function append(parent, children) {
  for (const child of children.flat(Infinity)) {
    if (child === null || child === undefined || child === false) continue;
    parent.appendChild(typeof child === 'string' ? document.createTextNode(child) : child);
  }
  return parent;
}

export function clear(node) {
  node.replaceChildren();
  return node;
}

export const $ = (selector, root = document) => root.querySelector(selector);
export const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];

/** `noun(3, 'citation')` → "citations"; the plural is given where it is not an `s`. */
export function noun(n, word, words = `${word}s`) {
  return n === 1 ? word : words;
}

/** `plural(3, 'citation')` → "3 citations". */
export function plural(n, word, words) {
  return `${n} ${noun(n, word, words)}`;
}
