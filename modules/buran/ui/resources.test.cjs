'use strict';
const { test } = require('node:test');
const assert = require('node:assert/strict');
const { resources, runArgs, composeArgs, inventory, imageName, relative, imageSize, created } = require('./resources.js');

const base={image:'alpine:3.20',name:''};
const compose={file:'deploy/compose.yaml',projectName:'demo_1',service:'',action:'up'};

test('size and time sort on normalized values rather than presentation strings',()=>{
  assert.ok(imageSize('1.1GB')>imageSize('984 MB'));
  assert.equal(imageSize('2.5 MiB'),2621440);
  assert.equal(imageSize('21B'),21);
  assert.equal(imageSize('—'),-1);
  assert.equal(created({CreatedAt:'2026-01-02 10:15:22 +0300 EET'}),Date.UTC(2026,0,2,7,15,22));
});

test('container run preserves arguments and environment values while mapping ports to loopback',()=>{
  const args=runArgs({...base,name:'site',ports:'8080:80\n127.0.0.1:5353:53/udp',
    env:'MODE=dev\nTEXT= a=b ',volumes:'db:/var/db\nconfig:/etc/app:ro',network:'test',
    restart:'on-failure',command:'echo\nhello world\n--flag'});
  assert.deepEqual(args,{image:'alpine:3.20',name:'site',ports:['127.0.0.1:8080:80','127.0.0.1:5353:53/udp'],
    env:['MODE=dev','TEXT= a=b '],volumes:['db:/var/db','config:/etc/app:ro'],network:'test',
    restart:'on-failure',command:['echo','hello world','--flag']});
  assert.deepEqual(runArgs(base),{image:base.image});
});

test('do not dispatch host mounts, public listener mappings, implicit host environment or invalid names',()=>{
  for(const ports of ['0:1','1:0','65536:1','127.1.0.1:80:80','0.0.0.0:80:80','80:80/sctp'])
    assert.throws(()=>runArgs({...base,ports}),/ports/);
  for(const volumes of ['/tmp:/tmp','v:/mnt/../tmp','v:./data','v:/share:wat','v:/','v:/data,extra','v:/a::ro'])
    assert.throws(()=>runArgs({...base,volumes}),/volumes/);
  for(const image of ['--privileged','a b','reg/../a','user:key@repo','name@sha256:f','https://repo'])
    assert.throws(()=>runArgs({...base,image}),/image/);
  assert.throws(()=>runArgs({...base,network:'HOST'}),/network/);
  assert.throws(()=>runArgs({...base,env:'VARIABLE'}),/env/);
  assert.throws(()=>runArgs({...base,command:'я'.repeat(2050)}),/limit_exceeded/);
});

test('only project-relative YAML, Dockerfiles and build contexts are accepted',()=>{
  for(const path of ['','/tmp','../app','a/../b','.GiT/config','build\\context','path\0'])
    assert.throws(()=>relative(path),/path/);
  assert.equal(relative('.'),'.');
  assert.equal(relative('docker/dev.Dockerfile'),'docker/dev.Dockerfile');
  assert.throws(()=>composeArgs({...compose,file:'Dockerfile'}),/yaml/);
  assert.throws(()=>composeArgs({...compose,projectName:'UPPER'}),/project/);
});

test('service filters never widen to the entire project without an explicit choice',()=>{
  const args=composeArgs({...compose,service:'api.v2',build:true});
  assert.deepEqual(args,{file:compose.file,projectName:'demo_1',service:'api.v2',build:true});
  for(const action of ['config','down'])
    assert.throws(()=>composeArgs({...compose,action,service:'api'}),/service/);
  assert.deepEqual(composeArgs({...compose,action:'down'}),{file:compose.file,projectName:'demo_1',confirmed:true});
  assert.deepEqual(composeArgs({...compose,projectName:'',action:'logs',build:true}),{file:compose.file});
});

const fixture=()=>({
  engine:'local',images:[{ID:'abc123',Repository:'demo',Tag:'latest',Size:'52MB'}],
  volumes:[{Name:'data',Driver:'local'},{Name:'old',Driver:'local'}],
  networks:[{Name:'shared',ID:'net_id'},{Name:'host',ID:'host_id'}],files:['compose.yaml'],
  projects:[{Name:'demo',Status:'running(1)',ConfigFiles:'/unrelated/compose.yaml'}],
  containers:[{id:'c1',name:'site',service:'web',project:'demo',image:'demo',networks:['shared'],volumes:['data']}]
});

test('show exact Docker references and match actual container use in all four modes',()=>{
  const state=fixture();
  assert.equal(imageName({Repository:'<none>',Tag:'<none>',ID:'abc'}),'abc');
  assert.equal(imageName({Repository:'local:5100/my/app',Tag:'edge'}),'local:5100/my/app:edge');
  assert.equal(imageName({Repository:'a',Tag:'<none>',Digest:'sha256:abc'}),'a@sha256:abc');
  for(const mode of ['images','volumes','networks','compose']){
    assert.deepEqual(inventory(mode,state)[0].used,[state.containers[0]]);
  }
  assert.equal(inventory('volumes',state)[1].used.length,0);
});

