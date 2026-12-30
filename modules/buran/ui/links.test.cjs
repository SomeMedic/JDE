'use strict';
const {test}=require('node:test');
const assert=require('node:assert/strict');
const L=require('./links.js');
const container={id:'a'.repeat(64),state:'running',name:'atlas',image:'docker.io/library/postgres:16',status:'Up',ports:[{}]};
const port={host:15432,target:'5432/tcp',ip:'127.0.0.1'};

test('a project connection uses the published host port and never includes secrets',()=>{
  const examples=[
    ['5432','postgres','postgres','kepler'],['3306','mysql','mysql','kepler'],
    ['3306','mariadb','mariadb','kepler'],['1433','mcr.microsoft.com/mssql/server','sqlserver','kepler'],
    ['1521','gvenzl/oracle-free','oracle','kepler'],['27017','mongo','mongodb','hubble'],
    ['6379','redis','redis','hubble'],['3333','bitnami/postgresql','postgres','kepler']
  ];
  for(const [target,repo,engine,module] of examples){
    const c={...container,image:repo+':latest',password:'secret',env:['POSTGRES_PASSWORD=test']};
    const p={...port,target:target+'/tcp',ip:'0.0.0.0'};
    assert.deepEqual(L.endpoint(c,p),{engine,url:null});
    assert.deepEqual(L.connection(c,p.host,engine),
      [module,'connection',{engine,port:15432,host:'127.0.0.1',name:'atlas'}]);
  }
  assert.throws(()=>L.connection(container,15432,'toString'));
});

test('only running locally published TCP services produce a link',()=>{
  for(const change of [{target:'80/udp'},{target:'0/tcp'},{host:0},{host:65536},
    {host:'80'},{ip:'192.0.2.1'},{ip:'::1'},{ip:'::'},{target:'65536/tcp'}]){
    assert.equal(L.endpoint(container,{...port,...change}),null);
  }
  assert.equal(L.endpoint({...container,state:'exited'},port),null);
  const c={...container,image:'nginx'};
  assert.deepEqual(L.endpoint(c,{...port,target:'443/tcp'}),{engine:null,url:'https://127.0.0.1:15432/'});
  assert.equal(L.endpoint(c,{...port,target:'8080/tcp'}).url,'http://127.0.0.1:15432/');
});

test('only known web targets preselect a scheme, independent of the host port',()=>{
  const c={...container,image:'custom'};
  const service=(target,host=443)=>L.endpoint(c,{...port,target:target+'/tcp',host});
  assert.equal(service(8443,8080).url,'https://127.0.0.1:8080/');
  assert.equal(service(80).url,'http://127.0.0.1:443/');
  assert.deepEqual(service(5432),{engine:'postgres',url:null});
  assert.deepEqual(service(6379),{engine:'redis',url:null});
  assert.deepEqual(service(41238),{engine:null,url:null});
  assert.equal(L.webUrl(41238,'https'),'https://127.0.0.1:41238/');
  assert.equal(L.webUrl(41238,'http'),'http://127.0.0.1:41238/');
  for(const scheme of ['ftp','HTTPS','file','http://example.test'])assert.throws(()=>L.webUrl(80,scheme));
  assert.throws(()=>L.webUrl('80/','http'));
  assert.throws(()=>L.webUrl(0,'http'));
});

test('Mission links pin both local context and immutable container ID',()=>{
  assert.deepEqual(L.containerRef(container,'default'),{type:'container',id:'default:'+container.id,label:'atlas'});
  assert.throws(()=>L.containerRef({...container,id:'some-name'},'default'));
});

function mock(){
  const sent=[];
  const remote=L.remoteSession((to,type,data)=>sent.push({to,type,...data}),()=>{});
  const session='b'.repeat(32);
  remote.receive('docker',{session,name:'Atlas'});
  return {sent,remote,session};
}

test('match the session and request, serialize actions and refresh after every remote mutation',()=>{
  const {sent,remote,session}=mock();
  assert.deepEqual(sent[0],{to:'pioneer',type:'dockerRequest',session,id:1,op:'list',container:''});
  const list={session,id:1,ok:true,containers:[container]};
  remote.receive('dockerResult',{...list,session:'other'});
  remote.receive('dockerResult',{...list,id:2});
  assert.ok(remote.busy);
  remote.receive('dockerResult',list);
  remote.request('exec',container);
  remote.request('start',container);
  remote.request('stop',{...container,id:'new'});
  assert.equal(sent.length,1);
  remote.request('stop',container);
  remote.request('stop',container);
  assert.deepEqual(sent[1],{to:'pioneer',type:'dockerRequest',session,id:2,op:'stop',container:container.id});
  remote.receive('dockerResult',{session,id:2,ok:true});
  remote.receive('dockerResult',{session,id:2,ok:true});
  assert.equal(sent.length,3);
  assert.equal(sent[2].op,'list');
  assert.equal(sent[2].id,3);
  remote.receive('dockerClosed',{session});
  assert.equal(remote.state.closed,'closed');
  remote.receive('dockerResult',{...list,id:3});
  remote.request('logs',container);
  assert.equal(sent.length,3);
  assert.equal(remote.busy,false);
  assert.deepEqual(remote.state.containers,[]);
});

