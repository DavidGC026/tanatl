// A manual cloud sync sends the token of what the user confirmed, never a
// bare "yes". When the backend finds new deletions or replacements after the
// dry run, or cannot simulate a run that did not finish, the user is asked
// again with what changed, and declining stops without running anything.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

class FakeNode {
  constructor(tag) { this.tag = tag; this.children = []; this.dataset = {}; this.attributes = {}; this.textContent = ''; }
  append(...nodes) { this.children.push(...nodes); }
  setAttribute(name, value) { this.attributes[name] = String(value); }
  addEventListener() {}
  set innerHTML(_) {}
  *walk() { yield this; for (const child of this.children) if (child instanceof FakeNode) yield* child.walk(); }
}

const calls = [], asked = [], errors = [];
let answers = [], runs = [], preview;
const pair = { id: 'par', local: '/datos/pc', account: 'Prueba', remote: 'datos', provider: 'webdav', lastSuccess: 1, lastAttempt: 1, automatic: false };
const context = vm.createContext({
  ControlCenter:{redraw(){}},
  console,
  document: { createElement: tag => new FakeNode(tag), querySelector: () => null, getElementById: () => ({ open: false }) },
  panes: [], tabOfPane: () => null, NetworkView: { root: 'red:', paint() {} }, navPane() {},
  DvgIcons: { folder: () => '' },
  setTimeout: () => 0, clearTimeout() {},
  showAppError: e => errors.push(e.message || String(e)),
  uiConfirm: async (text, options) => { asked.push({ text, ...options }); return answers.shift(); },
  api: {
    cloudPairs: async () => ({ ok: 1, enabled: true, pairs: [pair] }),
    cloudPreview: async id => { calls.push(['preview', id]); return preview; },
    cloudRun: async (...args) => { calls.push(['run', ...args]); return runs.shift(); },
  },
});
vm.runInContext(readFileSync(new URL('../frontend/cloud-sync.js', import.meta.url), 'utf8') + '\nglobalThis.CloudSync=CloudSync;', context);
const { CloudSync } = context;
await CloudSync.refresh();

async function syncNow() {
  const wrap = new FakeNode('div');
  CloudSync.render(wrap, null);
  const button = [...wrap.walk()].find(n => n.tag === 'button' && n.textContent === 'Sincronizar ahora');
  assert.ok(button, 'sync button rendered');
  await button.onclick();
}
const plan = (fields = {}) => ({ localDeleted: 0, localReplaced: 0, remoteDeleted: 0, remoteReplaced: 0, massive: false, truncated: false,
  files: { localDeleted: [], localReplaced: [], remoteDeleted: [], remoteReplaced: [] }, ...fields });
const reset = () => { calls.length = 0; asked.length = 0; errors.length = 0; };

// The confirmed dry run travels as its token.
reset();
preview = { ok: 1, token: 'primera', plan: plan({ localDeleted: 1, files: { localDeleted: ['a.txt'], localReplaced: [], remoteDeleted: [], remoteReplaced: [] } }) };
answers = [true];
runs = [{ ok: 1, backup: null }];
await syncNow();
assert.deepEqual(calls, [['preview', 'par'], ['run', 'par', false, 'primera']]);
assert.match(asked[0].text, /a\.txt/);

// The folders changed after the dry run: the new plan is shown with the
// reason, and the run continues only with the new token.
reset();
answers = [true, true];
runs = [
  { ok: 1, planChanged: true, token: 'segunda', reason: 'Las carpetas cambiaron desde la simulación. Revisa los cambios antes de sincronizar.',
    plan: plan({ localDeleted: 2, files: { localDeleted: ['a.txt', 'b.txt'], localReplaced: [], remoteDeleted: [], remoteReplaced: [] } }) },
  { ok: 1, backup: 'copias/x' },
];
await syncNow();
assert.deepEqual(calls.slice(1), [['run', 'par', false, 'primera'], ['run', 'par', false, 'segunda']]);
assert.match(asked[1].text, /^Las carpetas cambiaron/);
assert.match(asked[1].text, /b\.txt/);
assert.deepEqual(errors, []);

// Declining the new plan runs nothing else.
reset();
answers = [true, false];
runs = [{ ok: 1, planChanged: true, token: 'tercera', reason: 'Las carpetas cambiaron.', plan: plan({ remoteReplaced: 1, files: { localDeleted: [], localReplaced: [], remoteDeleted: [], remoteReplaced: ['c.txt'] } }) }];
await syncNow();
assert.equal(calls.filter(c => c[0] === 'run').length, 1);

// A run that did not finish cannot be simulated: the user is told so and
// confirms resuming it, without any plan.
reset();
preview = { ok: 1, token: 'reanudar', plan: null, unverified: true };
answers = [true];
runs = [{ ok: 1, backup: null }];
await syncNow();
assert.equal(asked[0].title, 'Reanudar sincronización');
assert.match(asked[0].text, /no terminó/);
assert.match(asked[0].text, /papelera y del historial de versiones/);
assert.deepEqual(calls.at(-1), ['run', 'par', false, 'reanudar']);

// Folders that keep changing stop after a few rounds, with an explanation.
reset();
preview = { ok: 1, token: 't0', plan: plan() };
answers = [true, true, true];
const changing = n => ({ ok: 1, planChanged: true, token: 't' + n, reason: 'Cambiaron.', plan: plan({ localReplaced: 1, files: { localDeleted: [], localReplaced: ['f' + n], remoteDeleted: [], remoteReplaced: [] } }) });
runs = [changing(1), changing(2), changing(3)];
await syncNow();
assert.equal(calls.filter(c => c[0] === 'run').length, 3);
assert.match(errors.at(-1), /siguen cambiando/);

console.log('Sincronización en la nube: confirmación por token, reconfirmación de planes cambiados, reanudación sin simulación y rechazo verificados.');
