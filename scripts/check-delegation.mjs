// Delegated actions must behave like the inline handlers they replace:
// innermost element first, stopPropagation ends the walk and silences the
// container's later listeners, `return false` cancels the default action,
// disabled controls stay inert, and data attributes never become code.
// The shipped pages must not reintroduce inline handlers, and the CSP must
// keep forbidding them (`script-src-attr 'none'`).
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import vm from 'node:vm';

const read = name => readFileSync(new URL(`../${name}`, import.meta.url), 'utf8');

class Node {
  constructor(attrs = {}, parent = null) {
    this.attrs = attrs; this.parentElement = parent; this.listeners = new Map(); this.disabled = false;
    this.dataset = Object.fromEntries(Object.entries(attrs).filter(([k]) => k.startsWith('data-') && !k.startsWith('data-on-'))
      .map(([k, v]) => [k.slice(5).replace(/-([a-z])/g, (_, c) => c.toUpperCase()), v]));
  }
  getAttribute(name) { return this.attrs[name] ?? null; }
  matches(selector) { assert.equal(selector, ':disabled'); return this.disabled; }
  closest(selector) {
    const attr = selector.slice(1, -1);
    for (let node = this; node; node = node.parentElement) if (attr in node.attrs) return node;
    return null;
  }
  contains(other) { for (let node = other; node; node = node.parentElement) if (node === this) return true; return false; }
  addEventListener(type, fn) { if (!this.listeners.has(type)) this.listeners.set(type, []); this.listeners.get(type).push(fn); }
}

const document = new Node();
const errors = [];
const context = vm.createContext({ document, console, showAppError: e => errors.push(e) });
vm.runInContext(`class Element {}; globalThis.Element = Element;`, context);
for (const name of ['frontend/escape.js', 'frontend/delegation.js']) vm.runInContext(read(name), context);
// Fake nodes count as elements for the dispatcher.
Object.setPrototypeOf(Node.prototype, context.Element.prototype);
vm.runInContext('globalThis.Delegation = Delegation;', context);
const { Delegation, escAttr } = context;

// Fire an event the way the browser would: listeners of each node from the target up.
function fire(type, target) {
  const event = { type, target, cancelBubble: false, immediate: false, defaultPrevented: false,
    preventDefault() { this.defaultPrevented = true; },
    stopPropagation() { this.cancelBubble = true; }, stopImmediatePropagation() { this.cancelBubble = true; this.immediate = true; } };
  for (let node = target; node; node = node.parentElement === null && node !== document ? document : node.parentElement) {
    for (const fn of node.listeners.get(type) || []) { fn(event); if (event.immediate) return event; }
    if (event.cancelBubble || node === document) break;
  }
  return event;
}

const calls = [];
Delegation.register({
  row: (e, n) => calls.push(['row', n.dataset.path]),
  remove: (e, n) => { e.stopPropagation(); calls.push(['remove', Number(n.dataset.index)]); },
  failing: () => Promise.reject(new Error('rechazada')),
  cancel: () => false,
  typed: (e, n) => calls.push([e.type, n.dataset.field]),
});
assert.throws(() => Delegation.register({ row() {} }), /duplicada/);
assert.ok(Delegation.has('row') && !Delegation.has('missing'));
for (const type of ['click', 'dblclick', 'contextmenu', 'auxclick', 'change', 'input', 'keydown', 'dragstart', 'dragover', 'dragleave', 'drop'])
  assert.ok(Delegation.types.includes(type), `${type} is delegated`);

// A hostile name travels as data and reaches the action unchanged.
const hostile = `');globalThis.injected=1;//"><img src=x onerror=alert(1)>\n `;
const decode = text => text.replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&#13;/g, '\r').replace(/&#10;/g, '\n').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
assert.equal(decode(escAttr(hostile)), hostile);
const pane = new Node({}, document);
const later = [];
Delegation.attach(pane);
pane.addEventListener('click', () => later.push('pane'));
const row = new Node({ 'data-on-click': 'row', 'data-path': decode(escAttr(hostile)) }, pane);
const button = new Node({ 'data-on-click': 'remove', 'data-index': '3' }, row);
const label = new Node({}, row);

fire('click', label);
assert.deepEqual(calls, [['row', hostile]], 'The innermost action receives the exact name');
assert.equal(context.injected, undefined, 'A name never executes');
assert.deepEqual(later, ['pane'], "The container's own listeners still run after the action");

calls.length = 0; later.length = 0;
fire('click', button);
assert.deepEqual(calls, [['remove', 3]], 'stopPropagation keeps the parent action from running');
assert.deepEqual(later, [], "…and silences the container's later listeners, as inline handlers did");

// Outside any attached container, the document dispatches; each event runs once.
calls.length = 0;
const sidebar = new Node({ 'data-on-click': 'row', 'data-path': '/datos' }, null);
fire('click', sidebar);
assert.deepEqual(calls, [['row', '/datos']]);

// `return false` cancels the default action; other values do not.
assert.equal(fire('click', new Node({ 'data-on-click': 'cancel' }, null)).defaultPrevented, true);
assert.equal(fire('click', new Node({ 'data-on-click': 'row' }, null)).defaultPrevented, false);

// A disabled control never runs its action; its enabled ancestor still does.
calls.length = 0;
const toolbar = new Node({ 'data-on-click': 'row', 'data-path': '/barra' }, null);
const disabled = new Node({ 'data-on-click': 'remove', 'data-index': '1' }, toolbar);
disabled.disabled = true;
fire('click', new Node({}, disabled));
assert.deepEqual(calls, [['row', '/barra']]);

