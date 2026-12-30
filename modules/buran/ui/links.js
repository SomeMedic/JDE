// Preview-only handoffs. Never pass an engine endpoint, credentials, or CLI
// arguments to another module. Only the active Pioneer grant owns remote work.
const BuranLinks = (() => {
  'use strict';
  const drivers = {postgres:'PostgreSQL',mysql:'MySQL',mariadb:'MariaDB',sqlserver:'SQL Server',
    oracle:'Oracle',mongodb:'MongoDB',redis:'Redis'};
  const byPort = {5432:'postgres',3306:'mysql',1433:'sqlserver',1521:'oracle',27017:'mongodb',6379:'redis'};
  const byImage = {postgres:'postgres',postgresql:'postgres',postgis:'postgres',mysql:'mysql','mysql-server':'mysql',
    mariadb:'mariadb',server:'sqlserver','azure-sql-edge':'sqlserver','oracle-xe':'oracle','oracle-free':'oracle',
    mongo:'mongodb',mongodb:'mongodb',redis:'redis','redis-stack-server':'redis',valkey:'redis'};
  const validId = id=>typeof id==='string' && /^[a-f0-9]{64}$/.test(id);
  const localHost = '127.0.0.1';
  function endpoint(c,p) {
    if(c.state!=='running'||!['127.0.0.1','0.0.0.0'].includes(p.ip)||
        !Number.isInteger(p.host)||p.host<1||p.host>65535||!/^[1-9]\d{0,4}\/tcp$/.test(p.target))return null;
    const target=parseInt(p.target,10);
    if(target>65535)return null;
    const image=c.image.split('@')[0].toLowerCase(),repo=image.split('/').pop().split(':')[0];
    const hint=Object.hasOwn(byImage,repo)&&(repo!=='server'||image.includes('/mssql/'))?byImage[repo]:null;
    const secure=[443,8443,9443].includes(target);
    const engine=target===3306&&hint==='mariadb'?hint:byPort[target]||
      (!secure&&![80,8080,8000].includes(target)&&c.ports.length===1?hint:null);
    return {engine,url:(secure?'https':'http')+'://'+localHost+':'+p.host+'/'};
  }
  function destination(engine) {
    if(!Object.hasOwn(drivers,engine))throw Error('invalid_request');
    return engine==='redis'||engine==='mongodb'?'hubble':'kepler';
  }
  function connection(c,port,engine) {
    return [destination(engine),'connection',
      {engine,host:localHost,port,name:c.name.slice(0,120)}];
  }
  function containerRef(c,engine) {
    if(!validId(c.id))throw Error('invalid_request');
    return {type:'container',id:engine+':'+c.id,label:c.name.slice(0,128)};
  }
  function commands(c) {
    switch(c.state){
      case 'running':return ['stop','restart','pause'];
      case 'paused':return ['unpause'];
      case 'created':case 'exited':return ['start'];
      default:return [];
    }
  }

  // Keep the grant in memory. An outstanding mutation can only be followed
  // by a fresh read, never by an automatic retry or a local daemon command.
  function remoteSession(send,changed) {
    let owner=null,serial=0,pending=null;
    function clear(){
      if(pending)clearTimeout(pending.timer);
      pending=null;
    }
    function close(message,notify=true){
      if(!owner)return;
      const {session}=owner;
      clear();
      owner=message?{name:owner.name,closed:message,containers:[]}:null;
      changed();
      if(notify&&session)send('pioneer','dockerClosed',{session});
    }
    function request(op,c){
      if(!owner?.session||pending)return;
      if(op!=='list'&&(!owner.containers.includes(c)||!(op==='logs'||commands(c).includes(op))))return;
      const id=++serial,session=owner.session,container=op==='list'?'':c.id;
      const timer=setTimeout(()=>close('timeout'),30000);
      pending={op,id,container,timer};
      owner.error='';owner.logs=null;owner.selected=container;
      changed();
      send('pioneer','dockerRequest',{session,id,op,container});
    }
    function receive(type,data){
      if(!data)return;
      if(type==='docker'){
        if(!/^[a-f0-9]{32}$/.test(data.session)||typeof data.name!=='string')return;
        if(owner?.session===data.session)return;
        // A newly authorized host supersedes the former grant. Never jump
        // through a local engine or send stale close messages in between.
        clear();
        owner={session:data.session,name:data.name,containers:[]};
        request('list');
        return;
      }
      if(!owner?.session||data.session!==owner.session)return;
      if(type==='dockerClosed'){close('closed',false);return;}
      if(type!=='dockerResult'||!pending||pending.id!==data.id)return;
      const {op}=pending;
      clear();
      if(data.ok!==true){
        owner.error=String(data.error||'invalid_request').slice(0,1024);
        if(op!=='logs')owner.containers=[];
      }else if(op==='list'){
        if(!Array.isArray(data.containers)||data.containers.some(c=>!c||!validId(c.id)||
          !['name','state','image','status'].every(k=>typeof c[k]==='string'))){
          owner.error='invalid_request';owner.containers=[];
        }else owner.containers=data.containers;
      }else if(op==='logs')owner.logs=String(data.logs??'');
      else {owner.containers=[];request('list');return;}
      changed();
    }
    return {request,receive,close,get state(){return owner;},get busy(){return !!pending;}};
  }
  return {drivers,endpoint,destination,connection,containerRef,commands,remoteSession};
})();
if(typeof module==='object'&&module.exports)module.exports=BuranLinks;
