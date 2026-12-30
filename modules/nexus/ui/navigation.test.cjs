'use strict';
const test=require('node:test');
const assert=require('node:assert/strict');
const {build,snapshot,reveal,containerDraft,connectionLink,queryLink,resolveQuery,prepareQueries,savedEntry}=require('./navigation.js');

test('container drafts use new MongoDB and Redis descriptors with no inherited grants',()=>{
  const port={name:'atlas-cache',engine:'redis',host:'127.0.0.1',port:43123};
  assert.deepEqual(containerDraft({...port,username:'root',password:'private',readOnly:false,id:'old'}),
    {...port,database:'0',readOnly:true});
  assert.deepEqual(containerDraft({...port,engine:'mongodb'}),{...port,engine:'mongo',database:'',readOnly:true});
  for(const bad of [{engine:'mongo'},{engine:'sqlite'},{host:'external'},{port:0},{port:'443'},{port:1.5},{port:65536}])
    assert.equal(containerDraft({...port,...bad}),null);
  assert.equal(containerDraft(null),null);
});

test('Mission links never embed a connection, query text or history',()=>{
  const cfg={name:'Private',id:'nx-test',engine:'mongo',host:'127.0.0.1',username:'secret'};
  assert.deepEqual(connectionLink(cfg),{type:'connection',id:'nx-test',label:'MongoDB · Private'});
  assert.match(connectionLink({...cfg,name:'redis://user:secret@host'}).label,/^MongoDB · [A-Z0-9]{7}$/);
  const query={at:718,name:'Orders',database:'app',collection:'db',code:'db.orders.find({token:"secret"})'};
  assert.deepEqual(queryLink(query),{type:'query',id:'718',label:'MongoDB · Orders'});
  assert.match(queryLink({...query,name:query.code}).label,/^MongoDB · [A-Z0-9]{7}$/);
  assert.equal(queryLink({...query,at:0}),null);
});

test('Mission aliases distinguish long and punctuated names without sharing endpoints or query text',()=>{
  const names=['Прод-1 / Отчёты','База 2026 (копия)','𐐒'.repeat(55),'redis://user:secret@host','/private/secret','private.example','SELECT secret FROM x'];
  for(const link of [connectionLink,queryLink]){
    const labels=names.map((name,i)=>link({name,engine:'redis',...(link===queryLink?{at:i+1}:{id:'nx-'+i})}).label);
    assert.equal(new Set(labels).size,names.length);
    assert.match(labels[0],/Отчёты/);
    assert.match(labels[1],/копия/);
    assert.ok(labels.every(label=>Buffer.byteLength(label)<=256&&!/secret|private|user|[\p{Cc}]/u.test(label)));
  }
});

test('Mission links follow saved Hubble queries across edits while revisions and history stay separate',()=>{
  const original={name:'Orders',database:'app',collection:'db',code:'db.db.find({})',at:389};
  const previous=queryLink(original);
  const edited=savedEntry({...original,code:'db.db.countDocuments({})',at:390},original);
  assert.equal(queryLink(edited).id,previous.id);
  assert.equal(resolveQuery([edited],previous.id),edited);
  assert.equal(resolveQuery([edited],'390'),null);
  const copy=savedEntry(original);
  assert.match(copy.id,/^q-[a-f0-9]{24}$/);
  assert.equal(resolveQuery([copy],previous.id),null);
  const updated=savedEntry({...original,at:391},copy);
  assert.equal(queryLink(copy).id,queryLink(updated).id);
  assert.equal(resolveQuery([],copy.id),null);
  assert.equal(resolveQuery([savedEntry(original)],copy.id),null);
  assert.equal(queryLink({...copy,id:'invalid/id'}),null);
});

test('ambiguous legacy query links never resolve to the survivor of a deletion',()=>{
  const saved=[{at:73,name:'First'},{at:73,name:'Second'},{at:77,name:'Other'}];
  assert.equal(resolveQuery(saved,'73'),null);
  assert.equal(prepareQueries(saved),true);
  assert.equal(prepareQueries(saved),false);
  assert.notEqual(saved[0].id,saved[1].id);
  assert.equal(resolveQuery(saved,'77'),saved[2]);
  const current=queryLink(saved[1]);
  saved.shift();
  assert.equal(resolveQuery(saved,'73'),null);
  assert.equal(resolveQuery(saved,current.id),saved[0]);
  assert.equal(queryLink(savedEntry({...saved[0],at:99},saved[0])).id,current.id);
});

