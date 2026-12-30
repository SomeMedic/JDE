'use strict';
// Run with the same Playwright Core / CHROMIUM setup as Voyager's check.cjs.
// Both real module documents stay offline. Only the JDE message port is stubbed.
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { chromium } = require('playwright-core');
const read = path => readFileSync(join(__dirname,path),'utf8');
const policy = read('../../../native/crates/app/src/workbench/jde_modules/panel_csp.html');
const horizon = read('../ui/index.html')
  .replace('<!--CSP-->', () => policy)
  .replace('<!--TRANSIT-->', () => read('../../../port/preview/icons/pebble/horizon.svg'))
  .replace('/*CSS*/', () => [read('../ui/style.css'),read('../ui/inspector.css')].join('\n'))
  .replace('/*JS*/', () => [read('../ui/inspector.js'),read('../ui/app.js')].join('\n;\n'));
const voyager = read('../../orbit/ui/index.html')
  .replace('<!--CSP-->', () => policy)
  .replace('<!--STYLE-->', () => '<style>'+read('../../orbit/ui/style.css')+'</style>')
  .replace('<!--SCRIPT-->', () => '<script nonce="JDE_NONCE">'+read('../../orbit/ui/app.js')+'</script>');

async function setup(browser, html, locale, errors) {
  const page = await browser.newPage({offline:true,viewport:{width:locale==='ru'?860:1200,height:770}});
  page.setDefaultTimeout(3000);
  page.on('pageerror', e => errors.push(e.message));
  page.on('request', r => { if (/^https?:/.test(r.url())) errors.push('Unexpected request'); });
  await page.evaluate(() => {
    window.sent=[];
    window.links=[];
    window.emit=data=>dispatchEvent(new MessageEvent('message',{data}));
    window.acquireVsCodeApi=()=>({postMessage:m=>sent.push(structuredClone(m))});
    window.jdeLinks={
      bind(api,cb) {
        if(window.deliver||!api.postMessage)throw Error('Incorrect bridge binding');
        window.deliver=cb;
      },
      send(target,type,data) { links.push({target,type,data}); }
    };
  });
  await page.setContent(html);
  return page;
}

