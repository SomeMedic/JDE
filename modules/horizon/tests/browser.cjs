'use strict';
// Optional smoke test with the same local Chrome and playwright-core as links.cjs.
// The host sends navigation fixtures; this page has no access to the network.
const assert = require('node:assert/strict');
const {readFileSync, mkdirSync} = require('node:fs');
const {join} = require('node:path');
const {chromium} = require('playwright-core');
const read = p => readFileSync(join(__dirname, p), 'utf8');

function host() {
  window.sent = [];
  window.emit = data => dispatchEvent(new MessageEvent('message',{data}));
  window.frame = key => sent.findLast(m => m.op===key || m.action===key);
  window.acquireVsCodeApi = () => ({
    postMessage(raw) {
      const message = structuredClone(raw);
      sent.push(message);
      if (message.operation==='save') {
        setTimeout(() => emit({kind:'state', id:message.id, revision:message.revision+1}), 1);
      }
    }
  });
}
function documentText() {
  return read('../ui/index.html')
    .replace('<!--CSP-->', () => read('../../../native/crates/app/src/workbench/jde_modules/panel_csp.html'))
    .replace('<!--TRANSIT-->', () => read('../../../port/preview/icons/pebble/horizon.svg'))
    .replace('/*CSS*/', () => [read('../../strata/ui/fonts.css'),read('../ui/style.css'),read('../ui/inspector.css')].join('\n'))
    .replace('/*JS*/', () => ['('+host.toString()+')()',read('../ui/inspector.js'),read('../ui/app.js')].join('\n;\n'));
}
const state = locale => ({
  kind:'state',id:'',revision:0,locale,project:'Nord',horizonNavigator:1,
  servers:[{name:'Vite',url:'http://localhost:5173/'}],
  value:{
    tabs:[{id:'t1',title:'',url:''}],active:'t1',bookmarks:[],history:[],servers:[],
    settings:{search:'google',restore:true,history:true,zoom:100,home:''}
  },
});
async function smoke(page) {
  const errors=[];
  page.on('pageerror',e=>errors.push(e.message));
  page.on('console',m=>{if(m.type()==='error')errors.push(m.text());});
  await page.setContent(documentText());
  const click = cmd => page.click('button[data-cmd="'+cmd+'"]');
  const send = m => page.evaluate(m=>emit(m),m);
  const native = (event,extra={}) => send({kind:'browser',tab:'t1',event,...extra});
  const frame = key => page.evaluate(k=>frame(k),key);
  async function rects(count) {
    await page.waitForFunction(n=>frame('layout')?.rects?.length===n,count,{timeout:1800});
    const {rects,width,height}=await frame('layout');
    const [x,y]=await page.evaluate(()=>[
      document.querySelector('#controls').getBoundingClientRect().bottom,
      document.querySelector('#dock').hidden?innerHeight:document.querySelector('#dock').getBoundingClientRect().top
    ]);
    for(const r of rects) {
      assert.ok(r.x>=0 && r.w>0 && r.x+r.w<=width);
      assert.ok(r.y>=x && r.h>0 && r.y+r.h<=Math.min(height,y));
    }
    return rects;
  }
  async function capture(label) {
    if(!process.env.HORIZON_CAPTURE)return;
    mkdirSync(process.env.HORIZON_CAPTURE,{recursive:true});
    await page.screenshot({path:join(process.env.HORIZON_CAPTURE,label+'.png')});
  }
  assert.deepEqual(await frame('ready'),{action:'ready'});
  await send(state('ru'));
  await rects(0);
  assert.equal(await page.$eval('#location',e=>e.placeholder),'Поиск или адрес сайта');
  await capture('horizon-start');
  await page.type('#location','localhost:5173');
  await page.keyboard.press('Enter');
  assert.equal((await frame('load')).url,'http://localhost:5173/');
  const [surface]=await rects(1);
  assert.equal(surface.w,1190);
  await native('navigation',{url:'http://localhost:5173/',title:'Nord <svg onload="fail()">',progress:1,loading:false});
  await click('bookmark');
  await page.waitForFunction(()=>frame('horizon').args.value.bookmarks.length===1);
  assert.equal((await frame('horizon')).args.value.history.length,1);
  await click('options');
  await rects(0);
  await click('bookmarks');
  assert.equal(await page.$$eval('#entries [onload]',a=>a.length),0);
  assert.match(await page.$eval('#entries',e=>e.textContent),/Nord <svg/);
  await click('return');
  await rects(1);
  await click('inspector');
  const [desktop,mobile]=await rects(2);
  assert.ok(desktop.x+desktop.w < mobile.x);
  assert.equal(Math.round(desktop.w/desktop.scale),1280);
  assert.equal(Math.round(mobile.w/mobile.scale),390);
  assert.equal((await frame('probe')).command.op,'snapshot');
  await capture('horizon-frames');
  await click('options');
  await rects(0);
  await click('return');
  const [left,right]=await rects(2);
  assert.ok(left.x+left.w<right.x);
  await click('rotate');
  const [wide,rotated]=await rects(2);
  assert.equal(Math.round(rotated.w/rotated.scale),844);
  assert.ok(wide.x+wide.w<rotated.x);
  await page.setViewportSize({width:420,height:540});
  await page.waitForFunction(()=>frame('layout').width===420);
  await rects(2);
  await click('inspector');
  await rects(1);
  await native('shortcut',{key:'find'});
  await page.type('#findText','example');
  await page.keyboard.press('Enter');
  assert.equal((await frame('find')).text,'example');
  await native('find',{found:false});
  assert.equal(await page.$eval('#findResult',e=>e.textContent),'Не найдено');
  await click('findClose');
  await click('options');
  await click('settings');
  await rects(0);
  await capture('horizon-settings');
  await page.selectOption('#engine','duckduckgo');
  await page.click('#record');
  await click('saveSettings');
  await rects(1);
  await page.waitForFunction(()=>!frame('horizon').args.value.settings.history);
  assert.equal((await frame('horizon')).args.value.history.length,0);
  const nav=await frame('horizon_navigator');
  await send({kind:'horizon_navigation',revision:nav.revision,tool:'new'});
  await rects(0);
  assert.equal(await page.evaluate(()=>document.activeElement.id),'location');
  await page.keyboard.type('hello world');
  await page.keyboard.press('Enter');
  assert.equal((await frame('load')).url,'https://duckduckgo.com/?q=hello%20world');
  const second=await frame('horizon_navigator');
  const row=second.rows.findIndex(r=>r.kind==='webtab'&&r.selected);
  assert.ok(row>0);
  await send({kind:'horizon_navigation',revision:second.revision,row,menu:true});
  assert.equal((await frame('close')).tab,(await frame('load')).tab);
  assert.equal((await frame('layout')).tab,'t1');
  await native('navigation',{url:'https://example.org/'+'x'.repeat(4096),title:'Invalid URL'});
  await rects(0);
  assert.match(await page.$eval('#sheet',e=>e.textContent),/Адрес не поддерживается/);
  await page.click('#sheet [data-cmd=reload]');
  await rects(1);
  await native('download',{name:'sample.txt',status:'started'});
  await native('download',{name:'sample.txt',status:'finished'});
  await click('options');
  await click('downloads');
  assert.match(await page.$eval('#entries',e=>e.textContent),/Сохранено/);
  await send({...state('en'),id:'restore',revision:45});
  assert.equal(await page.$eval('#location',e=>e.placeholder),'Search or enter address');
  assert.deepEqual(errors,[]);
  console.log('Horizon chrome OK: offline CSP, Russian + English, navigation, saved state, menus, two viewports, search, download events.');
}

(async()=>{
  const browser=await chromium.launch({
    headless:true,executablePath:process.env.CHROME_BIN||process.env.CHROMIUM,
    args:['--disable-background-networking','--disable-extensions','--disable-sync','--no-first-run']
  });
  try {await smoke(await browser.newPage({offline:true,viewport:{width:1190,height:730}}));}
  finally {await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
