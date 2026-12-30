'use strict';
const test=require('node:test');
const assert=require('node:assert/strict');
const M=require('./model.js');
const now='2028-02-29';
const date=n=>M.iso(M.day(now)+n);
const timestamp=n=>new Date(date(n)+'T12:00:00').getTime()/1000;
const sprint={id:1,name:'A',start:date(-3),end:date(4)};
const task=(id,patch={})=>({id,status:'todo',title:'Fix',description:'',blockedBy:[],files:[],commits:[],
  labels:[],steps:[],comments:[],due:'',priority:0,estimate:1,sprint:1,...patch});
const state={prefix:'JDE',sprints:[sprint],activeSprint:1,labels:[{id:2,name:'Сеть',color:'#ffcc88'}],
  tasks:[task(1,{status:'done',estimate:3}),task(2,{status:'doing',labels:[2],files:['src/retry.rs']}),
  task(3,{blockedBy:[2],due:date(-1),priority:4}),task(4,{status:'canceled'}),task(5,{archived:true}),
  task(6,{due:date(1),sprint:0,favorite:true})],activity:[]};
const idx=M.index(state,now);
test('references use stable identities and preserve existing Git links and task data',()=>{
  const first={source:'voyager',type:'request',id:'r-2',label:'Get product'};
  const next={...first,source:'kepler',type:'connection',label:'Read replica'};
  const original=task(5,{resources:[first],branch:'main',commits:['bbadcafe']});
  assert.equal(M.withLink(original,{...first,label:'New title'}),null);
  assert.deepEqual(M.withLink(original,next),{resources:[first,next]});
  assert.deepEqual(original.resources,[first]);
  assert.equal(M.withLink(original,{source:'apollo',type:'commit',id:'BBADCAFE'}),null);
  assert.deepEqual(M.withLink(original,{source:'apollo',type:'commit',id:'ABCDEF1'}),{commits:['bbadcafe','abcdef1']});
  const branch={source:'apollo',type:'branch',id:'task/my-2',label:'task/my-2'};
  assert.deepEqual(M.withLink(original,branch),{resources:[first,branch]});
  assert.deepEqual(M.withLink(null,branch),{branch:branch.id});
  assert.deepEqual(M.withLink(null,first),{resources:[first]});
  const s={...state,tasks:[task(8,{resources:[first]})]};
  assert.equal(M.filter(M.index(s,now),s,'all',{query:'voyager product',priority:''})[0].id,8);
});
test('local dates, overdue tasks, favorites, blockers and backlog',()=>{
  assert.equal(date(1),'2028-03-01');
  assert.deepEqual(idx.get('today').map(x=>x.id),[2,3]);
  assert.equal(idx.get('tomorrow')[0].id,6);
  assert.equal(idx.get('blocked')[0].id,3);
  assert.equal(idx.get('archive').length,1);
  assert.equal(idx.get('s0')[0].id,6);
  assert.equal(idx.queue[0].id,2);
  assert.equal(idx.get('starred')[0].id,6);
});
test('canceling a task removes its weight and archived tasks leave active views',()=>{
  const p=M.progress(idx.get('s1'));
  assert.equal(p.total,3);assert.equal(p.points,5);assert.equal(p.earned,3);assert.equal(p.percent,33);
  assert.equal(M.progress([]).percent,0);
});
test('search matches labels, IDs and paths together without changing the manual order',()=>{
  const f={query:'сеть JDE-2 Retry',priority:'',sort:'priority'};
  assert.deepEqual(M.filter(idx,state,'all',f).map(x=>x.id),[2]);
  assert.equal(M.filter(idx,state,'all',{...f,query:'',blocked:true})[0].id,3);
  assert.equal(idx.get('all')[0].id,1);
});
test('dialog limits use UTF-8 bytes for ASCII, Cyrillic, combining marks and emoji',()=>{
  for(const limit of [96,128,160,255,512,4096]){
    for(const text of ['a','я','и\u0306','🚀']){
      const bytes=Buffer.byteLength(text);
      const valid=text.repeat(Math.floor(limit/bytes));
      assert.equal(M.bytes(valid),Buffer.byteLength(valid));
      assert.ok(M.bytes(valid)<=limit);
      assert.ok(M.bytes(valid+text)>limit);
    }
  }
});
test('10k search reuses row text within a snapshot and drops it on edits and label or prefix changes',()=>{
  let reads=0;
  const rows=Array.from({length:10000},(_,i)=>Object.defineProperty(task(i+1,{labels:[2]}),'description',{
    enumerable:true,get(){reads++;return i===0?'Быстрый поиск':'Другая задача';}
  }));
  const board={...state,tasks:rows};
  const first=M.index(board,now);
  const query=(idx,source,query)=>M.filter(idx,source,'all',{query,priority:''}).map(t=>t.id);
  assert.equal(query(first,board,'').length,10000);
  assert.equal(reads,0);
  for(const word of ['Быстрый п','Быстрый по','Быстрый поиск сеть'])
    assert.deepEqual(query(first,board,word),[1]);
  assert.equal(reads,10000);
  const next={...board,prefix:'OPS',labels:[{id:2,name:'Код'}],tasks:[{...rows[0],description:'Новый текст'}]};
  const second=M.index(next,now);
  for(const word of ['JDE-1','сеть','быстрый'])assert.deepEqual(query(second,next,word),[]);
  assert.deepEqual(query(second,next,'OPS-1 код новый'),[1]);
  assert.deepEqual(query(first,board,'Быстрый поиск сеть'),[1]);
});
test('burndown accounts for scope additions, exits and dates in the future',()=>{
  const s={tasks:[task(1,{status:'done'}),task(2)],activity:[
    {task:1,at:timestamp(0),sprint:1,previousSprint:1,status:'done',previousStatus:'doing'},
    {task:3,at:timestamp(-1),sprint:0,previousSprint:1,status:'doing',previousStatus:'doing'},
    {task:2,at:timestamp(-2),sprint:1,previousSprint:0,status:'todo',previousStatus:''},
  ]};
  assert.deepEqual(M.remaining(s,sprint,now).data.map(p=>p.count),[2,3,2,1]);
  assert.deepEqual(M.remaining(s,sprint,date(-9)).data,[]);
});
test('navigator bounds large workspaces and keeps the active task available',()=>{
  const large=M.index({...state,views:Array.from({length:128},(_,id)=>({id:id+1,name:'V'})),sprints:Array.from({length:1024},(_,id)=>({id:id+1,name:'A'})),
    labels:Array.from({length:256},(_,id)=>({id:id+1,name:'L',color:'#555555'}))},now);
  const nav=M.navigation(large,en=>en,'all','task:2',new Set());
  assert.ok(nav.rows.length<=544);
  assert.equal(nav.rows.length,nav.routes.length);
  assert.equal(nav.rows.filter(x=>x.selected).length,1);
  assert.equal(nav.rows[nav.routes.indexOf('task:2')].status,'doing');
  assert.equal(nav.rows[nav.routes.indexOf('l1')].color,'#555555');
  assert.equal(nav.rows[nav.routes.indexOf('view:128')].kind,'board');
});
test('a full task title precedes mixed numeric ID and word matches',()=>{
  const s={...state,tasks:[task(449,{title:'Large task 293'}),task(605,{title:'Large task 449'})]};
  assert.deepEqual(M.filter(M.index(s,now),s,'all',{query:'large task 449',priority:''}).map(x=>x.id),[605,449]);
});
test('archived work leaves the burndown on the day it was archived',()=>{
  const s={tasks:[task(1,{archived:true})],activity:[
    {task:1,at:timestamp(-1),sprint:1,previousSprint:1,status:'todo',previousStatus:'todo',archived:true}
  ]};
  assert.deepEqual(M.remaining(s,sprint,now).data.map(p=>p.count),[1,1,0,0]);
});
