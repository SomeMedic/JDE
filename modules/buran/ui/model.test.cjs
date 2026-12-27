'use strict';
const {test} = require('node:test');
const assert = require('node:assert/strict');
const {graph, series, bytes, totals, navigation} = require('./model.js');

const container = (project,service,depends=[],id=project+'-'+service) =>
  ({project,service,depends,id,networks:['common'],state:'running'});

test('only explicit Compose dependencies in the same project create arrows',()=>{
  const input=[container('a','web',['api','api','missing']),container('a','api',['db']),
    container('b','api'),container('a','db'),container('','unknown',['api'])];
  const {nodes,links}=graph(input);
  assert.deepEqual(links.map(e=>[e.from.c.id,e.to.c.id]),[['a-web','a-api'],['a-api','a-db']]);
  for(const {from,to} of links)assert.ok(from.x<to.x);
  assert.equal(nodes.length,input.length);
  assert.equal(graph([input[1],input[2]]).links.length,0);
});

test('replicas, cycles and empty projects have bounded, distinct node positions',()=>{
  const items=[container('a','api',['db','api']),container('a','db',['api'],'a-db1'),
    container('a','db',['api'],'a-db2')];
  for(const group of [[],items,items.map(c=>({...c,depends:[]}))]){
    const {nodes,width,height,links}=graph(group);
    assert.equal(new Set(nodes.map(n=>n.x+':'+n.y)).size,group.length);
    for(const n of nodes)assert.ok(n.x>=0 && n.x<width && n.y>=0 && n.y<height);
    if(group===items)assert.equal(links.length,4);
  }
});

test('memory and network rates handle binary units, missing samples and counter resets',()=>{
  assert.equal(bytes('1.5MiB'),1572864);
  assert.equal(bytes('3 kB'),3000);
  const input=n=>[{ID:'web',NetIO:n+'kB / 40kB',MemUsage:'1.5MiB / 2GiB',CPUPerc:'200.3%'}];
  let state=series(new Map(),input(5),1000);
  assert.equal(state.get('web').rate,null);
  state=series(state,input(15),3500);
  assert.equal(state.get('web').rate,4000);
  assert.equal(state.get('web').cpu,200.3);
  assert.equal(state.get('web').ram,1572864);
  state=series(state,input(1),3700);
  assert.equal(state.get('web').rate,null);
  for(let i=0;i<80;i++)state=series(state,input(i),4000+i*1000);
  assert.equal(state.get('web').points.length,36);
  assert.equal(series(state,[],100000).size,0);
});

test('aggregate aligns latest samples and excludes stopped containers',()=>{
  const items=['a','b','c'].map(id=>({id,state:id==='c'?'exited':'running'}));
  const row=(ID,CPUPerc)=>({ID,CPUPerc,NetIO:'0B / 0B',MemUsage:'1KiB'});
  const state=series(series(new Map(),[row('a',2)],1000),[row('a',3),row('b',4),row('c',99)],3000);
  assert.deepEqual(totals(items,state),[{cpu:2,ram:1024,rate:null},{cpu:7,ram:2048,rate:0}]);
});

test('native rows keep the selected container id and a stable destination after folding',()=>{
  const project='test';
  const state={containers:[container(project,'db'),container(project,'api')],projects:[{Name:project}]};
  const nav=folded=>navigation(state,'containers',project,'test-api',new Set(folded),(en,ru)=>ru);
  const {rows,destinations}=nav([]);
  assert.equal(rows.find(r=>r.kind==='compose').count,1);
  const selected=rows.findIndex(r=>r.level===1&&r.selected);
  assert.deepEqual(destinations[selected],{id:'test-api'});
  const folded=nav([project]);
  assert.equal(folded.rows.find(r=>r.kind==='project').expanded,false);
  assert.ok(!folded.rows.some(r=>r.level===1));
  assert.equal(folded.rows.length,folded.destinations.length);
});

test('large inventories keep a native escape route to the full list',()=>{
  const state={projects:[],containers:Array.from({length:1200},(_,i)=>container('demo','svc\n'+i))};
  const {rows,destinations}=navigation(state,'overview','','',new Set(),en=>en);
  assert.ok(rows.length<=541);
  assert.equal(rows.length,destinations.length);
  assert.ok(rows.every(r=>!r.label.includes('\n')));
  assert.equal(rows.at(-1).kind,'more');
  assert.deepEqual(destinations.at(-1),{mode:'containers'});
});
