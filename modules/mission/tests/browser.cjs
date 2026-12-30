// Exercise the bundled panel against the real Rust command loop, offline.
// The adapter only provides temporary storage, a small source file and IPC.
'use strict';
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {spawn}=require('node:child_process');
const {createInterface}=require('node:readline');
const M=require('../ui/model.js');
const bin=process.env.JDE_MISSION_BIN;
const out=process.env.MISSION_CAPTURE;
const permissions=require('../module.json').permissions;
const csp=fs.readFileSync(path.join(__dirname,'../../../native/crates/app/src/workbench/jde_modules/panel_csp.html'),'utf8');
// Simulate the workbench document defaults from webview/browser/pre/index.html.
const hostStyle='<style>body{padding:0 20px}</style>';
const code=String.raw`use std::time::Duration;

const MAX_RETRIES: usize = 3;

pub async fn sync_changes(
    client: &Client,
    queue: &mut Queue,
) -> Result<(), SyncError> {
    for entry in queue.pending() {
        let mut attempt = 0;
        loop {
            match client.send(&entry).await {
                Ok(_) => break,
                Err(err) if err.is_offline() => {
                    if attempt == MAX_RETRIES {
                        return Err(err.into());
                    }
                    attempt += 1;
                    let delay = Duration::from_secs(2);
                    tokio::time::sleep(delay).await;
                }
                Err(err) => return Err(err.into()),
            }
        }
        queue.mark_sent(entry.id)?;
    }
    Ok(())
}`;
function fixture(){
  const day=M.day(M.today()),date=d=>M.iso(day+d),at=d=>new Date(date(d)+'T10:00:00').getTime()/1000;
  const names=['Повторить запрос при обрыве связи','Показать время последней синхронизации','Проверить работу без интернета','Добавить индикатор синхронизации',
    'Объединить локальные изменения','Исправить дубликаты в очереди','Проверить срок действия токена','Сохранить очередь на диске',
    'Добавить режим без сети','Обработать ошибку таймаута','Написать тесты для кеша','Сохранить черновик на диске'];
  const labels=['Сеть','Интерфейс','Данные','Тесты','Ошибка'].map((name,i)=>({id:i+1,name,color:['#86c9ff','#c1a7fb','#7ee3d9','#ffcd81','#ff99ad'][i]}));
  const steps=['Сохранить запрос в очереди','Показать состояние сети','Ограничить число повторов','Проверить обработку таймаута'];
  const tasks=names.map((title,i)=>{
    const status=['doing','todo','todo','doing','doing','review','review','done','done','done','done','todo'][i];
    const key=[142,151,155,146,150,138,144,141,134,133,129,148][i];
    return {id:key,title,status,sprint:1,labels:[[1,2,4,2,3,5,1,3,2,5,4,3][i]],favorite:i===0||i===2,
      description:i?'':'Если соединение оборвалось во время отправки, сохранить изменения в очереди и повторить запрос после восстановления сети.',
      steps:[0,3,4,5,6].includes(i)?steps.map((text,n)=>({text,done:n<(i===5?4:2)})):[],
      archived:false,created:at(-7),updated:at(0),completed:status==='done'?at(7-i):0,
      files:i?[]:['src/sync.rs'],commits:i?[]:['8cb723e'],branch:i===0||i===5?'fix/atl-'+key:'',
      blockedBy:[],related:[],comments:[],estimate:0,priority:[3,2,1,2,1,3,2,1,2,1,2,3][i],
      due:status==='done'?'':date([0,2,3,0,3,0,1,0,0,0,0,1][i])};
  });
  const activity=tasks.slice(7,11).map(x=>({kind:'move',at:x.completed,task:x.id,status:'done',previousStatus:'review',sprint:1,previousSprint:1}));
  return {schema:1,name:'Atlas',prefix:'ATL',nextId:156,labels,activeSprint:1,
    sprints:[{id:1,name:'Спринт 12',goal:'Работа без сети\nСохранять изменения и отправлять их при восстановлении связи.',start:date(-7),end:date(4),closed:false}],tasks,activity};
}
async function panel(browser,locale,db,test,enableLinks=false){
  const page=await browser.newPage({viewport:{width:1268,height:850},reducedMotion:'reduce',offline:true});
  const errors=[];
  page.on('pageerror',e=>{errors.push(e.message);console.error(e);});
  page.on('console',m=>{if(m.type()==='error')errors.push(m.text());});
  page.setDefaultTimeout(5200);
  const child=spawn(bin,[],{stdio:['pipe','pipe','inherit']});
  const send=data=>child.stdin.write(JSON.stringify(data)+'\n');
  const frames=createInterface({input:child.stdout})[Symbol.asyncIterator]();
  const read=async()=>{const r=await frames.next();assert.ok(!r.done);return JSON.parse(r.value);};
  const input=message=>send({type:'input',message});
  const reply=(id,result)=>send({type:'reply',id,result});
  let nav={},saved='',stop=false;
  const screenshot=async name=>{
    await page.evaluate(()=>document.fonts.ready);
    await page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done()))));
    assert.equal(await page.locator('#toolbar').count(),1);
    const bar=await page.locator('#toolbar').boundingBox();
    assert.equal(bar.x,0,'The toolbar should meet the native sidebar');
    assert.equal(bar.width,page.viewportSize().width,'The toolbar should reach the editor edge');
    if(name.startsWith('focus')){
      const footer=await page.locator('.md-footer').boundingBox();
      assert.ok(footer.y+footer.height<=page.viewportSize().height+1);
      assert.ok(footer.y>page.viewportSize().height-150);
    }
    if(out)await page.screenshot({path:path.join(out,name+'.png'),animations:'disabled'});
  };
  const post=message=>page.evaluate(data=>window.postMessage(data,'*'),message);
  try{
    send({type:'hello',protocol:1,permissions});assert.equal((await read()).type,'ready');
    send({type:'invoke',command:'open',args:{},settings:{},locale});
    const open=await read();
    assert.equal(open.request.type,'open_view');
    reply(open.id,{Ok:null});
    const pump=(async()=>{
      while(!stop){
        const frame=await read();
        if(frame.type==='done')break;
        const r=frame.request;
        if(r.type==='workspace_load'){
          const buf=Buffer.from(JSON.stringify(db.value));
          let end=Math.min(r.offset+370000,buf.length);
          while(end<buf.length&&(buf[end]&192)===128)end--;
          reply(frame.id,{Ok:{name:'Atlas',revision:db.revision,chunk:buf.subarray(r.offset,end).toString(),last:end===buf.length}});
        }else if(r.type==='workspace_save'){
          if(r.revision!==db.revision){reply(frame.id,{Err:'conflict'});continue;}
          if(!r.offset)saved='';
          assert.equal(Buffer.byteLength(saved),r.offset);saved+=r.chunk;
          if(r.last)db.value=JSON.parse(saved);
          reply(frame.id,{Ok:r.last?++db.revision:null});
        }else if(r.type==='post_message'){
          if(r.message.kind==='state') r.message.missionNavigator=1;
          if(r.message.error)console.log('Panel response:',r.message.error);
          await post(r.message);
          reply(frame.id,{Ok:null});
        }else if(r.type==='read'){
          assert.equal(r.path,'src/sync.rs');
          reply(frame.id,{Ok:{text:code,sha256:'a'.repeat(64)}});
        }else throw Error('Unexpected host request '+r.type);
      }
    })().catch(e=>{if(!stop){console.error(e);errors.push(e.message);}});
    await page.exposeFunction('missionHost',message=>{
      if(message.action==='mission_navigator')nav=message;else input(message);
    });
    await page.evaluate(links=>{
      window.acquireVsCodeApi=()=>({postMessage:m=>window.missionHost(m)});
      if(links)window.jdeLinks={
        bind(host,receive){
          if(!host.postMessage||window.receiveLink)throw Error('Invalid link binding');
          window.receiveLink=receive;
        },
        send(target,type,data){window.sentLink={target,type,data};}
      };
    },enableLinks);
    await page.setContent(open.request.html.replace('<!--CSP-->',csp+hostStyle));
    await page.waitForSelector('#toolbar [data-do=board]');
    const navigate=async label=>{
      const row=nav.rows.findIndex(x=>x.label===label);
      assert.ok(row>=0,label);
      await post({kind:'mission_navigation',row,revision:nav.revision});
    };
    await test(page,screenshot,navigate,post);
    assert.deepEqual(errors,[]);
    stop=true;send({type:'cancel'});await pump;
  }catch(e){
    console.error('Errors:',errors,'Last text:',(await page.locator('body').innerText()).slice(-430));
    await screenshot('error');throw e;
  }finally{
    stop=true;child.stdin.end();child.kill();await page.close();
  }
}
async function run(){
  assert.ok(bin,'Set JDE_MISSION_BIN');
  const {chromium}=require('playwright');
  if(out)fs.mkdirSync(out,{recursive:true});
  const browser=await chromium.launch({headless:true,executablePath:process.env.CHROME_BIN,
    args:['--disable-background-networking','--disable-extensions','--disable-sync','--no-first-run']});
  try{
    const db={revision:0,value:null};
    await panel(browser,'en',db,async(p,capture)=>{
      assert.equal(await p.locator('h1').innerText(),'Mission control');
      assert.equal(await p.locator('[data-do=new]').count(),1);
      assert.equal(await p.locator('#toolbar [data-do=overview]').count(),0);
      const create=p.locator('.cta [data-do=new]');
      await p.setViewportSize({width:460,height:680});
      await create.focus();
      await p.keyboard.press('Tab');
      await p.keyboard.press('Shift+Tab');
      assert.ok(await create.evaluate(el=>document.activeElement===el));
      await p.keyboard.press('Enter');
      await p.waitForSelector('.mission-edit[open]');
      await p.keyboard.press('Escape');
      await p.waitForSelector('.mission-edit',{state:'hidden'});
      assert.ok(await create.evaluate(el=>document.activeElement===el));
      await p.setViewportSize({width:1268,height:850});
      await capture('empty');
      await p.click('[data-do=newSprint]');
      for(const value of ['я'.repeat(65),'a'.repeat(129),'и\u0306'.repeat(33),'🚀'.repeat(33)]){
        await p.fill('dialog [name=name]',value);
        await p.click('dialog .primary');
        assert.equal(await p.inputValue('dialog [name=name]'),value);
        assert.match(await p.locator('dialog .field-error:visible').innerText(),/UTF-8.+128/);
        assert.equal(await p.locator('dialog [name=name]').getAttribute('aria-invalid'),'true');
        assert.equal(db.revision,0);
      }
      await p.fill('dialog [name=name]','я'.repeat(64));
      assert.equal(await p.locator('dialog .field-error:visible').count(),0);
      await p.fill('dialog [name=goal]','Build without a network');await p.click('dialog .primary');
      await p.waitForSelector('dialog',{state:'hidden'});
      assert.equal(db.value.sprints[0].name,'я'.repeat(64));
      await p.keyboard.press('n');
      await p.fill('[name=title]','Offline <img src=x> & sync');
      await p.fill('[name=description]','Draft <b>document</b>');
      await p.click('.md-form-actions .primary');
      await p.waitForSelector('dialog',{state:'hidden'});
      assert.equal(db.value.tasks[0].sprint,1);
      await p.click('#toolbar [data-do=board]');
      assert.equal(await p.locator('.ticket img').count(),0);
      await p.locator('.ticket').dragTo(p.locator('[data-stage=doing] .pile'));
      await p.waitForSelector('[data-stage=doing] .ticket');
      await p.click('#toolbar [data-do=undo]');
      await p.waitForSelector('[data-stage=todo] .ticket');
      await p.click('#toolbar [data-do=redo]');
      await p.waitForSelector('[data-stage=doing] .ticket');
      await p.click('.ticket-title');
      await p.fill('[name=comment]','Works offline');await p.click('.md-compose button');
      await p.waitForSelector('.md-comment');await p.click('.md-footer .primary');
      await p.getByText('Reopen task',{exact:true}).waitFor();
      assert.equal(db.value.tasks[0].status,'done');
    });
    await panel(browser,'ru',db,async(p,capture,navigate)=>{
      await navigate('Все задачи');
      await p.waitForSelector('.ticket');
      assert.equal(await p.locator('.ticket-title').textContent(),'Offline <img src=x> & sync');
      await p.click('[data-do=list]');await p.check('.rowcheck');await p.click('[data-do=bulk]');
      await p.selectOption('dialog select[name=priority]','4');await p.click('dialog .primary');
      await p.waitForSelector('dialog',{state:'hidden'});assert.equal(db.value.tasks[0].priority,4);
      await p.click('[data-do=labels]');
      await p.fill('dialog [name=name]','я'.repeat(49));await p.click('dialog .primary');
      assert.equal(await p.inputValue('dialog [name=name]'),'я'.repeat(49));
      assert.match(await p.locator('dialog .field-error:visible').innerText(),/Превышен.+98 \/ 96/);
      await p.fill('dialog [name=name]','я'.repeat(48));await p.click('dialog .primary');
      await p.waitForSelector('dialog',{state:'hidden'});assert.equal(db.value.labels[0].name,'я'.repeat(48));
      await p.click('[data-do=overview]');await p.click('[data-do="sprint:1"]');
      await p.click('dialog [data-do=finish]');await p.click('dialog .primary');
      await p.waitForSelector('dialog',{state:'hidden'});
      assert.equal(db.value.sprints[0].closed,true);
      assert.equal(db.value.tasks[0].comments[0].text,'Works offline');
    });
    await panel(browser,'ru',{revision:1,value:fixture()},async(p,capture,navigate)=>{
      // An inactive WKWebView may suspend motion before it advances a frame.
      await p.addStyleTag({content:'.flight,.overview-grid{animation-play-state:paused!important}'});
      await p.emulateMedia({reducedMotion:'no-preference'});
      for(const selector of ['.flight','.overview-grid']){
        assert.equal(await p.locator(selector).evaluate(el=>getComputedStyle(el).opacity),'1');
      }
      await p.emulateMedia({reducedMotion:'reduce'});
      await capture('overview-ru');
      await p.click('[data-do=board]');assert.equal(await p.locator('.ticket').count(),12);
      await capture('board-ru');
      await p.click('[data-do="open:142"]');await p.waitForSelector('.md-code');await p.getByText('MAX_RETRIES',{exact:false}).first().waitFor();
      await capture('focus-ru');
      await p.setViewportSize({width:580,height:710});
      await capture('focus-narrow');
      await p.click('#toolbar [data-do=list]');await p.fill('#find','индикатор');
      await p.waitForFunction(()=>document.querySelectorAll('.line').length===1);
      await p.fill('#find','');await p.waitForFunction(()=>document.querySelectorAll('.line').length===12);
      await capture('list-narrow');
      await p.click('#toolbar .new');
      await capture('create-narrow');
      await p.keyboard.press('Escape');await p.waitForSelector('dialog',{state:'hidden'});
      await p.setViewportSize({width:1024,height:755});
      await p.evaluate(()=>{document.body.classList.add('vscode-light');document.documentElement.style.cssText='--bg:#ecf1f9;--panel:#e1e9f5;--fg:#263655;--muted:#475c80;--mint:#106860;';});
      await p.click('[data-do=overview]');await capture('light');
      await p.click('#toolbar [data-do=settings]');await capture('settings');
    });
    const library={revision:1,value:fixture()};
    await panel(browser,'en',library,async (p,capture,navigate)=>{
      await p.click('[data-do=list]');
      await p.fill('#find','ATL-142');
      await p.click('[data-do=views]');
      await p.fill('dialog [name=name]','Release work');
      await p.click('dialog .primary');
      await p.waitForSelector('dialog',{state:'hidden'});
      assert.equal(library.value.views[0].filters.query,'ATL-142');
      await p.click('[data-do=overview]');
      await navigate('Release work');
      await p.locator('.list-area .line').first().waitFor();
      assert.equal(await p.locator('.line').count(),1);
      await p.click('.line');
      await p.getByTitle('Save as template',{exact:true}).click();
      await p.fill('dialog [name=name]','Regression');
      await p.click('dialog .primary');
      await p.waitForSelector('dialog',{state:'hidden'});
      assert.equal(library.value.templates[0].fields.steps.filter(x=>x.done).length,0);
      await p.click('#toolbar [data-do=templates]');
      await p.click('dialog [data-do="use:1"]');
      assert.equal(await p.inputValue('.mission-edit [name=title]'),library.value.tasks[0].title);
      await p.fill('.mission-edit [name=title]','Another issue');
      await p.click('.md-form-actions .primary');
      await p.waitForSelector('dialog',{state:'hidden'});
      const added=library.value.tasks.find(x=>x.title==='Another issue');
      assert.equal(added.steps.length,4);assert.deepEqual(added.files,[]);assert.equal(added.branch,'');
      await p.click('#toolbar [data-do=settings]');await p.click('dialog [data-do=linear]');
      await p.fill('dialog [name=csv]','ID,Title,Status,Priority,Labels\nOPS-17,"Test other, tools",In Progress,High,infra');
      await p.click('[data-linear=preview]');await p.waitForSelector('[data-linear=summary]');
      await capture('linear');
      await p.click('[data-linear=import]');await p.click('dialog:not(.mission-linear) button[type=submit]');
      await p.waitForSelector('dialog',{state:'hidden'});
      assert.ok(library.value.tasks.some(x=>x.title==='Test other, tools'&&x.status==='doing'));
      await p.click('#toolbar [data-do=undo]');
      await p.waitForFunction(()=>document.querySelector('[data-do=redo]:enabled'));
      assert.equal(library.value.tasks.length,13);
    });
    const linked={revision:1,value:fixture()};
    await panel(browser,'en',linked,async p=>{
      const receive=(source,type,data)=>p.evaluate(msg=>{void window.receiveLink(msg);},{source,type,data});
      const submit=async()=>{
        await p.click('dialog[open] button[type=submit]');
        await p.waitForSelector('dialog[open]',{state:'hidden'});
      };
      const resource={type:'document',id:'5:docs/probe.pdf',label:'Probe <example>'};
      const task=()=>linked.value.tasks.find(x=>x.id===151);
      await receive('cassini','attach',resource);
      await p.keyboard.press('Escape');
      assert.equal(linked.revision,1);
      await receive('cassini','attach',resource);
      await p.fill('dialog [name=query]','ATL-151');
      await submit();
      assert.deepEqual(task().resources,[{source:'cassini',...resource}]);
      await p.getByRole('button',{name:'Cassini · '+resource.label,exact:true}).click();
      assert.deepEqual(await p.evaluate(()=>window.sentLink),{target:'cassini',type:'resource',data:resource});
      await receive('cassini','attach',resource);
      await submit();
      assert.equal(linked.revision,2,'a repeated link did not need a write');
      await p.getByRole('button',{name:'Unlink · '+resource.label,exact:true}).click();
      await submit();
      await p.waitForSelector('.md-link[aria-label^="Cassini"]',{state:'detached'});
      assert.deepEqual(task().resources,[]);
      await p.getByRole('button',{name:'Create in Apollo',exact:true}).click();
      assert.deepEqual(await p.evaluate(()=>window.sentLink),{target:'apollo',type:'branch',data:{task:'ATL-151',branch:'task/atl-151'}});
      await receive('apollo','branchCreated',{task:'ATL-155',branch:'wrong-task'});
      assert.equal(await p.locator('dialog[open]').count(),0);
      await receive('apollo','branchCreated',{task:'ATL-151',branch:'fix/atl-151'});
      assert.equal(task().branch,'');
      await submit();
      await p.getByRole('button',{name:'fix/atl-151',exact:true}).click();
      assert.equal(task().branch,'fix/atl-151');
      assert.equal((await p.evaluate(()=>window.sentLink)).data.type,'branch');
      await receive('apollo','attach',{type:'commit',id:'abcdef0',label:'Git · abcdef0'});
      await submit();
      assert.deepEqual(task().commits,['abcdef0']);
      await receive('buran','attach',{type:'container',id:'abcdef',label:'Database'});
      await p.selectOption('dialog [name=task]','new');
      await p.fill('dialog [name=title]','Inspect the database');
      await submit();
      const created=linked.value.tasks.find(x=>x.id===156);
      assert.equal(created.title,'Inspect the database');
      assert.equal(created.resources[0].source,'buran');
      await p.getByRole('button',{name:'Create in Apollo',exact:true}).click();
      for(const [source,type] of [
        ['voyager','request'],['kepler','connection'],['hubble','connection'],
        ['hubble','query'],['pioneer','server'],['horizon','page']
      ]){
        const data={type,id:'r1',label:source+' '+type};
        await receive(source,'attach',data);
        await submit();
        const name=source[0].toUpperCase()+source.slice(1)+' · '+data.label;
        await p.getByRole('button',{name,exact:true}).click();
        assert.deepEqual(await p.evaluate(()=>window.sentLink),{target:source,type:'resource',data});
      }
      assert.equal(linked.value.tasks.find(x=>x.id===156).resources.length,7);
      await receive('apollo','branchCreated',{task:'ATL-156',branch:'late/atl-156'});
      const recovery=p.locator('#branch-recovery');
      await recovery.getByText('late/atl-156',{exact:true}).waitFor();
      assert.equal(linked.value.tasks.find(x=>x.id===156).branch,'','stale proposal overwrote a newer edit');
      assert.equal(await p.locator('dialog[open]').count(),0);
      assert.equal(await p.getByRole('button',{name:'Create in Apollo',exact:true}).count(),0);
      await recovery.getByRole('button',{name:'Open in Apollo'}).click();
      const open={target:'apollo',type:'resource',data:{type:'branch',id:'late/atl-156',label:'late/atl-156'}};
      assert.deepEqual(await p.evaluate(()=>window.sentLink),open);
      const retry=recovery.getByRole('button',{name:'Link existing branch'});
      await retry.click();
      await p.keyboard.press('Escape');
      await retry.click();
      assert.equal(await p.inputValue('dialog [name=task]'),'156');
      const revision=linked.revision;
      await submit();
      assert.equal(linked.value.tasks.find(x=>x.id===156).branch,'late/atl-156');
      assert.equal(linked.revision,revision+1);
      assert.equal(await recovery.isVisible(),false);
      await receive('apollo','branchCreated',{task:'ATL-156',branch:'late/atl-156'});
      assert.equal(await p.locator('dialog[open]').count(),0);
      assert.deepEqual(await p.evaluate(()=>window.sentLink),open,'retry sent another create request');
      assert.equal(linked.revision,revision+1);
    },true);
    // Re-open the signed module's storage shape in a fresh process. Visiting
    // the same ten links again must not write a task or create another branch.
    const restored={revision:9,value:fixture()};
    const atlas=restored.value.tasks.find(t=>t.id===142);
    atlas.resources=[
      ['voyager','request','set/get'], ['kepler','connection','db'],
      ['hubble','connection','cache'], ['hubble','query','query1'],
      ['pioneer','server','station'], ['horizon','page','b0'],
      ['buran','container','local:container'], ['cassini','document','1@0123456789abcdef:docs/guide.pdf'],
    ].map(([source,type,id])=>({source,type,id,label:source+' '+type}));
    for (const locale of ['ru','en']) {
      await panel(browser,locale,restored,async p=>{
        await p.click('[data-do="open:142"]');
        const targets=atlas.resources.map(({source,type,id,label})=>[
          source[0].toUpperCase()+source.slice(1)+' · '+label,source,type,id,
        ]);
        targets.push([atlas.branch,'apollo','branch',atlas.branch],[atlas.commits[0],'apollo','commit',atlas.commits[0]]);
        for(const [name,target,type,id] of targets) {
          await p.evaluate(()=>{window.sentLink=null;});
          await p.getByRole('button',{name,exact:true}).click();
          const sent=await p.evaluate(()=>window.sentLink);
          assert.deepEqual([sent.target,sent.type,sent.data.type,sent.data.id],[target,'resource',type,id]);
        }
        assert.equal(restored.revision,9);
        console.log('Atlas',locale,'10 links reopened, no writes');
      },true);
    }
    const stale={revision:1,value:fixture()};
    await panel(browser,'en',stale,async p=>{
      await p.click('#toolbar [data-do=new]');
      await p.fill('.mission-edit [name=title]','Preserve this draft');
      stale.revision++;
      stale.value.sprints[0].goal='Updated elsewhere';
      await p.click('.md-form-actions .primary');
      await p.locator('#notice button').waitFor();
      assert.equal(stale.value.tasks.length,12);
      assert.equal(stale.value.sprints[0].goal,'Updated elsewhere');
      assert.equal(await p.inputValue('.mission-edit [name=title]'),'Preserve this draft');
      const confirm=p.getByRole('dialog',{name:'Confirm action'});
      await p.click('#notice button');
      await confirm.getByText('Cancel',{exact:true}).click();
      assert.equal(await p.inputValue('.mission-edit [name=title]'),'Preserve this draft');
      await p.click('#notice button');
      await confirm.locator('button[type=submit]').click();
      await p.waitForSelector('dialog',{state:'hidden'});
      await p.getByRole('heading',{name:'Updated elsewhere',exact:true}).waitFor();
    });
    const big=fixture();
    const sample=big.tasks[0];
    for(let i=0;i<450;i++)big.tasks.push({...sample,id:big.nextId++,title:'Large task '+i,description:'a'.repeat(2500)});
    const largeDB={revision:1,value:big};
    await panel(browser,'en',largeDB,async p=>{
      await p.click('[data-do=board]');assert.ok(await p.locator('.ticket').count()<120);
      await p.fill('#find','Large task 449');await p.getByText('Large task 449',{exact:true}).waitFor();
      await p.getByText('Large task 449',{exact:true}).click();
      await p.click('.md-footer .primary');await p.getByText('Reopen task',{exact:true}).waitFor();
      assert.equal(largeDB.value.tasks.at(-1).status,'done');
      console.log('Large snapshot roundtrip',Buffer.byteLength(JSON.stringify(largeDB.value)),'bytes');
      await p.click('#toolbar [data-do=settings]');
      await p.click('dialog [data-do=export]');
      const backup=await p.inputValue('dialog [name=json]');
      const copy=JSON.parse(backup);
      assert.equal(copy.tasks.length,462);
      assert.equal(copy.tasks.at(-1).status,'done');
      await p.keyboard.press('Escape');
      await p.waitForSelector('dialog',{state:'hidden'});
      await p.click('#toolbar [data-do=undo]');
      await p.waitForSelector('#toolbar [data-do=redo]:enabled');
      assert.equal(largeDB.value.tasks.at(-1).status,'doing');
      await p.click('#toolbar [data-do=settings]');
      await p.click('dialog [data-do=import]');
      await p.fill('dialog [name=json]',backup);
      await p.click('dialog button[type=submit]');
      assert.equal(largeDB.value.tasks.at(-1).status,'doing');
      await p.getByRole('dialog',{name:'Confirm action'}).locator('button[type=submit]').click();
      await p.waitForSelector('dialog',{state:'hidden'});
      assert.deepEqual(largeDB.value.tasks,copy.tasks);
      console.log('Backup restore and stale draft checks passed');
    });
    console.log('Mission panel, persistence, DnD, undo, bulk updates, sprint, focus, locales and large snapshot passed');
  }finally{await browser.close();}
}
if(process.argv[2]==='--fixture')process.stdout.write(JSON.stringify(fixture()));
else run().catch(err=>{console.error(err);process.exitCode=1;});