// Form and keyboard events use their own attribute.
calls.length = 0;
const field = new Node({ 'data-on-input': 'typed', 'data-on-change': 'typed', 'data-on-keydown': 'typed', 'data-field': 'host' }, null);
for (const type of ['input', 'change', 'keydown']) fire(type, field);
fire('click', field);
assert.deepEqual(calls, [['input', 'host'], ['change', 'host'], ['keydown', 'host']]);

const broken = new Node({ 'data-on-click': 'failing' }, pane);
fire('click', broken);
await new Promise(resolve => setImmediate(resolve));
assert.equal(errors.length, 1, 'Rejected actions are reported, not lost');

// Shipped files: no inline handler, no string evaluated as code.
const shipped = [];
(function walk(dir) {
  for (const entry of readdirSync(new URL(`../${dir}`, import.meta.url), { withFileTypes: true })) {
    const name = `${dir}/${entry.name}`;
    if (entry.isDirectory()) walk(name);
    else if (/\.(html|js|svg)$/.test(entry.name)) shipped.push(name);
  }
})('frontend');
const forbidden = [
  [/(?<![\w$.\-])on[a-z]+\s*=\s*["'`]/, 'inline event handler attribute'],
  [/<[a-zA-Z][^<>]*\son[a-z]+\s*=/, 'inline event handler attribute'],
  [/setAttribute(?:NS)?\(\s*(?:[^,()]*,\s*)?["'`]on/i, 'event handler set as an attribute'],
  [/\beval\s*\(|\bnew\s+Function\s*\(|\bFunction\s*\(\s*["'`]/, 'string evaluated as code'],
  [/\bset(?:Timeout|Interval)\s*\(\s*["'`]/, 'timer with a string body'],
  [/javascript:/i, 'javascript: URL'],
];
for (const name of shipped) {
  const lines = read(name).split('\n');
  lines.forEach((line, index) => {
    for (const [pattern, what] of forbidden)
      assert.doesNotMatch(line, pattern, `${name}:${index + 1}: ${what}. Use data-on-* actions (delegation.js) or addEventListener.`);
  });
}

// Every action named in a page exists, for an event the dispatcher listens to.
for (const page of ['frontend/explorer.html', 'frontend/photos.html']) {
  const html = read(page);
  const scripts = [...html.matchAll(/<script src="([^"]+)"><\/script>/g)].map(m => read(`frontend/${m[1]}`));
  // Comment lines document the syntax; only code names actions.
  const sources = [html, ...scripts].join('\n').split('\n').filter(line => !/^\s*\/\//.test(line)).join('\n');
  const registered = new Set();
  for (const block of sources.matchAll(/Delegation\.register\(\{([\s\S]*?)\n\s*\}\);/g))
    for (const key of block[1].matchAll(/^\s*([A-Za-z_$][\w$]*)\s*:/gm)) registered.add(key[1]);
  assert.doesNotMatch(sources, /data-on-[a-z]+="\$\{/, `${page}: action names must be literal`);
  const used = [...sources.matchAll(/data-on-([a-z]+)="([^"]*)"/g)];
  assert.ok(used.length > 20, `${page}: delegated actions found`);
  for (const [, type, action] of used) {
    assert.ok(context.Delegation.types.includes(type), `${page}: data-on-${type} is not dispatched`);
    assert.ok(registered.has(action), `${page}: action ${action} is not registered`);
  }
}

// Menu entries name an action of menuActions (data-menu-action); every name
// used by menuItem must exist there, and arguments travel only as data.
{
  const html = read('frontend/explorer.html');
  const table = html.match(/const menuActions=\{([\s\S]*?)\n\};/);
  assert.ok(table, 'explorer.html: menuActions table found');
  const known = new Set([...table[1].matchAll(/^\s*([A-Za-z_$][\w$]*)\s*:/gm)].map(m => m[1]));
  const used = [...html.matchAll(/menuItem\((?:[^()'`]|'[^']*'|\([^()]*\))*?,\s*(['"`])([^'"`]*)\1/g)].map(m => m[2]);
  assert.ok(used.length > 40, `explorer.html: menu actions found (${used.length})`);
  for (const name of used) {
    assert.ok(name === '' || /^[A-Za-z]+$/.test(name), `explorer.html: menu action ${name} must be a literal name`);
    assert.ok(name === '' || known.has(name), `explorer.html: menu action ${name} is not in menuActions`);
  }
  assert.doesNotMatch(html, /menuItem\([^\n]*`[^`\n]*\(\s*'\$\{/, 'explorer.html: menu actions must not build code from data');
}

// The CSP forbids inline handlers and keeps every other directive as strict.
const csp = JSON.parse(read('src-tauri/tauri.conf.json')).app.security.csp;
const directives = Object.fromEntries(csp.split(';').map(part => part.trim()).filter(Boolean)
  .map(part => { const [name, ...values] = part.split(/\s+/); return [name, values.join(' ')]; }));
assert.deepEqual(directives, {
  'default-src': "'self'",
  'connect-src': 'ipc: http://ipc.localhost',
  'script-src': "'self'",
  'script-src-attr': "'none'",
  'style-src': "'self'",
  'style-src-attr': "'unsafe-inline'",
  'img-src': "'self' data: blob:",
  'media-src': 'http://127.0.0.1:*',
  'object-src': "'none'",
  'base-uri': "'none'",
  'frame-src': "'none'",
  'form-action': "'none'",
}, 'CSP changed: inline handlers must stay forbidden and no directive may be relaxed');
for (const page of ['frontend/explorer.html', 'frontend/photos.html'])
  assert.doesNotMatch(read(page), /http-equiv=["']?Content-Security-Policy/i, `${page}: the CSP lives in tauri.conf.json`);

console.log('Delegación verificada: orden, stopPropagation, return false, controles deshabilitados, acciones registradas, sin manejadores en línea y CSP con script-src-attr \'none\'.');
