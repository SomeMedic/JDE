const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const source = readFileSync(join(__dirname, 'setup.js'), 'utf8');

function studio(language, tools) {
  const events = {};
  const messages = [];
  const sandbox = vm.createContext({
    ...require('./assets.json'),
    initial: { language, tools, theme: 0, zoom: 14, minimap: false, reduced: true },
    acquireVsCodeApi: () => ({ postMessage: payload => messages.push(JSON.parse(JSON.stringify(payload))) }),
    window: { addEventListener: (key, fn) => { events[key] = fn; } },
    matchMedia: () => ({ matches: true, addEventListener() {} }),
    document: {
      addEventListener() {},
      querySelector: () => null,
      getElementById: () => ({}),
      fonts: { load: () => new Promise(() => {}) },
    },
  });
  const run = script => vm.runInContext(script, sandbox);
  run(source);
  run('draw = () => {}; running = true;');
  return { run, events, messages };
}

test('disabled extensions and asynchronously loaded modules require a separate review in both languages', () => {
  for (const language of [0, 1]) {
    const { run, events, messages } = studio(language, { extensions: ['disabled', 'ready', 'restart'], modules: [] });
    const state = language ? 'Disabled' : 'Выключено';
    assert.ok(run('extensionRows()').includes(state));
    assert.ok(run('extensionRows()').includes(language ? 'Enabled' : 'Включено'));
    assert.ok(run('extensionRows()').includes(language ? 'Restart required' : 'После перезапуска'));
    assert.ok(run('modules()').includes(language ? 'API requests' : 'Запросы к API'));
    events.message({ data: { moduleStates: ['disabled', ...Array(8).fill('pending')] } });
    assert.ok(run('modules()').includes(state));
    assert.equal(run('ex.size + mods.size'), 0);
    run("run('ex0'); run('mod0')");
    assert.ok(run('summary()').includes(language ? 'ask before' : 'спросит разрешение'));
    assert.deepEqual(messages, []);
    run("step=4; run('next'); run('next')");
    assert.deepEqual(messages, [{ action: 'apply', language, theme: 0, zoom: 14, minimap: false, extensions: [0], modules: [0] }]);
  }
});

test('missing statuses retain publishers and do not imply a permission request', () => {
  const { run, messages } = studio(1, {});
  assert.match(run('extensionRows()'), /<small>Microsoft<\/small>/);
  assert.match(run('modules()'), /<small>SQL<\/small>/);
  assert.equal(run('selectedDisabled()'), false);
  run("run('ex0'); run('skip')");
  assert.deepEqual(messages, [{ action: 'skip' }]);
});
