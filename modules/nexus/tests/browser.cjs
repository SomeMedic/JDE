// Launch via isolated.py with Playwright, mongosh and redis-cli already installed.
// Drive the real module protocol. Only the IDE's storage and webview bridge are emulated.
'use strict';
const fs = require('node:fs');
const {join,resolve} = require('node:path');
const assert = require('node:assert/strict');
const {execFileSync,spawn} = require('node:child_process');
const readline = require('node:readline');
const {chromium} = require(process.env.NEXUS_PW || 'playwright');
const {NEXUS_DISPOSABLE:root,NEXUS_MONGO_PORT:port,NEXUS_REDIS_PORT:redis,NEXUS_OUT:out} = process.env;
assert(root && port && redis && fs.existsSync(join(root,'MONGO.log')), 'Run using isolated.py');
const password = require('node:crypto').randomBytes(16).toString('hex');
const mongo = code => {
  const cmd = process.env.NEXUS_MONGOSH ? [process.execPath,process.env.NEXUS_MONGOSH] : ['mongosh'];
  execFileSync(cmd[0],[...cmd.slice(1),'--norc','--quiet','--host','127.0.0.1','--port',port,'--eval',code],
    {env:{...process.env,HOME:root,MONGOSH_DISABLE_TELEMETRY:'1',NEXUS_TEST_PASSWORD:password}});
};
mongo('const d=db.getSiblingDB("kepler");'+
 'db.getSiblingDB("admin").createUser({user:"tester",pwd:process.env.NEXUS_TEST_PASSWORD,roles:[{role:"readWrite",db:"kepler"}]});'+
 'for (const name of ["events","products","payments","sessions"]) d.createCollection(name);'+
 'd.orders.insertMany(Array.from({length:72},(_,i)=>({orderNo:1051-i,customer:["Emma Hill","Sophia Brooks","Noah Lee","Alex Kim","Olivia Brown"][i%5],'+
 'status:i%5?"paid":"pending",city:["Oslo","Lisbon","Berlin","London","Tokyo","Boston","Madrid"][i%7],'+
 'total:2100+((i*1049)%12000),currency:"EUR",items:[{sku:"KB-65",qty:2,price:1050}],delivery:{type:"courier",cost:0},createdAt:new Date(1767718800000-i*60000)})))');
