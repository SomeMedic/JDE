'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {
  rowsOf, valueOf, newDraft, mutation, duration, display, remember, initialState, reviewValues
} = require('./redis.js');

const stored = (type, value) => ({ key: 'cart:42', type, value, ttlMs: 1200, expiresAtMs: 1735689601200 });

test('review compares the effective value and expiry without transport metadata', () => {
  const before=stored('string','old');
  const [a,b]=reviewValues({before,after:{database:'0',collection:'',type:'string',value:''}}, en=>en);
  assert.deepEqual(b,{...a,Value:''});
  assert.deepEqual(Object.keys(b),['Type','Value','Expiration']);
  const [,ttl]=reviewValues({before,after:{ttlMs:1000}},(_,ru)=>ru);
  assert.equal(ttl['Срок действия'],'00:00:01 после записи');
  assert.equal(ttl['Значение'],'old');
  assert.equal(reviewValues({before,after:null},en=>en)[1],null);
});

test('typed Redis values round trip without interpreting data or normalizing untouched text', () => {
  const cases = {
    string: '<button onclick="x">\r\n&amp;\0',
    list: ['first', '', 'first'],
    set: ['2', '1', ''],
    hash: Object.fromEntries([['__proto__', 'text'], ['toString', 'test'], ['ключ', '🚀']]),
    zset: [{ member: '', score: -3.25 }, { member: 'abc', score: 1e-9 }]
  };
  for (const [type, value] of Object.entries(cases)) {
    const before = stored(type, value);
    const { operation, args } = mutation(newDraft(before));
    assert.equal(operation, 'redis_set');
    assert.equal(args.before, before);
    assert.equal(Object.hasOwn(args, 'ttlMs'), false);
    assert.deepEqual(args.value, value);
  }
});

test('editing a hash never mutates the optimistic concurrency snapshot', () => {
  const original = stored('hash', { currency: 'RUB' });
  const draft = newDraft(original);
  draft.rows[0][1] = 'USD';
  const { args } = mutation(draft);
  assert.deepEqual(args.value, { currency: 'USD' });
  assert.deepEqual(args.before, stored('hash', { currency: 'RUB' }));
  draft.key = 'other';
  assert.throws(() => mutation(draft), /invalid_value/);
});

test('TTL-only review preserves the original absolute expiry and omits the value', () => {
  const before = stored('string', 'original');
  const draft = newDraft(before, true);
  assert.throws(() => mutation(draft), /invalid_ttl/);
  draft.amount = '15';
  draft.unit = 60000;
  assert.deepEqual(mutation(draft), {
    operation: 'redis_ttl', args: { key: before.key, before, ttlMs: 900000 }
  });
  draft.expiry = 'persist';
  assert.equal(mutation(draft).args.ttlMs, -1);
  draft.expiry = 'keep';
  assert.throws(() => mutation(draft), /invalid_ttl/);
});

test('creation requires a nonempty bounded UTF-8 key, exact positive TTL or persistence', () => {
  const draft = newDraft(null);
  assert.throws(() => mutation(draft), /invalid_key/);
  draft.key = 'К'.repeat(513);
  assert.throws(() => mutation(draft), /invalid_key/);
  draft.key = 'К'.repeat(512);
  assert.deepEqual(mutation(draft).args, {
    key: draft.key, type: 'string', before: null, value: '', ttlMs: -1
  });
  draft.expiry = 'expire';
  draft.unit = 1;
  for (const amount of ['0', '-1', '1.1', '1e8', '315360000001', '9007199254740992']) {
    draft.amount = amount;
    assert.throws(() => mutation(draft), /invalid_ttl/);
  }
  draft.amount = '315360000000';
  assert.equal(mutation(draft).args.ttlMs, 315360000000);
});

test('no duplicate member collapse or coerced scores; streams are read only', () => {
  for (const type of ['hash', 'set', 'zset']) {
    assert.throws(() => valueOf(type, [['x', '1'], ['x', '2']]), /duplicate_member/);
  }
  for (const score of ['', ' ', 'Infinity', 'NaN', '0x1f', '1e400']) {
    assert.throws(() => valueOf('zset', [['x', score]]), /invalid_score/);
  }
  assert.throws(() => valueOf('list', []), /invalid_value/);
  assert.throws(() => valueOf('list', Array(1025).fill(['x'])), /invalid_value/);
  const stream = [{ id: '10-1', fields: { a: 'value' } }];
  assert.deepEqual(rowsOf('stream', stream), [['10-1', JSON.stringify(stream[0].fields, null, 2)]]);
  assert.throws(() => mutation(newDraft(stored('stream', stream))), /invalid_value/);
});

test('a bounded SCAN history preserves opaque tokens and empty batches', () => {
  const s = initialState();
  remember(s, { keys: [], cursor: '18446744073709551614' }, true);
  assert.equal(s.next, '18446744073709551614');
  assert.deepEqual(s.keys, []);
  remember(s, { keys: ['a', 'a', 'b'], cursor: 'page-2' }, false);
  assert.equal(s.next, 'page-2');
  assert.deepEqual(s.batches, [[], ['a', 'b']]);
  for (let n = 0; n < 20; n++) remember(s, { keys: [String(n)], cursor: '123' }, false);
  assert.equal(s.batches.length, 16);
  assert.equal(s.number, 22);
  assert.equal(s.batch, 15);
  remember(s, { keys: ['next'], cursor: '0' }, true);
  assert.deepEqual(s.batches, [['next']]);
  assert.equal(s.number, 1);
  assert.equal(s.next, '0');
});

test('key names expose control characters; duration is localized and precise below one second', () => {
  assert.equal(display(' My key '), '" My key "');
  assert.equal(display('a\nb'), '"a\\nb"');
  assert.equal(display('\u202eabc'), '"\\u202eabc"');
  const t = (_, ru) => ru;
  assert.equal(duration(-1, t), 'Без срока');
  assert.equal(duration(30, t), '30 мс');
  assert.equal(duration(90061000, t), '1 д 01:01:01');
});
