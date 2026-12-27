// Same offline Playwright setup as check.cjs. Only the module bridge is simulated.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const {chromium} = require('playwright-core');
const source = name => fs.readFileSync(path.join(__dirname,name),'utf8');
const html = source('index.html')
    .replace('<!--CSP-->', '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; font-src data:; style-src \'unsafe-inline\'; script-src \'nonce-JDE_NONCE\'">')
    .replace('<!--STYLE-->', () => '<style>' + source('style.css') + '</style>')
    .replace('<!--SCRIPT-->', () => '<script nonce="JDE_NONCE">' +
        source('app.js').replace("post('ready');","window.renderVisualizer = renderVisualizer; post('ready');") + '</script>');

async function verify(browser,locale) {
    const page = await browser.newPage({offline:true});
    const errors = [];
    page.setDefaultTimeout(2800);
    page.on('pageerror',e=>{errors.push(e.message);console.error(e);});
    page.on('request',req=>{if (/^https?:/.test(req.url())) errors.push('Unexpected request');});
    await page.evaluate(()=>{
        window.actions=[];
        window.acquireVsCodeApi=()=>({postMessage:m=>actions.push(structuredClone(m))});
    });
    await page.setContent(html);
    const t = (ru,en)=>locale==='ru'?ru:en;
    const post = data=>page.evaluate(data=>window.dispatchEvent(new MessageEvent('message',{data})),data);
    const click=(ru,en)=>page.getByRole('button',{name:t(ru,en),exact:true}).click();
    const last = action=>page.evaluate(action=>actions.filter(a=>a.action===action).at(-1),action);
    const respond = async (body,headers={'content-type':'application/json'})=>{
        await page.locator('.send').click();
        await post({kind:'result',id:(await last('run')).id,status:200,body,headers});
    };
    const dialog = page.locator('dialog'), query = dialog.locator('input[aria-label=JSONPath]');
    const rows = dialog.locator('.item');
    const search = async path=>{
        await query.fill(path);
        await query.press('Enter');
    };
    const copy = async path=>{
        await search(path);
        await click('Копировать массив','Copy as Array');
        return JSON.parse((await last('copy')).body);
    };
    const explore = ()=>click('JSONPath','JSONPath');
    const source = {items:[{id:1,active:true,name:'<img src=x>',score:12},{id:2,active:false,name:'earth',score:4},{id:3,name:'mars'}],
        'a.b':{'my key':null},'привет':'world',big:Array.from({length:28},(_,i)=>i)};
    await post({kind:'init',locale,profile:'Review',state:{}});
    await page.locator('.welcome .primary').click();
    await page.locator('.url').fill('https://api.example.test/result');
    await respond(JSON.stringify(source));
    const rendered = await page.locator('.result-body .syntax').textContent();
    await explore();
    assert.equal(await query.inputValue(),'$');
    assert.deepEqual(await copy('$.items[*].id'),[1,2,3]);
    assert.deepEqual(await copy('$..id'),[1,2,3]);
    assert.deepEqual(await copy('$.items[-1].id'),[3]);
    assert.deepEqual(await copy('$.items[?(@.active == true)].name'),['<img src=x>']);
    assert.equal(await dialog.locator('img').count(),0);
    assert.deepEqual(await copy('$.items[?@.score >= 10].id'),[1]);
    assert.deepEqual(await copy("$.items[?(@.name == 'mars')].id"),[3]);
    assert.deepEqual(await copy('$.items[?@.active].id'),[1,2]);
    assert.deepEqual(await copy('$.привет'),['world']);
    assert.deepEqual(await copy('$["a.b"][\'my key\']'),[null]);
    await search('$.constructor');
    assert.equal(await rows.count(),0);
    await search('$.items[?(@.score == alert(1))]');
    assert.match(await dialog.locator('.error').first().textContent(),/JSONPath/);
    await search('$.big[*]');
    assert.equal(await rows.count(),12);
    await click('Далее','Next');
    await rows.first().locator('.tool').click();
    assert.equal((await last('copy')).body,'12');
    await rows.first().locator('.bare').click();
    assert.equal(await query.inputValue(),'$.big[12]');
    await page.keyboard.press('Escape');
    assert.equal(await page.locator('.result-body .syntax').textContent(),rendered);
    await page.locator('.result-nav .tabs button').nth(1).click();
    await page.locator('.result-nav .tabs button').first().click();
    await page.setViewportSize({width:490,height:620});
    await explore();
    assert.equal(await query.inputValue(),'$.big[12]');
    assert(await dialog.evaluate(el=>el.scrollWidth<=el.clientWidth+1));
    await click('Готово','Done');
    await respond(JSON.stringify(Array(50000).fill(1)));
    await explore();
    assert.equal(await query.inputValue(),'$');
    await search('$[*]');
    assert.match(await dialog.locator('.error').first().textContent(),/много данных|Too much data/);
    assert.deepEqual(await copy('$[43888]'),[1]);
    await page.keyboard.press('Escape');
    await respond('invalid');
    await explore();
    assert.match(await page.locator('output').textContent(),/JSON/);
    await respond('not JSON',{'content-type':'text/plain'});
    assert.equal(await page.getByRole('button',{name:'JSONPath'}).count(),0);
    const views = await page.evaluate(()=>{
        const data = {title:'Weather',rows:[{name:'<img src=x>',ok:true},{name:'cloudy',ok:false}]};
        const result = renderVisualizer({data,template:'<table style="color:red">{{#each rows}}<tr><td onclick="bad()">{{../title}} {{@index}} {{this.name}} {{#unless ok}}?{{else}}!{{/unless}}</td></tr>{{/each}}</table>'});
        function blocked(template) {
            try { renderVisualizer({data,template}); return false; } catch { return true; }
        }
        return {text:result.textContent, unsafe:!!result.querySelector('[style],[onclick],img'),
            blocked:['<script>bad()</script>', '<img src=x>', '{{#each rows}}', '{{{title}}}',
                '{{#each @root.rows}}'.repeat(16)+'X'+'{{/each}}'.repeat(16)].map(blocked)};
    });
    assert.deepEqual(views,{text:'Weather 0 <img src=x> !Weather 1 cloudy ?',unsafe:false,blocked:Array(5).fill(true)});
    assert.deepEqual(errors,[]);
    await page.close();
}

(async()=>{
    const browser=await chromium.launch({executablePath:process.env.CHROMIUM,headless:true,args:['--disable-background-networking','--disable-sync']});
    try {
        for (const locale of ['ru','en']) await verify(browser,locale);
        console.log('Voyager response explorer checks passed (ru, en)');
    } finally { await browser.close(); }
})().catch(err=>{console.error(err);process.exitCode=1;});
