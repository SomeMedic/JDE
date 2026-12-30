// Optional browser smoke test against the offline module document. The bridge and
// server data are fixtures. tests/isolated.py exercises the actual transports.
const fs = require('node:fs'), path = require('node:path'), assert = require('node:assert/strict');
const root=path.resolve(__dirname,'../../..'), out=process.env.PIONEER_SNAPSHOTS;
const {html:template,fontCss}=require('./template.cjs');
let html=template;
console.log('Template bytes',Buffer.byteLength(html));
assert(Buffer.byteLength(html)<=640*1024);
html=html.replace('<!--CSP-->',fs.readFileSync(path.join(root,'native/crates/app/src/workbench/jde_modules/panel_csp.html'),'utf8'));
function bridge({locale,native,links,fontCss}){
  const emit=data=>window.dispatchEvent(new MessageEvent('message',{data}));
  const servers=['atlas-dev','atlas-stage','cache-dev','atlas-web','atlas-db'].map((name,i)=>({
    id:name,name,group:i<3?'Development':'Production',protected:i>2,platform:'server',host:name,user:'dev',port:22,
    projects:['/srv/atlas','/srv/atlas-web','/opt/gateway'].map((path,i)=>({path,at:Date.now()-i*86400000})),
    favorites:[],saved:true,forwards:[{name:'Atlas API',host:'localhost',port:8080,localPort:8080,id:'one'}]
  }));
  let session, sample=0;
  if(links){
    window.sent=[];
    window.commands=[];
    window.jdeLinks={
      bind:(_,fn)=>window.deliver=fn,
      send:(target,type,data)=>window.sent.push({target,type,data})
    };
  }
  const entries=['config','migrations','public','src','tests','Cargo.lock','Cargo.toml','Dockerfile','README.md'].map((name,i)=>({name,dir:i<5,mtime:1688502000,size:400+i}));
  window.acquireVsCodeApi=()=>({postMessage:({id,action,operation,args,rows,revision})=>{
    if(action==='ready')return emit({kind:'state',servers,locale,fontCss,pioneerNavigator:native?1:0});
    if(action==='pioneer_navigator'){window.rows=rows;window.revision=revision;return}
    let result=null;
    switch(operation){
      case 'login': session=id;result={session};break;
      case 'docker_share':case 'docker_revoke':case 'docker':
        window.commands.push({operation,args});
        if(operation==='docker'&&window.delayDocker&&args.id===2){
          window.releaseDocker=()=>emit({kind:'response',id,ok:true,result:{}});
          return;
        }
        if(operation==='docker')result={containers:[]};
        break;
      case 'remote_stats': {
        const n=sample++;
        const memoryUsed=3435973836+Math.round(Math.sin(n/2)*360000000);
        result={cpu:22+Math.round(Math.sin(n*1.5)*6+Math.cos(n*2.4)*8),memory:memoryUsed/8589934592*100,memoryUsed,memoryTotal:8589934592,network:Math.round(1950000+Math.cos(n)*650000+Math.sin(n*1.7)*550000),os:'Ubuntu 24.04 LTS',latency:24};break;
      }
      case 'local_list':result=entries;break;
      case 'list':result={entries,path:args.path||'/srv/atlas'};break;
      case 'editor_open':result={text:'[package]\nname = "atlas"',digest:'initial'};break;
      case 'editor_save':return emit({kind:'response',id,ok:false,error:'conflict'});
      case 'probe':result='SHA256:'+'A'.repeat(43);break;
      case 'save_server':result=servers.map(s=>s.id===args.config.id?args.config:s);break;
      case 'shell_open':
        result={id:args.id};
        setTimeout(()=>emit({kind:'output',id:args.id,session,data:btoa('\x1b[32mdev@atlas-dev\x1b[0m /srv/atlas $ cargo test\r\nrunning 3 tests\r\n\r\ntest result: \x1b[32mok\x1b[0m. 3 passed\r\n\r\ndev@atlas-dev $ ')}),10);break;
      case 'forwards':result=servers[0].forwards;break;
    }
    emit({kind:'response',id,ok:true,result});
  }});
  window.interrupt=()=>emit({kind:'offline',session});
  window.refresh=()=>emit({kind:'pioneer_navigation',tool:'refresh',revision:window.revision});
}
// Run the same document in the system web renderer. The page has no network
// access and reports its own assertions via the title of an offscreen view.
function checkWebKit() {
  let failed=false;
  function fail(message) {
    failed=true;
    document.title='FAIL '+message;
  }
  addEventListener('error',e=>fail(e.message+' L'+e.lineno));
  addEventListener('unhandledrejection',e=>fail(String(e.reason)));
  addEventListener('DOMContentLoaded',async()=>{
    const wait=async selector=>{
      if(!failed)document.title='waiting for '+selector;
      for(let i=0;i<50;++i){
        if(failed)throw Error('page error');
        const el=document.querySelector(selector);
        if(el)return el;
        await new Promise(r=>setTimeout(r,50));
      }
      throw Error(selector+' missing');
    };
    try {
      const tab=i=>document.querySelectorAll('.nav-tabs button')[i].click();
      (await wait('.hero .primary')).click();
      await wait('.metrics');
      if(!window.rows.some(r=>r.live))throw Error('no active row');
      tab(1);
      await wait('.xterm-screen');
      await wait('.pt-dock .pt-port-name');
      tab(2);
      await wait('.pf-remote .pf-row');
      await wait('.pf-side:not(.pf-remote) .pf-row');
      tab(3);
      await wait('.pt-ports .pt-port-name');
      if(!failed)document.title='OK '+document.documentElement.lang+' SSH navigation, terminal, both file panes, ports';
    }catch(e){if(!failed)fail(String(e))}
  });
}
(async()=>{
  if(process.argv.includes('--webkit')){
    const {execFileSync}=require('node:child_process');
    for(const locale of ['ru','en']){
      const init='('+bridge.toString()+')('+JSON.stringify({locale,native:true,fontCss})+');('+checkWebKit.toString()+')();';
      const input=html.replace('<script nonce="JDE_NONCE">',tag=>tag+init);
      const report=execFileSync('/usr/bin/osascript', ['-l','JavaScript',path.join(__dirname,'webkit.jxa')],{
        input,encoding:'utf8',timeout:25000
      });
      assert(report.startsWith('OK '+locale+' '),report);
      console.log(report.trim());
    }
    return;
  }
  const {chromium}=require('playwright');
  const browser=await chromium.launch({headless:true,executablePath:process.env.BROWSER_BIN||chromium.executablePath()});
  try{
    for(const locale of ['ru','en']){
      const ru=locale==='ru',page=await browser.newPage({viewport:{width:1248,height:840}});
      const errors=[];
      page.on('pageerror',e=>{errors.push(e.message);console.error(e)});
      page.on('console',e=>{if(e.type()==='error')errors.push(e.text())});
      page.setDefaultTimeout(3400);
      const capture=async name=>{
        await page.evaluate(()=>document.fonts.ready);
        await page.waitForTimeout(120);
        const clip=await page.evaluate(()=>[...document.querySelectorAll('main,#view,.mount,.dashboard,.pt-terminal,.pf,.pf-panes')].filter(e=>e.scrollWidth>e.clientWidth+2).map(e=>[e.className||e.tagName,e.scrollWidth,e.clientWidth]));
        if(out)await page.screenshot({path:path.join(out,locale+'-'+name+'.png')});
        assert.deepEqual(clip,[],name);
      };
      await page.evaluate(bridge,{locale,native:true,links:true,fontCss});
      await page.setContent(html);
      await page.waitForSelector('.hero');
      assert.equal(await page.evaluate(()=>document.fonts.size),3);
      await page.locator('nav button[title="'+(ru?'Новое подключение':'New connection')+'"]').click();
      await capture('new');
      await page.setViewportSize({width:480,height:410});
      await page.evaluate(()=>document.documentElement.style.setProperty('--vscode-font-size','20px'));
      const last=page.locator('#dialog input').last();
      await page.locator('#dialog input').nth(-2).focus();
      await page.keyboard.press('Tab');
      assert(await last.evaluate(field=>{
        const dialog=field.closest('dialog'),frame=dialog.getBoundingClientRect();
        const label=field.closest('label').getBoundingClientRect();
        return document.activeElement===field&&label.top>=frame.top&&label.bottom<=frame.bottom
          &&dialog.scrollWidth<=dialog.clientWidth;
      }),'last field, including its label, fits the scrolled dialog');
      await page.keyboard.press('Escape');
      await page.locator('.hero button[title*="Mission"]').click();
      assert.deepEqual(await page.evaluate(()=>window.sent.pop()),{
        target:'mission',type:'attach',data:{type:'server',id:'atlas-dev',label:'atlas-dev'}
      });
      await page.evaluate(()=>window.deliver({source:'mission',type:'resource',data:{type:'server',id:'atlas-stage'}}));
      assert.equal(await page.locator('.hero h1').textContent(),'atlas-stage');
      assert.equal(await page.locator('.metrics').count(),0);
      await page.evaluate(()=>window.deliver({source:'mission',type:'resource',data:{type:'server',id:'atlas-dev'}}));
      await page.locator('.hero .primary').click();
      await page.waitForSelector('.metrics');
      await page.locator('.nav-tabs button').first().focus();
      for(const [key,index] of [['ArrowRight',1],['End',3],['Home',0],['ArrowLeft',3]]){
        await page.keyboard.press(key);
        const focused=page.locator('.nav-tabs button').nth(index);
        const title=await focused.getAttribute('title');
        assert(title);
        assert.equal(await focused.getAttribute('aria-label'),title);
        assert(await focused.evaluate(b=>b===document.activeElement));
        assert.equal(await page.locator('.key-hint:visible').textContent(),title);
      }
      assert.equal(await page.locator('.metrics').count(),1,'focus alone cannot open a terminal');
      await page.keyboard.press('Enter');
      await page.waitForSelector('.pt-ports');
      assert(await page.locator('.nav-tabs .picked').evaluate(b=>b===document.activeElement));
      await page.keyboard.press('Home');
      await page.keyboard.press('Enter');
      await page.waitForSelector('.metrics');
      await page.keyboard.press('Escape');
      assert.equal(await page.locator('.key-hint:visible').count(),0);
      await page.evaluate(()=>document.documentElement.style.removeProperty('--vscode-font-size'));
      await page.setViewportSize({width:1248,height:840});
      const share=page.locator('.hero button',{hasText:'Buran'});
      assert.equal(await share.locator('svg title').textContent(),'Buran · Shuttle');
      await share.click();
      await page.keyboard.press('Escape');
      assert.equal(await page.evaluate(()=>window.commands.length),0);
      await share.click();
      await page.locator('#dialog button.primary').click();
      await page.waitForFunction(()=>window.sent.length===1);
      await page.evaluate(async()=>{
        const {session}=window.sent[0].data;
        const dispatch=(source,token)=>window.deliver({source,type:'dockerRequest',data:{session:token,id:1,op:'list',container:''}});
        await dispatch('mission',session);
        await dispatch('buran','stale');
        await dispatch('buran',session);
        await dispatch('buran',session);
        window.delayDocker=true;
        const change=id=>window.deliver({source:'buran',type:'dockerRequest',data:{
          session,id,op:'pause',container:'a'.repeat(64)
        }});
        const pending=change(2);
        await change(3);
        await window.deliver({source:'buran',type:'dockerClosed',data:{session}});
        window.releaseDocker();
        await pending;
        window.delayDocker=false;
        await dispatch('buran',session);
      });
      const {sent,commands}=await page.evaluate(()=>({sent:window.sent,commands:window.commands}));
      const grant=sent[0].data.session;
      assert.deepEqual(sent[0],{target:'buran',type:'docker',data:{name:'atlas-dev',session:grant}});
      assert.match(grant,/^[a-f0-9]{32}$/);
      assert.notEqual(grant,commands[0].args.session);
      assert.deepEqual(commands.map(call=>call.operation),['docker_share','docker','docker','docker_revoke']);
      assert.deepEqual(commands.filter(call=>call.operation==='docker').map(call=>call.args.op),['list','pause']);
      assert.deepEqual(sent[1],{target:'buran',type:'dockerResult',data:{session:grant,id:1,ok:true,containers:[]}});
      assert.equal(sent.length,2);
      await share.click();
      await page.locator('#dialog button.primary').click();
      await page.waitForFunction(()=>window.sent.length===3);
      assert.notEqual(await page.evaluate(()=>window.sent[2].data.session),grant);
      for(let i=0;i<29;i++)await page.evaluate(()=>window.refresh());
      await page.waitForFunction(()=>document.querySelector('#metric-cpu svg:not(.icon) path')?.getAttribute('d').split('L').length>=30);
      await capture('overview');
      assert(await page.evaluate(()=>window.rows.some(r=>r.live&&r.selected)));
      const tab=i=>page.locator('.nav-tabs button').nth(i).click();
      await tab(1);await page.waitForSelector('.xterm');await capture('terminal');
      assert(await page.evaluate(()=>getComputedStyle(document.querySelector('.xterm-viewport')).backgroundColor===getComputedStyle(document.querySelector('.pt-terminal')).backgroundColor));
      await tab(3);await capture('ports');
      await tab(2);
      await page.waitForSelector('.pf-remote .pf-row');
      await capture('files');
      await page.locator('.pf-remote .pf-row',{hasText:'Cargo.toml'}).dblclick();
      await page.waitForSelector('.pf-text');
      await page.locator('.pf-text').fill('draft');
      await page.locator('.pf-text').press('Control+s');
      await page.waitForSelector('.pf-conflict');
      await capture('conflict');
      await page.evaluate(()=>window.interrupt());
      await page.waitForSelector('.hero .primary');
      await page.waitForFunction(()=>window.sent.at(-1)?.type==='dockerClosed');
      assert.equal(await page.evaluate(()=>window.sent.at(-1).data.session===window.sent[2].data.session),true);
      await page.locator('.hero .outline').click();
      await page.locator('.options button').nth(1).click();
      await page.waitForSelector('output#notice:not([hidden])');
      assert.equal(await page.locator('dialog[open]').count(),0);
      await page.locator('.hero .primary').click();
      await page.waitForSelector('.pf-text');
      assert.equal(await page.locator('.pf-text').inputValue(),'draft');
      assert.equal(await page.locator('#notice').isVisible(),false);
      await page.setViewportSize({width:560,height:520});
      await capture('small-files');
      await tab(0);await capture('small-overview');
      await tab(1);await capture('small-terminal');
      await tab(3);await capture('small-ports');
      await page.setViewportSize({width:1056,height:660});
      await page.evaluate(()=>{
        document.body.classList.add('vscode-light');
        for(const [name,value] of Object.entries({'editor-background':'#f3f7fc','sideBar-background':'#ebf1f7',
          'input-background':'#e6edf5','editor-foreground':'#28384a',descriptionForeground:'#4a5a72',focusBorder:'#007b69',
          'widget-border':'#d5dfe9','button-foreground':'white'}))
          document.documentElement.style.setProperty('--vscode-'+name,value);
      });
      await tab(0);
      for(let i=0;i<29;i++)await page.evaluate(()=>window.refresh());
      await capture('light-overview');
      assert.deepEqual(errors,[]);
      await page.close();
      console.log(locale+': native navigation, SSH, transfers UI, editor conflict, reconnect, resize OK');
    }
  }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