// The mock only implements the browser primitives consumed by the public factory.
function screen(){
  const walk=node=>[node,...(node?.children||[]).flatMap(walk)];
  const el=(tag,css='',...children)=>{
    const node={
      tag,css,children:[],dataset:{},textContent:'',classList:{toggle(){}},
      append(...nodes){
        for(const n of nodes)if(n!=null) {
          if(typeof n==='object'){n.parentElement=this;this.children.push(n);}
          else this.textContent+=n;
        }
      },
      contains(child){return walk(this).includes(child);},
      replaceChildren(...nodes){this.children=[];this.append(...nodes);},
      querySelector(selector){
        if(selector==='input,select,textarea')return walk(this).find(n=>['input','textarea','select'].includes(n.tag));
        return null;
      },
      querySelectorAll(selector){return selector==='tbody tr'?walk(this).filter(n=>n.dataset.key):[];},
      setAttribute(){},focus(){},showModal(){this.open=true;},
      close(){this.open=false;this.onclose?.();},
      remove(){if(this.parentElement)this.parentElement.children=this.parentElement.children.filter(n=>n!==this);},
      get selectedOptions(){return this.children.filter(n=>n.value===this.value);}
    };
    node.append(...children);
    return node;
  };
  const body=el('body'), root=el('main');
  body.append(root);
  global.document={body};
  const calls=[],ui={
    el,t:en=>en,icon:name=>el('svg',name),state:fixture(),toast:()=>{},explain:e=>e.message,
    button:(icon,label,title,click,css)=>Object.assign(el('button',css,label),{title,click}),
    confirm:async()=>false,
    act:async(op,args)=>{calls.push({op,args,action:true});return {};},
    call:async(op,args)=>{calls.push({op,args});return {output:'test'};}
  };
  const controls=resources(ui);
  const find=(predicate,parent=body)=>walk(parent).find(predicate);
  const click=(title,parent)=>find(n=>n.title===title,parent).click();
  const field=name=>find(n=>n.name===name);
  return {find,click,field,controls,ui,calls,root};
}

test('run requires explicit review, hides environment values in review and rejects context changes',async()=>{
  const {controls,click,find,field,ui,calls}=screen();
  controls.run('demo:latest');
  field('env').value='KEY=unpublished';
  await click('Review');
  assert.ok(find(n=>n.textContent==='KEY'));
  assert.ok(!find(n=>n.textContent.includes('unpublished')));
  assert.equal(calls.length,0);
  ui.state.engine='other';
  await click('Run');
  assert.equal(calls.length,0);
  assert.match(find(n=>n.css==='br-alert').textContent,/changed/);
});

test('Compose never infers paths from external projects and does not issue implicit down',async()=>{
  const {controls,click,find,field,calls,root}=screen();
  controls.render('compose',root);
  await click('Manage');
  assert.equal(field('projectName').value,'demo');
  assert.equal(field('choice').value,'');
  await click('Review');
  assert.match(find(n=>n.css==='br-alert').textContent,/yaml/);
  field('choice').value='compose.yaml';
  field('action').value='down';field('action').onchange();
  await click('Review');
  assert.equal(calls.length,0);
  await click('Remove project');
  assert.deepEqual(calls,[{op:'compose_down',args:{file:'compose.yaml',projectName:'demo',confirmed:true},action:true}]);
});

test('Compose logs pass the chosen service and file without a mutation or inherited build flag',async()=>{
  const {controls,click,field,find,calls}=screen();
  controls.compose('app/stack.yml');
  field('action').value='logs';field('action').onchange();
  field('service').value='web';
  await click('Review');
  await click('View logs');
  assert.deepEqual(calls,[{op:'compose_logs',args:{file:'app/stack.yml',service:'web'}}]);
  assert.equal(find(n=>n.tag==='pre').textContent,'test');
});

test('only unused volumes have a delete action and canceled confirmation has no effect',async()=>{
  const {controls,click,find,root,calls,ui}=screen();
  controls.render('volumes',root);
  assert.equal(find(n=>n.title==='Remove',find(n=>n.dataset.key==='data')),undefined);
  await click('Remove');
  assert.equal(calls.length,0);
  ui.confirm=async()=>true;
  await click('Remove');
  assert.deepEqual(calls,[{op:'volume_remove',args:{name:'old',confirmed:true},action:true}]);
});

test('slow inspection cannot replace a later selection and returned metadata stays text',async()=>{
  const {controls,click,find,root,ui}=screen();
  let finish;
  ui.call=async(op,{id})=>{
    assert.equal(op,'inspect');
    return id==='old'?new Promise(r=>finish=r):{Mountpoint:'<img src=x />'};
  };
  controls.render('volumes',root);
  const late=click('old');
  await click('data');
  finish({Mountpoint:'stale'});
  await late;
  assert.equal(find(n=>n.textContent==='stale'),undefined);
  assert.ok(find(n=>n.textContent==='<img src=x />'));
  assert.equal(find(n=>n.tag==='img'),undefined);
});

test('network changes use the container ID and require a review',async()=>{
  const {controls,click,field,root,calls}=screen();
  controls.render('networks',root);
  await click('Disconnect Container');
  field('id').value='c1';
  await click('Review');
  assert.equal(calls.length,0);
  await click('Disconnect');
  assert.deepEqual(calls,[{op:'network_disconnect',args:{id:'c1',name:'shared'},action:true}]);
});

test('image and build actions send typed references only after review',async()=>{
  for(const [label,op,args] of [
    ['Build Image','image_build',{contextDir:'.',image:'test:1'}],
    ['Pull Image','image_pull',{image:'test:1'}],
    ['Tag Image','image_tag',{image:'demo:latest',tag:'test:1'}],
    ['Push Image','image_push',{image:'demo:latest',confirmed:true}],
  ]){
    const {controls,click,root,field,calls}=screen();
    controls.render('images',root);
    if(op==='image_build'||op==='image_pull'){
      await click(op==='image_build'?'Build':'Pull');
      field('image').value='test:1';
    }else{
      await click(op==='image_tag'?'Add Tag':'Push');
      if(op==='image_tag')field('tag').value='test:1';
    }
    await click('Review');
    assert.equal(calls.length,0);
    await click(label);
    assert.deepEqual(calls,[{op,args,action:true}]);
  }
});