function fixture(engine='mongo'){
  const config={engine,id:'local',name:'Development',database:'0',host:'private-server',password:'secret-value'};
  const state={config,connections:[config],databases:['db'],database:'db',version:'7.0',
    collections:['orders'],views:['recent'],collection:'orders',saved:[{name:'Recent',code:'private-query'}]};
  const actions=new Proxy({query:entry=>()=>entry.name},{get:(o,k)=>o[k]||((...args)=>[k,...args])});
  const folded=new Set(),pages={};
  const rows=()=>build(state,folded,pages,actions,en=>en);
  return {state,rows,pages,folded};
}

test('the native tree contains only display metadata and dispatches the correct local callbacks',()=>{
  const {rows,state}=fixture();
  const tree=rows(), data=snapshot(tree,state,5);
  assert.equal(data.revision,5);
  assert.doesNotMatch(JSON.stringify(data),/secret-value|private-query|private-server|password|host|code|menu|run/);
  assert.deepEqual(tree.find(r=>r.selected).run(),['select','orders']);
  assert.deepEqual(tree.find(r=>r.kind==='view').run(),['select','recent']);
  assert.equal(tree.find(r=>r.kind==='bookmark').run(),'Recent');
  assert.deepEqual(tree[0].menu(),['manage',state.config]);
  tree.find(r=>r.kind==='collections').run();
  assert(!rows().some(r=>r.kind==='collection'));
  assert(rows().some(r=>r.kind==='view'));
  tree[0].run();
  assert(!rows().some(r=>r.kind==='database'));
});

test('database and collection branches are bounded, bidirectional and independent',()=>{
  const {rows,state}=fixture();
  state.collections=Array.from({length:20000},(_,i)=>'c'+i);
  state.databases.push(...state.collections);
  const tree=rows();
  assert(tree.length<260);
  assert(!tree.find(r=>r.kind==='collection'&&r.label==='c120'));
  tree.find(r=>r.kind==='more'&&r.level===3).run();
  assert.equal(rows().find(r=>r.kind==='collection').label,'c120');
  assert.equal(rows().find(r=>r.kind==='database').label,'db');
  rows().find(r=>r.kind==='previous').run();
  assert.equal(rows().find(r=>r.kind==='collection').label,'c0');
  rows().find(r=>r.kind==='more'&&r.level===1).run();
  assert(!rows().some(r=>r.kind==='collection'));
});

test('a saved query reveals the matching database and collection pages, even in folded branches',()=>{
  const {state,rows,pages,folded}=fixture();
  state.databases=Array.from({length:400},(_,i)=>'db'+i);
  state.database='db381';
  state.collections=Array.from({length:450},(_,i)=>'c'+i);
  state.collection='c256';
  for(const key of ['server','database','collections','views','saved'])folded.add(key);
  reveal(state,folded,pages);
  assert.equal(rows().find(row=>row.selected).label,'c256');
  assert.deepEqual([...folded],['views','saved']);
  state.collection='recent';
  reveal(state,folded,pages);
  assert.equal(rows().find(row=>row.selected).kind,'view');
  assert(folded.has('saved'));
});

test('unusual names stay single-line in JDE and preserve the original target',()=>{
  const {rows,state}=fixture();
  const name='north\nzone\torders';
  state.collections=[name];
  state.saved[0].name='query\r1';
  const tree=rows(),data=snapshot(tree,state,6);
  assert.equal(data.rows.find(r=>r.kind==='collection').label,'north zone orders');
  assert.equal(data.rows.find(r=>r.kind==='bookmark').label,'query 1');
  assert.deepEqual(tree.find(r=>r.kind==='collection').run(),['select',name]);
});

test('Redis, read-only, and disconnected navigators expose only available actions',()=>{
  const {rows,state}=fixture('redis');
  assert.deepEqual(rows().map(r=>r.kind),['redis','database']);
  assert.deepEqual(rows()[1].run(),['mode','keys']);
  state.config.engine='mongo';
  state.config.readOnly=true;
  assert(!rows().some(r=>r.kind==='create'));
  state.config=null;
  assert.deepEqual(rows()[0].run(),['connect',state.connections[0]]);
  state.connections=[];state.saved=[];
  assert.deepEqual(rows().map(r=>r.kind),['saved']);
});
