const {test} = require('node:test');
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const vm = require('node:vm');
const {parent,join,sorted,transfer} = require('./files.js');

const noop = () => {};
const file = (name,size) => ({name,dir:false,size,mtime:1});
const dir = name => ({name,dir:true});
const bytes = (n,size=n,eof=true) => ({data:Buffer.alloc(n,0xff).toString('base64'),size,eof});
const upload = (entry=file('a',0)) => ({remote:false,src:entry.name,dst:'/srv/'+entry.name,entry});

test('only pre-dispatch broker rejections can replay a transfer step',async()=>{
  const ops=[];
  await transfer(upload(),async op=>{
    ops.push(op);
    if(ops.length===1) throw Error('rate_limited');
    return bytes(0);
  },noop,noop);
  assert.deepEqual(ops,['local_read','local_read','write']);
  let writes=0;
  await assert.rejects(transfer(upload(),async op=>{
    if(op==='write'){writes++;throw Error('rate_limited');}
    return bytes(0);
  },noop,noop),/rate_limited/);
  assert.equal(writes,1);
});

test('directory roots and untrusted remote names stay on the correct side',()=>{
  assert.equal(parent('/'),'/');
  assert.equal(parent('/root'),'/');
  assert.equal(parent('src/main.rs'),'src');
  assert.equal(parent('src'),'');
  assert.equal(join('','src'),'src');
  assert.equal(join('/','Файл с пробелами'),'/Файл с пробелами');
  for(const name of ['', '.', '..', 'file/child','../hidden','\0','x\n','\ufffd'])
    assert.throws(()=>join('/srv',name),/invalid_path/);
});

test('sorting is stable, does not mutate the source, and always puts folders first',()=>{
  const rows=[file('alpha',1),dir('ALPHA'),file('aalpha',2),file('z',3)];
  const filtered=sorted(rows,'size',-1,' Alpha ');
  assert.deepEqual(filtered.map(f=>f.name),['ALPHA','aalpha','alpha']);
  assert.equal(rows[0].name,'alpha');
});

test('folder preflight rejects symlinks, unsafe children, canonical redirects and oversize trees before writes',async()=>{
  for(const [path,entries,code] of [
    ['/src',[{name:'linked',link:true}],/not_a_file/],
    ['/src',[file('../dest',0)],/invalid_path/],
    ['/elsewhere',[],/conflict/],
    ['/src',Array(4096).fill(file('x',1)),/limit_exceeded/],
  ]){
    const job={remote:true,src:'/src',dst:'dest',entry:dir('src')}, ops=[];
    await assert.rejects(transfer(job,async op=>{ops.push(op);return {path,entries};},noop,noop),code);
    assert.deepEqual(ops,['list']);
  }
});

test('nested upload includes empty directories and empty files and advances only after a write',async()=>{
  const ops=[],progress=[];
  const call=async(op,args)=>{
    ops.push([op,args.path,args.offset,args.last]);
    if(op==='local_list')return args.path==='src' ? [dir('docs'),file('empty',0),file('a',65537)] : [];
    if(op==='local_read')return args.path==='src/empty' ? bytes(0) :
      args.offset===0 ? bytes(65536,65537,false) : bytes(1,65537,true);
    if(op==='write')assert.equal(Buffer.from(args.data,'base64').length,args.path.endsWith('empty')?0:args.offset?1:65536);
  };
  await transfer(upload(dir('src')),call,noop,(got,total)=>progress.push([got,total]));
  assert.deepEqual(ops.filter(x=>x[0]==='mkdir').map(x=>x[1]),['/srv/src','/srv/src/docs']);
  assert.deepEqual(ops.filter(x=>x[0]==='write'),[
    ['write','/srv/src/empty',0,true],['write','/srv/src/a',0,false],['write','/srv/src/a',65536,true]]);
  assert.deepEqual(progress,[[0,65537],[65536,65537],[65537,65537]]);
});

test('download stages in the local project and cancels both endpoints on interruption',async()=>{
  const job={remote:true,entry:file('a',7),src:'/a',dst:'src/a'};
  const ops=[];
  let paused=false;
  const call=async(op,args)=>{
    ops.push([op,args.path]);
    if(op==='read')return bytes(3,7,false);
    if(op==='local_write')paused=true;
  };
  await assert.rejects(transfer(job,call,()=>{if(paused)throw Error('stopped');},noop),/stopped/);
  assert.deepEqual(ops,[['read','/a'],['local_write','src/a'],['cancel','/a'],['local_cancel','src/a']]);
});

