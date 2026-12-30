// Offline module handoffs. No database or Keychain permissions are required.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {chromium} = require(process.env.NEXUS_PW || 'playwright');
const read = file => fs.readFileSync(path.join(__dirname, '../ui', file), 'utf8');
const scripts = ['parser','documents','query','redis','navigation','app'].map(n=>read(n+'.js')).join('\n;\n');
const html = read('index.html').replace('<!--ICONS-->',read('icons.svg'))
  .replace('<!--STYLE-->',['style','documents','query','redis'].map(n=>read(n+'.css')).join('\n'))
  .replace('<!--HUBBLE-->',read('../../../port/preview/icons/pebble/nexus.svg'))
  .replace('<!--MONGO-->',Buffer.from(read('mongodb.svg')).toString('base64'))
  .replace('<!--REDIS-->',Buffer.from(read('redis.svg')).toString('base64'))
  .replace('<!--SCRIPT-->',()=>scripts);

async function check(browser,locale){
  const page=await browser.newPage({viewport:{width:960,height:680}});
  const errors=[];
  page.on('pageerror',err=>errors.push(err.message));
  page.setDefaultTimeout(3000);
  await page.evaluate(lang=>{
    const config={engine:'mongo',name:'Orders',id:'local-1',host:'private',username:'private'};
    const query={at:365,name:'Detail',database:'store',collection:'products',code:'db.products.find({private:true})'};
    window.calls=[];
    window.jdeLinks={
      bind(host,read){window.receive=read;},
      send(target,type,data){window.sent={target,type,data};}
    };
    window.acquireVsCodeApi=()=>({postMessage:m=>{
      window.calls.push(m.action);
      if(m.action==='ready')window.dispatchEvent(new MessageEvent('message',{data:{
        kind:'state',locale:lang,state:{connections:[config],saved:[query]}
      }}));
    }});
  },locale);
  await page.setContent(html);
  const deliver=msg=>page.evaluate(m=>window.receive(m),msg);
  const incoming=(engine,host='127.0.0.1')=>deliver({source:'buran',type:'connection',data:{
    engine,host,port:41099,name:'test-cache',readOnly:false,password:'private',id:'local-1'
  }});
  await incoming('mongodb','other');
  assert.equal(await page.locator('dialog').isVisible(),false);
  for(const engine of ['mongodb','redis']){
    await incoming(engine);
    assert.equal(await page.locator('[name=host]').inputValue(),'127.0.0.1');
    assert.equal(await page.locator('[name=port]').inputValue(),'41099');
    assert.equal(await page.locator('[name=readOnly]').isChecked(),true);
    assert.equal(await page.locator('[name=password]').inputValue(),'');
    assert.equal(await page.locator('[name=database]').inputValue(),engine==='redis'?'0':'');
    await page.locator('[name=name]').fill('Keep me');
    await incoming(engine);
    assert.equal(await page.locator('[name=name]').inputValue(),'Keep me');
    await page.keyboard.press('Escape');
  }
  for(const [type,id,label] of [['connection','local-1','Orders'],['query','365','Detail']]){
    const ref={type,id,label:'MongoDB · '+label};
    await deliver({source:'mission',type:'resource',data:ref});
    assert.ok((await page.locator('dialog').innerText()).includes(label));
    if(type==='query'){
      assert.match(await page.locator('dialog pre').textContent(),/private/);
      assert.match(await page.locator('dialog').innerText(),/Last saved|Последнее сохранение/);
      await page.keyboard.press('Escape');
      await page.locator('.nx-saved .tool').click();
    }
    await page.locator('dialog [title*="Mission"]').click();
    assert.deepEqual(await page.evaluate(()=>window.sent),{target:'mission',type:'attach',data:ref});
  }
  await deliver({source:'mission',type:'resource',data:{type:'query',id:'gone'}});
  assert.match(await page.locator('dialog').innerText(),/Query Unavailable|Запрос недоступен/);
  assert.equal(await page.locator('dialog pre').count(),0);
  await page.locator('dialog footer .primary').click();
  await page.locator('dialog .nx-menu button').first().click();
  assert.deepEqual(await page.evaluate(()=>window.sent),{target:'mission',type:'attach',data:{
    type:'query',id:'365',label:'MongoDB · Detail'
  }});
  assert.equal(await page.locator('dialog').isVisible(),false);
  assert.deepEqual(await page.evaluate(()=>window.calls),['ready']);
  assert.deepEqual(errors,[]);
  await page.close();
}

(async()=>{
  const browser=await chromium.launch({executablePath:process.env.NEXUS_CHROME,headless:true});
  try{
    for(const locale of ['en','ru'])await check(browser,locale);
    console.log('Hubble connection drafts and task links passed in English and Russian');
  }finally{await browser.close();}
})().catch(err=>{console.error(err);process.exitCode=1;});
