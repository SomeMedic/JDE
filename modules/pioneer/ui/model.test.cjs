const { test } = require('node:test');
const assert = require('node:assert/strict');
const model = require('./model.js');
const host = {id:'one', name:'Atlas', group:'Dev', projects:[{path:'/work'}], favorites:[{name:'Tests'}]};
test('navigator rejects old revisions and contains no private data', () => {
  const open = new Map();
  const rows = model.tree([{...host,pin:'private'}],host,open, s=>s, {live:true, select:h=>h.name, redraw(){}}, 'overview');
  assert.equal(rows[1].live,true);
  assert.equal(rows[3].label,'/work');
  assert.equal(JSON.stringify(rows).includes('private'),false);
  assert.equal(model.resolve(rows, 2, {revision:1,row:1}),undefined);
  assert.equal(model.resolve(rows, 2, {revision:2,row:1})(),'Atlas');
  rows[0].run();
  const next = model.tree([host],host,open, s=>s, {live:true},'terminal');
  assert.deepEqual(next.map(r=>r.label),['Dev','Favorite commands','Tests']);
});
test('bounded project history preserves exact path identity', () => {
  let p = [];
  for(let i=0;i<70;i++) p=model.projectList(p,'/'+i,i);
  p=model.projectList(p,'/60',71);
  assert.equal(p.length,32);
  assert.deepEqual(p[0],{path:'/60',at:71});
  assert.equal(p.filter(x=>x.path==='/60').length,1);
});
test('metric traces never backfill fictional samples',()=>{
  assert.equal(model.chart([]),'');
  assert.equal(model.chart([0]),'M300.0 52.0');
  assert.equal(model.chart([10,30],100).split('L').length,2);
});
test('tab navigation wraps and never turns typing or activation into a command',()=>{
  assert.equal(model.tabTarget('ArrowLeft',0,4),3);
  assert.equal(model.tabTarget('ArrowRight',3,4),0);
  assert.equal(model.tabTarget('Home',1,4),0);
  assert.equal(model.tabTarget('End',1,4),3);
  assert.equal(model.tabTarget('ArrowRight',0,1),0);
  for(const key of ['Tab','Enter',' ','Escape','x'])assert.equal(model.tabTarget(key,2,4),undefined);
  assert.equal(model.tabTarget('ArrowRight',-1,0),undefined);
});