async function exercise(browser,locale) {
  const errors=[];
  const h=await setup(browser,horizon,locale,errors);
  const click=key=>h.locator('button[data-cmd="'+key+'"]').first().click();
  const send=data=>h.evaluate(data=>emit(data),data);
  const initial={
    kind:'state',id:'',revision:0,locale,project:'Atlas',horizonNavigator:1,servers:[],
    value:{tabs:[{id:'t1',title:'',url:''}],active:'t1',bookmarks:[],history:[],servers:[],
      settings:{search:'google',restore:true,history:true,zoom:100,home:''}}
  };
  await send(initial);
  const address=h.locator('#location'),search=h.locator('#search');
  assert.equal(await address.getAttribute('aria-label'),locale==='ru'?'Адрес вкладки':'Tab address');
  assert.equal(await search.getAttribute('aria-label'),locale==='ru'?'Поиск на стартовой странице':'Search on the start page');
  await address.focus();
  await address.press('Escape');
  assert.equal(await h.evaluate(()=>document.activeElement.id),'search');
  await search.press('Meta+l');
  assert.equal(await h.evaluate(()=>document.activeElement.id),'location');
  const service='http://127.0.0.1:8080/';
  const open=url=>h.evaluate(url=>deliver({source:'buran',type:'open',data:{url}}),url);
  for(const url of ['https://example.org','file:///file','http://name:pw@127.0.0.1:8000'])await open(url);
  assert.equal(await h.evaluate(()=>sent.some(m=>m.op==='load')),false);
  await open(service);
  const tab=await h.evaluate(()=>sent.find(m=>m.op==='load'));
  assert.equal(tab.url,service);
  assert.notEqual(tab.tab,'t1');
  await open(service);
  assert.equal(await h.evaluate(()=>sent.filter(m=>m.op==='load').length),1);
  await click('inspector');
  await send({kind:'browser',tab:tab.tab,event:'probe',device:'desktop',data:{
    documentId:'1',type:'network',entries:[
      {seq:1,url:'https://user:password@example.org/hidden'},
      {seq:2,url:'https://example.org/status?token=redacted#fragment',kind:'fetch',status:200},
      {seq:3,url:'https://example.org/another?source=preview#fragment',method:'POST',
        headers:{authorization:'redacted'},cookies:'redacted',body:'redacted'},
      {seq:4,url:'https://example.org/'.padEnd(320,'a')}
    ]
  }});
  const row=h.locator('button.hi-request');
  await row.first().click();
  assert.equal(await row.count(),0);
  const verb=h.locator('.hi-detail select');
  assert.equal(await verb.inputValue(),'GET');
  assert.match(await h.locator('.hi-detail').innerText(),locale==='ru'?/Метод неизвестен/:/Method unknown/);
  await verb.selectOption('PATCH');
  if(process.env.JDE_LINK_SHOTS)await h.screenshot({path:join(process.env.JDE_LINK_SHOTS,locale+'-inspector.png')});
  await h.locator('.hi-detail button').filter({hasText:'Voyager'}).click();
  const request=await h.evaluate(()=>links.at(-1));
  assert.deepEqual(request,{target:'voyager',type:'request',data:{url:'https://example.org/status',method:'PATCH'}});
  await h.locator('.hi-tools .hi-caption').click();
  assert.equal(await row.count(),3);
  await row.nth(1).click();
  assert.equal(await verb.inputValue(),'POST');
  assert.match(await h.locator('.hi-detail').innerText(),locale==='ru'?/параметры URL, фрагмент, заголовки, cookie и тело/:/URL parameters, fragment, headers, cookies and body/);
  await h.locator('.hi-detail button').filter({hasText:'Voyager'}).click();
  const post=await h.evaluate(()=>links.at(-1));
  assert.deepEqual(post,{target:'voyager',type:'request',data:{url:'https://example.org/another',method:'POST'}});
  await h.locator('.hi-tools .hi-caption').click();
  await row.last().click();
  assert.equal(await verb.count(),0);
  assert.equal(await h.locator('.hi-detail button').filter({hasText:'Voyager'}).count(),0);
  await click('inspector');
  await click('bookmark');
  await click('options');
  await click('bookmarks');
  await click('mission');
  assert.equal(await h.evaluate(()=>links.length),2);
  const save=()=>h.evaluate(()=>sent.findLast(m=>m.operation==='save'));
  await send({kind:'state',id:(await save()).id,revision:1});
  const persisted=await save();
  const ref=persisted.args.value.bookmarks[0].ref;
  assert.match(ref,/^b\d+-\d+-\d+-\d+$/);
  await send({kind:'state',id:persisted.id,revision:2});
  const bookmark=await h.evaluate(()=>links.at(-1));
  assert.deepEqual(bookmark,{target:'mission',type:'attach',data:{type:'page',id:ref,label:'127.0.0.1'}});
  await h.evaluate(data=>deliver({source:'mission',type:'resource',data}),bookmark.data);
  assert.equal(await h.evaluate(()=>document.activeElement.dataset.cmd),'visit');
  if(process.env.JDE_LINK_SHOTS)await h.screenshot({path:join(process.env.JDE_LINK_SHOTS,locale+'-bookmark.png')});
  assert.equal(await h.evaluate(()=>sent.filter(m=>m.op==='load').length),1);
  await address.press('Meta+w');
  assert.equal(await h.evaluate(()=>sent.findLast(m=>m.op==='close').tab),tab.tab);
  assert.equal(await h.evaluate(()=>document.activeElement.id),'location');
  assert.equal(await address.inputValue(),'');
  assert.deepEqual(errors,[]);
  await address.fill('unsent text');
  await send({kind:'browser',tab:'t1',event:'shortcut',key:'close'});
  assert.equal(await h.evaluate(()=>sent.findLast(m=>m.op==='close').tab),'t1');
  assert.equal(await h.evaluate(()=>document.activeElement.id),'location');
  assert.equal(await address.inputValue(),'');
  assert.deepEqual(errors,[]);
  assert.equal(await search.isVisible(),true);
  assert.match(await h.locator('#notice').innerText(),/JDE/);
  await h.close();

  const v=await setup(browser,voyager,locale,errors);
  await v.evaluate(locale=>emit({kind:'init',locale,profile:'Review',state:{}}),locale);
  assert.match(await v.locator('.welcome .bare').innerText(),/Aurora API/);
  await v.locator('.welcome .bare').click();
  await v.locator('.req-head .tool').last().click();
  await v.locator('dialog button').filter({hasText:'Mission'}).click();
  const saved=await v.evaluate(()=>links.at(-1));
  assert.equal(saved.target,'mission');
  assert.equal(saved.data.type,'request');
  assert(!JSON.stringify(saved).includes('base_url'));
  const draft='https://draft.example.org/local';
  await v.locator('.url').fill(draft);
  const dispatch=data=>v.evaluate(data=>deliver({source:'horizon',type:'request',data}),data);
  await dispatch({url:'https://name:pw@example.org',method:'GET'});
  await dispatch({url:'https://example.org',method:'INJECT'});
  assert.equal(await v.locator('.url').inputValue(),draft);
  await dispatch(request.data);
  assert.equal(await v.locator('.url').inputValue(),request.data.url);
  assert.equal(await v.locator('.method-button').textContent(),'PATCH');
  assert.match(await v.locator('.horizon-draft').innerText(),/PATCH/);
  if(process.env.JDE_LINK_SHOTS)await v.screenshot({path:join(process.env.JDE_LINK_SHOTS,locale+'-request.png')});
  assert.equal(await v.locator('.doc').count(),2);
  await v.evaluate(data=>deliver({source:'mission',type:'resource',data}),saved.data);
  assert.equal(await v.locator('.url').inputValue(),draft);
  assert.equal(await v.locator('.horizon-draft').count(),0);
  await dispatch(post.data);
  assert.equal(await v.locator('.url').inputValue(),post.data.url);
  assert.match(await v.locator('.horizon-draft').innerText(),locale==='ru'?/POST.*Параметры URL, фрагмент, заголовки, cookie и тело/:/POST.*URL parameters, fragment, headers, cookies and body/);
  await v.locator('.horizon-draft button').click();
  assert.equal(await v.locator('.horizon-draft').count(),0);
  assert.ok(await v.locator('.url').evaluate(input=>document.activeElement===input));
  assert.equal(await v.evaluate(()=>sent.some(m=>m.action==='run')),false);
  assert.deepEqual(errors,[]);
  await v.close();
}

(async()=>{
  const browser=await chromium.launch({executablePath:process.env.CHROMIUM,headless:true,
    args:['--disable-background-networking','--disable-sync']});
  try {
    for (const locale of ['ru','en']) await exercise(browser,locale);
    console.log('Horizon and Voyager links passed in English and Russian');
  } finally { await browser.close(); }
})().catch(error=>{console.error(error);process.exitCode=1;});
