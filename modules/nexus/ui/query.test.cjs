'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const query = require('./query.js');
const parser = require('./parser.js');

test('query formatting round-trips the shell grammar including unusual collection names and EJSON', () => {
  for (const text of [
    'db.orders.find({score: {$lt: NumberDecimal("3.45")}}, {name: 1}).sort({name:1}).skip(3).limit(17)',
    'db.getCollection("qa.orders").countDocuments({sku: "ABC"})',
    'db.getCollection("getCollection").aggregate([{$match:{a:NumberLong("9223372036854775807")}}])',
    'db.orders.aggregate([{$match: {status:"paid"}}, {$group: {_id:"$city",total:{$sum:"$total"}}}])'
  ]) {
    const read = parser.parse(text);
    assert.deepEqual(parser.parse(query.formatted(read)), read);
  }
  assert.throws(() => query.formatted({operation:'delete', args:{}}), /unsupported_query/);
});

test('paging respects the original skip and limit without changing subsequent query source', () => {
  const request = parser.parse('db.orders.find({}).skip(3).limit(17)');
  const first = query.pageArgs(request, 0, 16);
  const next = query.pageArgs(request, 16, 16);
  assert.deepEqual([first.skip, first.limit, next.skip, next.limit],[3,16,19,1]);
  assert.equal(query.nextPage(request,0,{rows:Array(16),more:true}),true);
  assert.equal(query.nextPage(request,16,{rows:[{}],more:true}),false);
  assert.equal(query.nextPage(request,0,{rows:[],more:true}),false);
  assert.equal(request.args.skip,3);
  assert.throws(() => query.pageArgs(request,17,16), /invalid_query/);
  const count = parser.parse('db.orders.countDocuments({})');
  assert.deepEqual(query.pageArgs(count,0,16),{collection:'orders',filter:{}});
});

test('query data retains precision and identifies number/date/oid fields in canonical Extended JSON', () => {
  assert.equal(query.display({$numberLong:'9223372036854775807'}),'9223372036854775807');
  assert.equal(query.display({$date:{$numberLong:'0'}}),'1970-01-01T00:00:00.000Z');
  assert.equal(query.display({$oid:'0123456789abcdef01234567'}),'0123456789abcdef01234567');
  assert.equal(query.display({$oid:'id',other:'key'}),'{"$oid":"id","other":"key"}');
  assert.equal(query.number({$numberDecimal:'124.12'}),124.12);
  assert.equal(query.number({$numberDouble:'NaN'}),null);
  assert.equal(query.number('01'),null);
  assert.equal(query.number(null),null);
  assert.deepEqual(query.columns([{_id:1,c:4},{v:1,c:5}]),['_id','c','v']);
});

test('chart handles signed totals, zeroes and extreme values without invalid CSS', () => {
  assert.deepEqual(query.chartScale([-10,0,10]),{
    zero:50, bars:[{left:0,width:50},{left:50,width:0},{left:50,width:50}]
  });
  assert.equal(query.chartScale([0]).bars[0].width,0);
  assert.equal(query.chartScale([-Number.MAX_VALUE, Number.MAX_VALUE]).bars[1].width,50);
});

test('visual forms preserve all representable match, group and sort values', () => {
  const stages = parser.value('[' +
    '{$match:{status:"paid", total:{$gte:5000}, flag:{$exists:true},locale:{$in:["ru","en"]}}},' +
    '{$group:{_id:"$city",orders:{$sum:1},revenue:{$sum:"$total"}}},' +
    '{$sort: {revenue:-1,_id:1}}, {$skip:0}, {$limit:8}]');
  assert.deepEqual(query.pipelineValue(stages.map(query.stageRow), parser.value), stages);
  for (const stage of stages) {
    const [op] = Object.keys(stage);
    const rows = query.formRows(op,stage[op]);
    assert.ok(rows);
    assert.deepEqual(query.formValue(op, rows, parser.value), stage[op]);
  }
});

test('compound predicates and unsupported expressions use the JSON editor losslessly', () => {
  assert.equal(query.formRows('$match',{value:{$gt:1,$lt:3}}), null);
  assert.equal(query.formRows('$match',{$or:[{a:1},{b:2}]}), null);
  assert.equal(query.formRows('$sort',{score:{$meta:'textScore'}}), null);
  assert.equal(query.formRows('$group',{_id:'$city',n:{$custom:7}}), null);
  assert.equal(query.formRows('$project',{a:1,b:1}), null);
  assert.throws(() => query.formValue('$sort',[['key',1],['key',-1]],parser.value), /invalid_query/);
  assert.throws(() => query.formValue('$group',['null',['_id','$sum','1']],parser.value), /invalid_query/);
  assert.throws(() => query.formValue('$limit',['0'],parser.value), /invalid_query/);
  assert.throws(() => query.formValue('$skip',[''],parser.value), /invalid_query/);
  const safe = query.formValue('$match',[['__proto__','=', '{"safe":"value"}']],parser.value);
  assert.equal(safe.safe,undefined);
  assert.equal(safe.__proto__.safe,'value');
});

test('form shorthand distinguishes field paths, plain filters and explicit literals', () => {
  const group = query.formValue('$group',['city',['amount','$sum','$amount'],['n','$sum','1']],parser.value);
  assert.deepEqual(group,{_id:'$city',amount:{$sum:'$amount'},n:{$sum:1}});
  const filter = query.formValue('$match', [
    ['status','=','paid'],['city','=','Москва'],['details.flag','=','true'],['name','=','"true"']
  ], parser.value);
  assert.deepEqual(filter, {status:'paid',city:'Москва','details.flag':true,name:'true'});
  assert.throws(() => query.formValue('$match',[['field','=','arbitrary()']],parser.value));
});

test('aggregation requests are bounded and write stages rejected before submission', () => {
  for (const item of [{$out:'x'},{$merge:'y'},null,{$skip:1,$limit:1},'bad',{key:0}]) {
    assert.throws(() => query.checkedPipeline([item]));
  }
  assert.throws(() => query.checkedPipeline(Array(65).fill({$skip:1})));
  assert.equal(query.checkedPipeline(Array(64).fill({$skip:1})).length,64);
});

test('history limits count encoded UTF-8 bytes and do not split entries', () => {
  const entries = [{name:'Казань'},{name:'Лондон'}];
  assert.deepEqual(query.cappedEntries(entries,1,1024),entries.slice(0,1));
  assert.deepEqual(query.cappedEntries(entries,32,32),entries.slice(0,1));
  assert.deepEqual(query.cappedEntries(entries,32,5),[]);
});
