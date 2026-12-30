// Exercise the offline panel and the actual Rust executable. The adapter
// implements the broker calls against a fixed allowlist of disposable fixtures.
'use strict';
const {chromium}=require('playwright-core');
const fs=require('fs'),{spawn}=require('child_process'),path=require('path'),assert=require('assert/strict');
const root=process.env.CASSINI_FIXTURES,out=process.env.CASSINI_CAPTURE;
const bin=process.env.JDE_CASSINI_BIN;
assert.ok(root&&bin,'Set CASSINI_FIXTURES and JDE_CASSINI_BIN first');
if(out)fs.mkdirSync(out,{recursive:true});
const files=new Map();
for(const ext of ['doc','docx','odt','pdf']){
 const name='probe.'+ext;
 files.set('docs/'+name,fs.readFileSync(path.join(root,name)));
}
const atlas='Атлас Сатурна.pdf';
async function prepare(browser){
 if(process.env.CASSINI_ATLAS){
   files.set(atlas,fs.readFileSync(process.env.CASSINI_ATLAS));
   return;
 }
 const page=await browser.newPage();
 await page.setContent('<style>article{break-before:page;font:24px serif}</style>'+
   Array.from({length:8},(_,i)=>'<article>Кассини '+(i+1)+'</article>').join(''));
 files.set(atlas,await page.pdf());
 await page.close();
}
const csp=fs.readFileSync(path.join(__dirname,'../../../native/crates/app/src/workbench/jde_modules/panel_csp.html'),'utf8');
const links=fs.readFileSync(path.join(__dirname,'../../../native/crates/app/src/workbench/jde_modules/links/bridge.js'),'utf8');
const host='<style>body{padding:0 20px}</style>';
const light=':root{--vscode-editor-background:#eef5ff;--vscode-editor-foreground:#1a283f;--vscode-descriptionForeground:#485a70;--vscode-focusBorder:#08705d}';
let state='null',revision=0,nav,mode,child,errors=[],begun;
async function test(browser,locale){
 let link;
 const page=await browser.newPage({viewport:{width:1140,height:760}});
 page.setDefaultTimeout(22000);
 page.on('pageerror',e=>{errors.push(String(e));console.error(e)});
 page.on('console',m=>{if(m.type()==='error')console.log('console',m.text().slice(0,200))});
 const worker=spawn(bin,[],{stdio:['pipe','pipe','inherit']});child=worker;
 const send=msg=>worker.stdin.write(JSON.stringify(msg)+'\n');
 const deliver=m=>page.evaluate(m=>window.dispatchEvent(new MessageEvent('message',{data:m})),m);
 await page.exposeFunction('dispatchToHost',m=>{
    if(m.action==='jde_links_ready')return;
    if(m.action==='jde_link'){link=m;return;}
    if(m.action==='cassini_navigator'){nav=m;return;}
    if(m.action==='cassini_mode'){mode=m.mode;return;}
    send({type:'input',message:m});
 });
 const shot=async k=>{await page.waitForTimeout(300);if(out)await page.screenshot({path:path.join(out,k+'.png')});};
 const click=action=>page.locator('[data-action="'+action+'"]:visible').first().click();
 const waitPage=async(n)=>page.waitForSelector('#stage [data-page="'+n+'"]');
 const tool=async tool=>deliver({kind:'cassini_navigation',revision:nav.revision,tool});
 await page.evaluate(()=>{window.acquireVsCodeApi=()=>({postMessage:m=>window.dispatchToHost(m)})});
 require('readline').createInterface({input:worker.stdout}).on('line',async line=>{
  const m=JSON.parse(line);
  if(m.type==='ready'){send({type:'invoke',command:'open',args:{},settings:{},locale});return;}
  if(m.type!=='call')return;
  const req=m.request;
  function reply(data){send({type:'reply',id:m.id,result:{Ok:data}})}
  switch(req.type){
    case 'open_view':{
      reply(null);
      let html=req.html.replace('<!--CSP-->',csp+host);
      if(locale==='ru')html=html.replace('</head>','<script nonce="JDE_NONCE">'+links+'</script></head>');
      if(locale==='en')html=html.replace('</head>','<style>'+light+'</style></head>').replace('<body>','<body class="vscode-light">');
      await page.setContent(html);
      break;
    }
    case 'workspace_load':reply({name:'Atlas',revision,chunk:state,last:true});break;
    case 'workspace_save':assert.equal(req.revision,revision);state=req.chunk;reply(++revision);break;
    case 'project_io':{
       const name=req.args.path,b=files.get(name);
       if(req.op==='list')reply((name?[]:[{name:'docs',dir:true,size:0}]).concat([...files].filter(([n])=>name?n.startsWith('docs/'):!n.includes('/')).map(([n,v])=>({name:path.basename(n),dir:false,size:v.length}))));
       else if(name==='missing.pdf')send({type:'reply',id:m.id,result:{Err:'not_found'}});
       else {assert.equal(req.op,'read');assert.ok(b);const lo=req.args.offset,hi=Math.min(lo+65536,b.length);reply({data:b.subarray(lo,hi).toString('base64'),size:b.length,eof:hi===b.length});}
       break;
    }
    case 'post_message':{
      if(req.message.kind==='state')req.message.cassiniNavigator=1;
      if(req.message.error)console.log('rpc error',req.message.error);
      await deliver(req.message);reply(null);break;
    }
    default:throw new Error(req.type);
  }
 });
 try{
   send({type:'hello',protocol:1,permissions:['interactive','read_documents']});
   if(locale==='ru'){
     await page.waitForSelector('#home .entry');
     await shot('library');
     assert.equal(await page.evaluate(()=>getComputedStyle(document.body).paddingLeft),'0px');
     begun=Date.now();await page.getByText('Атлас Сатурна.pdf').click();await waitPage(1);console.log('PDF first page ms',Date.now()-begun);
     await shot('cover');
     const inp=page.locator('#page');
     await inp.fill('4');await inp.press('Enter');await waitPage(4);
     await click('more');await page.locator('#popup button').filter({hasText:'Mission'}).click();
     assert.match(link.data.id,/^4@[a-f0-9]{16}:Атлас Сатурна\.pdf$/u);
     assert.deepEqual(link,{action:'jde_link',target:'mission',type:'attach',
       data:{type:'document',id:link.data.id,label:atlas+' · стр. 4'}});
     const follow=id=>deliver({kind:'jde_link',source:'mission',type:'resource',data:{...link.data,id}});
     await click('prev');await waitPage(3);
     await follow('2:missing.pdf');
     await page.locator('#notice').filter({hasText:'Связанный файл не найден'}).waitFor();
     await follow('4:'+atlas);
     await page.locator('#linkReview[open]').waitFor();
     assert.match(await page.locator('#reviewReason').innerText(),/старой ссылке/);
     await page.locator('#reviewCancel').click();
     await page.locator('#home').waitFor();
     const original=files.get(atlas);
     files.set(atlas,Buffer.concat([original,Buffer.from('\n% revision two\n')]));
     await follow(link.data.id);
     await page.locator('#linkReview[open]').waitFor();
     assert.match(await page.locator('#reviewReason').innerText(),/изменилось/);
     assert.equal(await page.locator('#stage .paper').count(),0);
     await page.locator('#reviewPage').fill('3');
     await page.locator('#reviewOpen').click();await waitPage(3);
     files.set(atlas,original);
     await follow(link.data.id.replace(/^4@/,'50000@'));
     await page.locator('#linkReview[open]').waitFor();
     assert.match(await page.locator('#reviewReason').innerText(),/50000/);
     assert.equal(await page.locator('#reviewPage').inputValue(),'');
     await page.locator('#reviewOpen').click();
     assert.ok(await page.locator('#linkReview').isVisible());
     await page.locator('#reviewPage').press('Escape');await page.locator('#home').waitFor();
     await follow(link.data.id);
     await waitPage(4);
     await click('zoom');await page.locator('#popup button').filter({hasText:'По ширине'}).click();
     await shot('atlas');
     await click('zoom');await page.locator('#popup button').filter({hasText:'Страница целиком'}).click();
     await click('spread');await waitPage(5);await shot('spread');assert.equal(mode,'spread');
     await click('split');await page.setViewportSize({width:584,height:758});await click('search');
     await page.locator('#query').fill('Кассини');
     await page.waitForSelector('#stage mark.current',{timeout:40000});
     await page.waitForFunction(()=>document.querySelector('#matches').textContent.endsWith('8'));
     await shot('split');
     const highlight=await page.locator('.layer mark.current').first().evaluate(mark=>{
       const style=getComputedStyle(mark);
       return [getComputedStyle(mark.closest('.layer')).mixBlendMode,style.boxShadow,style.backgroundColor];
     });
     assert.deepEqual(highlight.slice(0,2),['multiply','none']);
     assert.match(highlight[2],/^rgb\(/,'PDF search hits must be opaque before the layer is blended');
     assert.equal(mode,'split');console.log('hits',nav.rows.length,'page',nav.page,'matched',await page.locator('mark.current').allTextContents());
     await click('nextHit');await page.waitForSelector('#stage mark.current');
     await page.setViewportSize({width:380,height:610});
     const count=await page.locator('#matches').textContent();
     await click('focusHit');
     await page.waitForFunction(()=>parseInt(document.querySelector('#zoom').innerText,10)>=100);
     await page.locator('#query').press('Control+=');
     await page.waitForFunction(()=>parseInt(document.querySelector('#zoom').innerText,10)>=110);
     assert.equal(await page.locator('#matches').textContent(),count);
     assert.ok(await page.evaluate(()=>{
       const mark=document.querySelector('#stage mark.current').getBoundingClientRect();
       const view=document.querySelector('#viewport').getBoundingClientRect();
       return document.activeElement.id==='query'&&mark.left<view.right&&mark.right>view.left&&
         mark.top<view.bottom&&mark.bottom>view.top&&document.querySelector('#find').scrollWidth<=innerWidth;
     }));
     await page.locator('#query').press('Control+0');
     await click('closeFind');await click('atlas');await page.setViewportSize({width:1010,height:748});
     await tool('pages');
     for(let i=0;i<100&&!(nav.rows.length&&nav.rows.every(r=>r.thumbnail));i++)await page.waitForTimeout(100);
     console.log('page thumbnails',nav.rows.map(r=>r.thumbnail?.length));
     assert.ok(nav.rows.length===8&&nav.rows.every(r=>r.thumbnail));
     for(const format of ['doc','docx','odt','pdf']){
       await deliver({kind:'cassini_open',path:'docs/probe.'+format});
       await waitPage(1);
       await shot('office-'+format);
       assert.ok((await page.locator('#stage').textContent()).includes('Сатурн'),format);
       if(format!=='pdf'){
          assert.ok(nav.rows.length===2&&nav.rows.every(r=>r.thumbnail),format+' previews');
          assert.ok(await page.locator('#stage table').count()>0,format);
          assert.ok(await page.locator('#stage img').count()>0,format);
       }
       await click('search');await page.locator('#query').fill('Проверка');
       await waitPage(2);await page.waitForSelector('#stage mark.current');
       const selected=await page.locator('#stage mark.current').first().evaluate(mark=>{
         const range=document.createRange();range.selectNodeContents(mark);
         const selection=window.getSelection();selection.removeAllRanges();selection.addRange(range);
         return selection.toString();
       });
       assert.ok(selected.includes('Проверка'),format+' selection: '+selected);
       await click('bookmark');await page.waitForTimeout(380);
       assert.deepEqual(JSON.parse(state)[0].position.bookmarks,[2]);
       console.log(format,'page 2 + bookmark + search OK');
     }
     await page.setViewportSize({width:380,height:610});await shot('compact');
     assert.ok(await page.evaluate(()=>document.querySelector('#tools').scrollWidth<=innerWidth));
   }else{
     await waitPage(2);await page.waitForSelector('mark.current');
     assert.equal(await page.locator('#bookmark, [data-action=bookmark]').first().getAttribute('aria-pressed'),'true');
     assert.equal(nav.title,'probe.pdf');assert.equal(nav.page,2);
     assert.equal(await page.locator('#query').inputValue(),'Проверка');
     await shot('restore');await tool('bookmarks');await page.waitForTimeout(100);assert.equal(nav.rows[0].count,2);
     await click('library');await page.waitForSelector('#home .entry');await shot('english');
     files.set('bad.docx',Buffer.alloc(12));
     await deliver({kind:'cassini_open',path:'bad.docx'});
     await page.waitForSelector('#notice:visible');
     assert.match(await page.locator('#notice').innerText(),/Cannot read/);
     await page.waitForSelector('#home .entry');
   }
 }catch(e){await shot('failed');console.log('nav',nav?.section,nav?.page,nav?.title,await page.locator('#notice').innerText(),await page.locator('#matches').innerText());throw e;}
 finally{send({type:'cancel'});worker.stdin.end();await page.close();worker.kill();}
}
(async()=>{
 const browser=await chromium.launch({executablePath:process.env.CHROME_BIN,headless:true,args:['--disable-background-networking','--disable-gpu','--host-resolver-rules=MAP * ~NOTFOUND']});
 try{await prepare(browser);await test(browser,'ru');await test(browser,'en');assert.deepEqual(errors,[]);console.log('OK')}
 finally{child?.kill();await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});
