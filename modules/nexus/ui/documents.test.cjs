'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { bsonType, display, columnNames, csv, checkSort, pageRange } = require('./documents.js');

test('inspectors show exact BSON values without losing type or precision', () => {
  const values = [
    [{ $numberInt: '143' }, 'Int32', '143'],
    [{ $numberLong: '9223372036854775807' }, 'Int64', '9223372036854775807'],
    [{ $numberLong: '-9223372036854775808' }, 'Int64', '-9223372036854775808'],
    [{ $numberDecimal: '42.0000000000000000000008' }, 'Decimal128', '42.0000000000000000000008'],
    [{ $numberDouble: '-0.0' }, 'Double', '-0.0'],
    [{ $date: { $numberLong: '0' } }, 'Date', '1970-01-01T00:00:00.000Z'],
    [{ $oid: '507f1f77bcf86cd799439011' }, 'ObjectId', '507f1f77bcf86cd799439011'],
    [false, 'Boolean', 'false'], [null, 'Null', 'null'], [undefined, 'Missing', '—']
  ];
  for (const [value, type, text] of values) {
    const original = JSON.stringify(value);
    assert.equal(bsonType(value), type);
    assert.equal(display(value, 'ru-RU'), text);
    assert.equal(JSON.stringify(value), original);
  }
  assert.equal(display({ $date: { $numberLong: '9223372036854775807' } },'en'),
    '{"$date":{"$numberLong":"9223372036854775807"}}');
  assert.equal(bsonType({ $date: '2026', extra: 2 }), 'Object');
  assert.equal(bsonType({ __proto__: null, toString: 'not a method' }), 'Object');
  assert.equal(display({ title: '<script>', content: {} }, 'en', true), '{2}');
  assert.equal(display([{},1], 'en', true), '[2]');
});

test('column union spans heterogeneous documents without modifying the original BSON', () => {
  const rows = [
    JSON.parse('{"_id":1,"n":{"$numberInt":"8"},"nested":[1,2],"__proto__":"input"}'),
    { _id: 2, n: '10', title: 'second record', matched: true }
  ];
  const original = JSON.stringify(rows);
  assert.deepEqual(columnNames(rows), ['n','__proto__','title','matched','nested','_id']);
  assert.equal(JSON.stringify(rows),original);
  assert.deepEqual(columnNames([]),[]);
});

test('CSV escapes user fields, formulas, and embedded quotes without inventing inherited fields', () => {
  const record = JSON.parse('{"=field":"  +SUM(1)","value":"hello\\nworld\\"","city":"@run","sum":{"$numberInt":"-1"}}');
  assert.equal(csv([record],['=field','value','city','sum','toString','__proto__']),
    '"\'=field","value","city","sum","toString","__proto__"\r\n"\'  +SUM(1)","hello\nworld""","\'@run","-1","",""');
  for (const prefix of ['=','-','+','@','\t','\r','\n','＝','＠']) {
    assert.ok(csv([{k:prefix+'cmd'}],['k']).includes('\r\n"\''+prefix+'cmd"'));
  }
});

test('sort and index editors distinguish directions, typed index modes and empty definitions', () => {
  assert.ok(checkSort({ 'customer.id': 1, total: -1 }));
  assert.ok(checkSort({}));
  assert.equal(checkSort({},true),false);
  for (const value of [null,[],{ '':-1 },{ $where:1 },{ a:'-1' },{ key:0 },{key:2}]) {
    assert.equal(checkSort(value),false);
  }
  for (const type of ['hashed','2dsphere','text']) {
    assert.equal(checkSort({ key:type }),false);
    assert.ok(checkSort({ key:type },true));
    assert.equal(checkSort({ key:type },true,true),false);
  }
});

test('large-result pager bounds document and button counts without enumerating all pages', () => {
  assert.deepEqual(pageRange(0,16,0),{ index:0, last:0, start:0, end:0, buttons:[0] });
  assert.deepEqual(pageRange(200,16,3216),{ index:200, last:200, start:3201, end:3216, buttons:[0,198,199,200] });
  assert.equal(pageRange(200,16,15).index,0);
  assert.deepEqual(pageRange(8,16,1000000000).buttons,[0,7,8,9,62499999]);
  for (const limit of [1,5,16,100]) {
    for (const total of [1,2,16,17,100,3216]) {
      const result = pageRange(99999,limit,total);
      assert.ok(result.buttons.length <= 5 && result.buttons.includes(result.index));
      assert.ok(result.start <= total && result.end === total);
    }
  }
});