execFileSync('redis-cli',['-h','127.0.0.1','-p',redis,'HSET','cart:42','product','Keyboard','qty','2']);
execFileSync('redis-cli',['-h','127.0.0.1','-p',redis,'SET','session:42','active','EX','600']);
assert.equal(execFileSync('redis-cli',['-h','127.0.0.1','-p',redis,'-x','ACL','SETUSER','tester','on','~*','+@read','+@write','+@scripting','+@transaction','+ping','+info','+select','+client|setinfo'],{input:'>'+password,encoding:'utf8'}).trim(),'OK');
const script = process.env.JDE_NEXUS_BIN;
const locale = process.env.NEXUS_LOCALE || 'ru';
const native = process.env.NEXUS_NAVIGATOR === 'native';
let navigation;
const child = spawn(script,[],{stdio:['pipe','pipe','inherit']});
const send = data => child.stdin.write(JSON.stringify(data)+'\n');
const frames = readline.createInterface({input:child.stdout});
let html, stored, page, browser;
const errors = [], operations=[];
frames.on('line',line=>{
  const frame=JSON.parse(line);
  if(frame.type==='ready'){
    send({type:'invoke',command:'open',args:{},settings:{},locale}); return;
  }
  assert.equal(frame.type,'call');
  const req=frame.request;
  if(req.type==='open_view')html=req.html;
  else if(req.type==='store')stored=req.value;
  else if(req.type==='post_message'){
    const msg=req.message;
    if(native&&msg.kind==='state')msg.nexusNavigator=1;
    if(msg.kind==='response'&&!msg.ok) errors.push(msg.error);
    page.evaluate(data=>window.dispatchEvent(new MessageEvent('message',{data})),msg).catch(e=>errors.push(e.message));
  }else assert.equal(req.type,'load');
  send({type:'reply',id:frame.id,result:{Ok:req.type==='load'?stored||null:null}});
});
const find=s=>page.locator(s).first();
const click=s=>find(s).click();
const wait=s=>find(s).waitFor({state:'visible'});
async function shot(name){
  await page.evaluate(()=>document.fonts.ready);
  await page.waitForTimeout(150);
  const missing = await page.evaluate(()=>[...document.querySelectorAll('use')].filter(u=>!document.querySelector(u.getAttribute('href'))).map(x=>x.getAttribute('href')));
  assert.deepEqual(missing,[]);
  if(out)await page.screenshot({path:join(out,locale+'-'+name+'.png')});
}
async function theme(id){
  const t=require(resolve(__dirname,'../../../port/preview/themes/'+id+'.json'));
  await page.evaluate(({type,colors})=>{
    document.body.className='vscode-'+type;
    for(const [key,value] of Object.entries(colors)){
      document.documentElement.style.setProperty('--vscode-'+key.replaceAll('.','-'),value);
    }
  },t);
}
async function navigate(action){
  const data={kind:'nexus_navigation',revision:navigation.revision,...action};
  await page.evaluate(data=>window.dispatchEvent(new MessageEvent('message',{data})),data);
}
async function selectCollection(label){
  if(!native)return click('.nx-tree[title="'+label+'"]');
  const selected=()=>navigation?.rows.findIndex(r=>r.kind==='collection'&&r.label===label)??-1;
  for(let i=0;selected()<0&&i<100;i++)await page.waitForTimeout(40);
  assert(selected()>=0);
  await navigate({row:selected()});
}
async function connect(engine){
  if(native)await navigate({tool:'add'});
  else await click('.nx-heading button');
  await click('.engines button:nth-child('+(engine==='mongo'?1:2)+')');
  assert.equal(await find('[name=readOnly]').isChecked(),true);
  await find('[name=port]').fill(engine==='mongo'?port:redis);
  await find('[name=username]').fill('tester');
  await find('[name=password]').fill(password);
  if(engine==='mongo'){
    await find('[name=name]').fill('MongoDB · Dev');
    await find('[name=database]').fill('kepler');
  }
  await find('[name=readOnly]').uncheck();
  await click('#modal footer button:first-of-type');
  await page.waitForFunction(()=>document.querySelector('.form-message')?.textContent.includes(' · '));
  await shot(engine+'-connect');
  await click('#modal footer .primary');
  await page.locator('#modal').waitFor({state:'hidden'});
}
async function main(){
  send({type:'hello',protocol:1,permissions:['interactive','outbound','secrets']});
  browser=await chromium.launch({executablePath:process.env.NEXUS_CHROME,headless:true,
    args:['--disable-background-networking','--disable-sync','--no-default-browser-check']});
  page=await browser.newPage({viewport:{width:1380,height:805}});
  page.setDefaultTimeout(5000);
  page.on('pageerror',err=>errors.push(err.message));
  page.on('console',msg=>{if(msg.type()==='error')errors.push(msg.text().slice(0,200))});
  await page.exposeFunction('sendToModule',message=>{
    if(message.action==='nexus_navigator'){
      assert(native);
      assert(!JSON.stringify(message).includes(password));
      assert(!navigation||message.revision>navigation.revision);
      navigation=message;
      return;
    }
    if(message.action==='nexus')operations.push(message.operation);
    send({type:'input',message});
  });
  await page.evaluate(()=>window.acquireVsCodeApi=()=>({postMessage:m=>window.sendToModule(m)}));
  for(let i=0;!html&&i<150;i++)await page.waitForTimeout(30);
  assert(html&&html.length<800*1024);
  await page.setContent(html);
  await theme('D1');
  await wait('.nx-empty .primary');
  await shot('welcome');
  if(native){
    assert(navigation);
    assert(!await find('#navigator').isVisible());
    assert(!await find('#modes').isVisible());
    await navigate({tool:'add',revision:0});
    assert(!await find('#modal').isVisible());
  }
  await connect('mongo');
  if(!native)await wait('.nx-tree[title="orders"]');
  await selectCollection('orders');
  await wait('.nd-table tbody tr');
  await click('.nd-table tbody tr:nth-child(4)');
  await wait('.nd-member');
  await shot('inspector');
  await click('.nd-right-head button');
  const editor = find('.nd-document-input');
  const original = JSON.parse(await editor.inputValue());
  original.customer='Updated';
  await editor.fill(JSON.stringify(original,null,2));
  await click('#modal footer .primary');
  await wait('.nx-diff .inserted');
  await shot('review');
  await click('#modal footer button:first-of-type');
  await wait('.nd-document-input');
  assert.equal(JSON.parse(await editor.inputValue()).customer,'Updated');
  assert(!operations.includes('apply'));
  await click('#modal footer .primary');
  await wait('.nx-diff .inserted');
  await click('#modal footer .primary');
  await wait('.nd-table td:has-text("Updated")');
  await find('.nd-filter-value').fill('{total:{$gte:5000}}');
  await find('.nd-filter-value').press('Enter');
  await page.waitForFunction(()=>document.querySelector('.nd-table tbody tr')?.innerText.includes('1048'));
  for(const mode of ['indexes','schema','stats']){
    await click('[data-mode='+mode+']');
    await page.waitForTimeout(250);
    await shot(mode);
  }
  await click('[data-mode=console]');
  await find('.nq-text').fill('db.orders.aggregate([\n  {$match:{status:"paid"}},\n  {$group:{_id:"$city",orders:{$sum:1},revenue:{$sum:"$total"}}},\n  {$sort:{revenue:-1}},\n  {$limit:8}\n])');
  await click('.nq-tools .primary');
  await wait('.nq-table');
  await wait('.nq-chart');
  await shot('console');
  const draft=await find('.nq-text').inputValue();
  await click('.nq-tools [title*="Builder"],.nq-tools [title*="конструктор"]');
  await wait('.nq-toggle');
  assert.equal(await page.locator('.nq-toggle').count(),4);
  await page.locator('.nq-toggle').nth(1).click();
  await click('.nq-tools .primary');
  await wait('.nq-card');
  await shot('builder');
  for (const [id,width] of [['A1',1050],['I1',1250],['J1',880],['E1',680],['D1',1380]]){
    await theme(id);
    await page.setViewportSize({width,height:720});
    await shot(id);
  }
  await selectCollection('events');
  await click('[data-mode=console]');
  assert.notEqual(await find('.nq-text').inputValue(),draft);
  await selectCollection('orders');
  await click('[data-mode=console]');
  assert.equal(await find('.nq-text').inputValue(),draft);
  assert.equal(operations.filter(op=>op==='discard_review').length,1);
  assert.equal(operations.filter(op=>op==='apply').length,1);
  await connect('redis');
  await wait('.rx-key');
  if(native){
    assert.equal(navigation.engine,'redis');
    assert(navigation.rows.some(row=>row.kind==='redis'&&row.live));
    assert(!navigation.rows.some(row=>row.kind==='saved'));
  }
  await click('.rx-key:has-text("session:42")');
  await wait('.rx-keyname');
  await shot('keys');
  const checkRedis=cmd=>execFileSync('redis-cli',['-h','127.0.0.1','-p',redis,'--raw',cmd,'session:42'],{encoding:'utf8'}).trim();
  const expires=checkRedis('PEXPIRETIME');
  assert(Number(expires)>0);
  await click('.rx-edit');
  await find('textarea.rx-string').fill('updated');
  await click('.rx-foot .primary');
  await wait('.nx-diff .inserted');
  await shot('redis-review');
  assert(!/ttlMs|expiresAtMs|"collection"/.test(await find('.nx-diff').innerText()));
  await click('#modal footer .primary');
  await wait('.rx-keyname');
  await wait('.rx-edit');
  assert.equal(checkRedis('GET'),'updated');
  assert.equal(checkRedis('PEXPIRETIME'),expires);
  await click('[data-mode=redis_stats]');
  await page.waitForTimeout(300);
  await shot('redis-stats');
  await page.evaluate(()=>window.dispatchEvent(new MessageEvent('message',{data:{kind:'notice',body:'Exported'}})));
  assert.equal(await find('#notice').innerText(),'Exported');
  assert(!JSON.stringify(stored).includes(password));
  assert.deepEqual(errors,[]);
  for (const op of ['test','connect','collections','find','review','apply','indexes','schema','stats','aggregate','scan','redis_get','redis_stats'])assert(operations.includes(op),op);
  console.log(locale,operations.join(', '));
}
main().catch(async err=>{
  console.error(err,errors,operations);
  if(page&&out)await page.screenshot({path:join(out,'failure.png')});
  process.exitCode=1;
}).finally(async()=>{child.kill();await browser?.close()});
