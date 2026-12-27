'use strict';
const assert = require('node:assert/strict');
const test = require('node:test');
const vm = require('node:vm');
const {readFileSync} = require('node:fs');
const {packets, decode, checkPaste, validForward, validText, fitDimensions} = require('./terminal.js');

test('PTY transport round-trips arbitrary bytes, including a UTF-8 split between packets', () => {
  const sample = Buffer.concat([Buffer.alloc(16383, 0xff), Buffer.from('Здравствуйте 🚀'), Buffer.alloc(70000)]);
  const chunks = packets(sample);
  assert.ok(chunks.length > 1);
  assert.ok(chunks.every(item => item.length <= 96 * 1024));
  assert.deepEqual(Buffer.concat(chunks.map(decode)), sample);
});

test('multiline paste requires confirmation, embedded terminal controls and oversized input are blocked', () => {
  assert.equal(checkPaste('cd ./пример'), 'paste');
  assert.equal(checkPaste('hello\n'), 'review');
  assert.equal(checkPaste('a\rb'), 'review');
  for (const value of ['cmd\x1b[201~', 'cmd\0', 'x\x9b', 'a'.repeat(96 * 1024 + 1)]) {
    assert.equal(checkPaste(value), 'reject');
  }
  assert.equal(validText('я'.repeat(50), 100), true);
  assert.equal(validText('я'.repeat(51), 100), false);
  assert.equal(validText('a\nb', 2048), false);
});

test('loopback presets allow auto-assign locally, require a positive destination port', () => {
  const preset = {name:'web', host:'::1', localPort:'0', port:'65535'};
  assert.ok(validForward(preset));
  for (const patch of [{host:'ssh://foo'}, {name:' '}, {port:'0'}, {port:'8080.1'}, {localPort:'-1'}, {port:65536}]) {
    assert.equal(validForward({...preset, ...patch}), false);
  }
});

test('fit uses renderer dimensions and never sends zero-sized or oversized PTYs', () => {
  assert.deepEqual(fitDimensions(814, 480, 10, 20), [80,24]);
  assert.deepEqual(fitDimensions(1, 1, 10, 20), [2,1]);
  assert.deepEqual(fitDimensions(20000, 40000, 10, 20), [1024,1024]);
  assert.equal(fitDimensions(0, 480, 10, 20), null);
});

function harness() {
  const calls = [], terminals = [], blocked = [];
  const state = {session:'s1', allow:false};
  class Observer { observe() {} disconnect() {} }
  class FakeTerm {
    constructor(options) {
      this.options = options;
      this.cols = options.cols;
      this.rows = options.rows;
      this.writes = [];
      this.parser = {registerOscHandler:code => blocked.push(code)};
      terminals.push(this);
    }
    open() {}
    onData(fn) { this.input = fn; }
    onBinary(fn) { this.binary = fn; }
    write(bytes) { this.writes.push(Buffer.from(bytes).toString()); }
    dispose() { this.disposed = true; }
  }
  const P = {
    token:() => state.session, id:() => 'tab' + terminals.length,
    t:en => en, host:() => ({user:'dev',host:'demo',port:22}),
    el:() => ({addEventListener(){},remove(){}}),
    view:mode => calls.push({mode}), error:err => { throw err; },
    confirm: async (...prompt) => { calls.push({prompt}); return state.allow; },
    call: async (op,args) => { calls.push({op,args}); }
  };
  const scope = vm.createContext({
    TextEncoder, atob, btoa, clearTimeout, P, Terminal:FakeTerm,
    ResizeObserver:Observer, MutationObserver:Observer,
    document:{}, getComputedStyle:()=>({getPropertyValue:()=>''})
  });
  const source = readFileSync(require.resolve('./terminal.js'),'utf8');
  const terminal = vm.runInContext(source + '\nremoteTerm',scope);
  return {terminal, calls, state, terminals, blocked, P};
}

test('separate shells dispatch to their own session, ignore stale output, and reset atomically', async () => {
  const {terminal, terminals, calls, blocked, state} = harness();
  await terminal.open('/srv/atlas');
  await terminal.open();
  assert.equal(terminal.count(),2);
  assert.equal(calls[0].args.cwd, '/srv/atlas');
  assert.ok(blocked.includes(52));
  const output = {kind:'output', id:'tab1',data:btoa('one')};
  terminal.event({...output,session:'previous'});
  terminal.event({...output,session:'s1'});
  assert.deepEqual(terminals[0].writes,['one']);
  assert.deepEqual(terminals[1].writes,[]);
  await terminals[1].input('ответ');
  assert.equal(calls.at(-1).args.id,'tab2');
  assert.equal(Buffer.from(calls.at(-1).args.data, 'base64').toString(),'ответ');
  state.session='s2';
  await terminals[1].input('never');
  assert.equal(calls.length,3);
  terminal.reset();
  assert.equal(terminal.count(),0);
  assert.ok(terminals.every(t=>t.disposed));
});

test('favorite commands require review on the same host and never run in the active PTY', async () => {
  const {terminal, calls, state, P} = harness();
  await terminal.open();
  const favorite = {name:'status',command:'git status'};
  await terminal.favorite(favorite);
  assert.equal(calls.length,2);
  assert.match(calls[1].prompt[1],/dev@demo:22\n\ngit status/);
  state.allow=true;
  await terminal.favorite(favorite);
  assert.equal(calls.at(-2).op,'shell_open');
  assert.equal(calls.at(-1).args.id,'tab2');
  assert.equal(Buffer.from(calls.at(-1).args.data,'base64').toString(),'git status\r');
  P.confirm = async () => { state.session='other'; return true; };
  await assert.rejects(terminal.favorite(favorite),/ssh_disconnected/);
  assert.equal(terminal.count(),2);
  terminal.reset();
});

test('slow SSH input is bounded and discards queued bytes on a connection change', async () => {
  const {terminal, state, terminals, P} = harness();
  await terminal.open();
  let release, writes = 0;
  P.call = () => {
    writes++;
    return new Promise(resolve => { release = resolve; });
  };
  const input = terminals[0].input;
  const first = input('start');
  await input('a'.repeat(96*1024));
  await input('b'.repeat(96*1024));
  await assert.rejects(input('c'.repeat(96*1024)), /limit_exceeded/);
  state.session = 'next';
  release();
  await first;
  assert.equal(writes, 1);
  terminal.reset();
});