test('closed sessions discard results, clear grants and do not retry failed operations',()=>{
  const {sent,remote,session}=mock();
  remote.receive('dockerResult',{session,id:1,ok:true,containers:[{...container,id:'--bad-option'}]});
  assert.deepEqual(remote.state.containers,[]);
  remote.request('list');
  remote.receive('dockerResult',{session,id:2,ok:true,containers:[container]});
  remote.request('logs',container);
  remote.receive('dockerResult',{session,id:3,ok:true,logs:'<em>log</em>'});
  assert.equal(remote.state.logs,'<em>log</em>');
  remote.request('restart',container);
  remote.receive('dockerResult',{session,id:4,ok:false,error:'not_authorized'});
  assert.equal(sent.length,4);
  assert.equal(remote.state.error,'not_authorized');
  remote.close(null);
  assert.deepEqual(sent.at(-1),{to:'pioneer',type:'dockerClosed',session});
  assert.equal(remote.state,null);
});

test('expiration revokes the grant and never automatically reconnects',t=>{
  t.mock.timers.enable({apis:['setTimeout']});
  const {sent,remote,session}=mock();
  t.mock.timers.tick(30001);
  assert.equal(remote.busy,false);
  assert.equal(remote.state.closed,'timeout');
  assert.deepEqual(sent.at(-1),{to:'pioneer',type:'dockerClosed',session});
  remote.request('list');
  assert.equal(sent.length,2);
});

test('a later grant atomically replaces a remote engine without opening the local engine',()=>{
  const {sent,remote,session}=mock();
  const next='c'.repeat(32);
  remote.receive('docker',{session:next,name:'Other'});
  assert.equal(sent.length,2);
  assert.equal(sent[1].session,next);
  assert.equal(sent[1].op,'list');
  remote.receive('dockerClosed',{session});
  remote.receive('dockerResult',{session,id:1,ok:true,containers:[container]});
  assert.equal(remote.state.session,next);
  assert.equal(remote.busy,true);
  remote.close(null);
});

test('revocation while writing preserves uncertainty and discards late results after a local return',t=>{
  t.mock.timers.enable({apis:['setTimeout']});
  for(const reason of ['closed','timeout']){
    const {sent,remote,session}=mock();
    remote.receive('dockerResult',{session,id:1,ok:true,containers:[container]});
    remote.request('pause',container);
    assert.equal(remote.mutating,true);
    if(reason==='closed')remote.receive('dockerClosed',{session});
    else t.mock.timers.tick(30001);
    assert.equal(remote.state.closed,reason);
    assert.equal(remote.state.unconfirmed,true);
    assert.equal(remote.state.session,undefined);
    assert.deepEqual(remote.state.containers,[]);
    remote.receive('dockerResult',{session,id:2,ok:true});
    assert.equal(remote.state.closed,reason);
    remote.close(null);
    remote.receive('dockerResult',{session,id:2,ok:false,error:'late'});
    t.mock.timers.tick(60000);
    assert.equal(remote.state,null);
    assert.deepEqual(sent.map(r=>r.op||r.type),reason==='closed'?['list','pause']:['list','pause','dockerClosed']);
  }
});

test('a failed mutation cannot be repeated before a fresh list from the active host',()=>{
  const {sent,remote,session}=mock();
  remote.receive('dockerResult',{session,id:1,ok:true,containers:[container]});
  remote.request('stop',container);
  remote.receive('dockerResult',{session,id:2,ok:false,error:'timeout'});
  assert.equal(remote.state.unconfirmed,true);
  remote.request('stop',container);
  assert.equal(sent.length,2);
  remote.request('list');
  remote.receive('dockerResult',{session,id:2,ok:true});
  assert.equal(remote.busy,true);
  remote.receive('dockerResult',{session,id:3,ok:true,containers:[{...container,state:'exited'}]});
  assert.equal(remote.state.unconfirmed,false);
  assert.deepEqual(sent.map(r=>r.op),['list','stop','list']);
  remote.close(null);
});