test('source mutation and incorrect chunks cannot commit truncated data',async()=>{
  for(const part of [bytes(2,2),bytes(2,4),bytes(0,4,false),bytes(4,4,false),bytes(5,4)]){
    const ops=[];
    const call=async op=>{ops.push(op);return part;};
    await assert.rejects(transfer(upload(file('test',4)),call,noop,noop),/conflict/);
    assert.deepEqual(ops,['local_read','local_cancel','cancel']);
  }
});

test('queue waits for resume before reading and writing a chunk',async()=>{
  let resume;
  const ops=[];
  const blocker=new Promise(r=>resume=r);
  const transferJob=transfer(upload(),async op=>{ops.push(op);return bytes(0);},()=>blocker,noop);
  await new Promise(r=>setImmediate(r));
  assert.deepEqual(ops,[]);
  resume();
  await transferJob;
  assert.deepEqual(ops,['local_read','write']);
});

// Render with the same public surface used by the webview, without an SSH session.
async function editorHarness() {
  const s={token:'one',host:{id:'test',user:'dev',host:'demo',port:22,pin:'first',name:'Test'}};
  const calls=[];
  const el=(tag,style,...children)=>({
    tag,style,children,classList:{add:noop,toggle:noop},setAttribute:noop,querySelector:()=>null,
    replaceChildren(...children){this.children=children;},
    append(...children){this.children.push(...children);}
  });
  const P={
    el,icon:()=>el('icon'),button:(_,label,title,click)=>({tag:'button',label,click}),
    token:()=>s.token,host:()=>s.host,t:en=>en,toast:noop,confirm:async()=>false,
    error:e=>{throw e;},
    call:async(op,args)=>{
      calls.push({op,args});
      if(op==='local_list')return [];
      if(op==='list')return {path:args.path||'/src',entries:[file('a',3)]};
      if(op==='editor_open')return {text:'a\r\n',digest:'initial'};
      if(op==='editor_save'){
        if(s.conflict)throw Error('conflict');
        return {digest:'saved'};
      }
      assert.fail(op);
    }
  };
  const code=readFileSync(require.resolve('./files.js'),'utf8');
  const browser=vm.runInNewContext(code+'\nbrowserFiles',{P,TextEncoder});
  const root=el('root');
  const walk=node=>[node,...(node?.children||[]).flatMap(walk)];
  const find=key=>walk(root).find(n=>n?.tag===key || n?.label===key || n?.style===key);
  const mount=async()=>{
    browser.render(root);
    await new Promise(r=>setImmediate(r));
  };
  await mount();
  await find('pf-row pf-grid').ondblclick();
  const text=find('textarea');
  assert.equal(text.value,'a\n');
  assert.equal(browser.busy(),false);
  text.value='abc\n';text.oninput();
  assert.equal(browser.dirty(),true);
  return {browser,s,calls,find,mount};
}

test('a draft survives a lost connection to the same server, including its digest and line endings',async()=>{
  const {browser,s,calls,find,mount}=await editorHarness();
  browser.lost();
  assert.equal(browser.busy(),true);
  s.token='two';
  await mount();
  assert.equal(find('textarea').value,'abc\n');
  await find('Save').click();
  const {args}=calls.find(c=>c.op==='editor_save');
  assert.equal(args.text,'abc\r\n');
  assert.equal(args.digest,'initial');
  assert.equal(args.path,'/src/a');
  assert.equal(browser.busy(),false);
});

test('a conflict keeps the draft until explicit discard and never exposes it to a different endpoint',async()=>{
  const {browser,s,find,mount}=await editorHarness();
  s.conflict=true;
  await find('Save').click();
  assert.equal(find('Save').disabled,true);
  assert.ok(find('Save a Copy'));
  await find('Reload').click();
  await browser.open('/other');
  assert.equal(find('textarea').value,'abc\n');
  assert.equal(browser.cwd(),'/src');
  browser.lost();
  s.token='two';s.host.pin='rotated';
  await mount();
  assert.equal(find('textarea'),undefined);
  assert.equal(browser.busy(),false);
});
