// Optional browser test. No Docker daemon, SSH endpoint, workspace, or network.
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const {chromium}=require(process.env.BURAN_PLAYWRIGHT_PATH||'playwright');
const read=name=>fs.readFileSync(path.join(__dirname,name),'utf8');
const css=['../../strata/ui/fonts.css','style.css','hero.css','resources.css'].map(read).join('\n');
const js=['model.js','resources.js','terminal.js','links.js','app.js'].map(read).join('\n;\n');
const template=read('index.html').replace('<!--STYLE-->',()=>css)
  .replace('<!--ICONS-->',()=>read('../../pioneer/ui/icons.svg'))
  .replace('<!--RESOURCES-->',()=>read('icons.svg'))
  .replace('<!--SHUTTLE-->',()=>read('../../../port/preview/icons/pebble/buran.svg'));
function bridge(locale){
  const containers=['postgres','nginx','redis','custom'].map((name,i)=>({
    name,id:'abcd'[i].repeat(64),state:'running',image:name+':latest',project:'atlas',volumes:[],
    ports:[{host:[15432,8443,16379,32145][i],target:[5432,8443,6379,4137][i]+'/tcp',ip:'127.0.0.1'}]
  }));
  window.sent=[];
  window.jdeLinks={
    bind(host,handler){window.receive=handler;},
    send(target,type,data){window.sent.push({target,type,data});}
  };
  window.local=[];
  window.acquireVsCodeApi=()=>({postMessage(msg){
    if(msg.action==='buran_navigator')window.navigationSnapshot=msg;
    if(msg.action==='ready')window.postMessage({kind:'state',locale,buranNavigator:1,settings:{engine:'default',refresh:30}},'*');
    if(msg.action!=='buran')return;
    window.local.push(msg.operation);
    const result={engines:{},snapshot:{containers},stats:[],events:[],logs:{output:'hello'}}[msg.operation];
    window.postMessage({kind:'response',id:msg.id,result,ok:true},'*');
  }});
}
async function check(browser,locale,width){
  const page=await browser.newPage({viewport:{width,height:710},reducedMotion:'reduce'});
  page.setDefaultTimeout(3800);
  const errors=[];
  page.on('pageerror',error=>errors.push(String(error)));
  await page.route('**/*',route=>{errors.push(route.request().url());return route.abort();});
  const script='('+bridge.toString()+')("'+locale+'");\n'+js;
  await page.setContent(template.replace('<!--SCRIPT-->',()=>script));
  const service=n=>page.locator('.service').nth(n);
  const last=()=>page.evaluate(()=>sent.at(-1));
  const snap=async name=>{
    if(process.env.BURAN_SCREENSHOT_DIR)await page.screenshot({path:path.join(process.env.BURAN_SCREENSHOT_DIR,name+'-'+locale+'.png')});
  };
  const remote=(type,data)=>page.evaluate(event=>window.receive(event),{source:'pioneer',type,data});
  const ru=locale==='ru';
  await page.locator('.hero-actions .primary').click();
  await page.waitForFunction(()=>sent.length===1);
  assert.deepEqual(await last(),{target:'horizon',type:'open',data:{url:'https://127.0.0.1:8443/'}});
  await service(0).locator('.port').click();
  await snap('port');
  assert.doesNotMatch(await page.locator('dialog[open]').textContent(),/Horizon|browser|браузер/i);
  await page.locator('dialog[open] .choices button').first().click();
  await page.waitForFunction(()=>sent.length===2);
  assert.deepEqual(await last(),{target:'kepler',type:'connection',data:{host:'127.0.0.1',name:'postgres',port:15432,engine:'postgres'}});
  await service(2).locator('.port').click();
  assert.doesNotMatch(await page.locator('dialog[open]').textContent(),/Horizon|browser|браузер/i);
  await page.locator('dialog[open] .choices button').first().click();
  await page.waitForFunction(()=>sent.length===3);
  assert.equal((await last()).target,'hubble');
  await service(3).locator('.port').click();
  const protocols=page.locator('dialog[open] .choices button').filter({hasText:'Horizon'});
  assert.equal(await protocols.count(),2);
  await protocols.filter({hasText:'HTTPS'}).click();
  await page.waitForFunction(()=>sent.length===4);
  assert.deepEqual(await last(),{target:'horizon',type:'open',data:{url:'https://127.0.0.1:32145/'}});
  await service(1).locator('.tools button').last().click();
  await page.locator('dialog[open] button').filter({hasText:'Mission'}).click();
  const link=await last();
  assert.equal(link.target,'mission');
  await page.evaluate(data=>window.receive({source:'mission',type:'resource',data}),link.data);
  await page.locator('.chosen .name').filter({hasText:'nginx'}).waitFor();
  const session='b'.repeat(32),item={id:'a'.repeat(64),name:'atlas-api',state:'running',image:'api:latest',status:'Up'};
  await remote('docker',{session,name:'Atlas'});
  assert.equal(await page.evaluate(()=>window.navigationSnapshot.remoteDocker),true);
  assert.equal((await last()).data.op,'list');
  await remote('dockerResult',{session,id:(await last()).data.id,ok:true,containers:[item]});
  await page.locator('#remote .name').click();
  assert.equal((await last()).data.op,'logs');
  await remote('dockerResult',{session,id:(await last()).data.id,ok:true,logs:'<em>remote</em>'});
  assert.equal(await page.locator('#remote .logs').textContent(),'<em>remote</em>');
  assert.ok(await page.locator('#view').isHidden());
  await snap('remote');
  await page.locator('#remote .name').click();
  const error=ru?'Отклонено <b>Docker</b>':'Denied by <b>Docker</b>';
  await remote('dockerResult',{session,id:(await last()).data.id,ok:false,error});
  assert.equal(await page.locator('#remote .red').textContent(),error);
  const stop=page.locator('#remote').getByRole('button',{name:ru?'Остановить':'Stop',exact:true});
  await stop.click();
  await page.keyboard.press('Escape');
  assert.equal((await last()).data.op,'logs');
  await stop.click();
  await page.locator('dialog[open] .foot .danger').click();
  await page.waitForFunction(()=>sent.at(-1).data.op==='stop');
  const request=await last();
  assert.equal(request.data.op,'stop');
  const snapshots=await page.evaluate(()=>local.filter(op=>op==='snapshot').length);
  await remote('dockerClosed',{session});
  assert.match(await page.locator('#remote [role=alert]').textContent(),ru?/могла выполниться/:/may have run/);
  await remote('dockerResult',{session,id:request.data.id,ok:true});
  assert.equal(await page.locator('#remote .service').count(),0);
  assert.ok(await page.locator('#view').isHidden());
  await page.locator('#remote .outline').click();
  await page.waitForFunction(n=>!document.querySelector('#view').inert&&local.filter(op=>op==='snapshot').length>n,snapshots);
  await remote('dockerResult',{session,id:request.data.id,ok:true});
  assert.deepEqual(await last(),request);
  assert.ok(await page.locator('#view').isVisible());
  assert.equal(await page.evaluate(()=>window.navigationSnapshot.remoteDocker),undefined);
  assert.ok(await page.locator('#notice').isHidden());
  assert.deepEqual(await page.evaluate(()=>local.filter(op=>!['engines','snapshot','stats','events','logs'].includes(op))),[]);
  assert.deepEqual(errors,[]);
  await page.close();
}
(async()=>{
  const browser=await chromium.launch({executablePath:process.env.BURAN_CHROMIUM,headless:true});
  try {await check(browser,'ru',960);await check(browser,'en',520);}
  finally {await browser.close();}
  console.log('Buran handoffs passed in Russian and English');
})().catch(err=>{console.error(err);process.exitCode=1;});
