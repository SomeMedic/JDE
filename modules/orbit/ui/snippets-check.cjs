// Offline UI and clipboard checks. Expose fixture injection only in this test page.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const {chromium} = require('playwright-core');
const read = name => fs.readFileSync(path.join(__dirname,name),'utf8');
const app = read('app.js').replace('function codeDialog(d) {',
    'window.fixture = changes => { closeDialog(); Object.assign(active.r, request(), changes); codeDialog(active); }; function codeDialog(d) {');
const html = read('index.html').replace('<!--STYLE-->',() => '<style>' + read('style.css') + '</style>')
    .replace('<!--SCRIPT-->',() => '<script>' + app + '</script>');
const languages = ['cURL','Python','JavaScript','Go','Java','Rust'];
async function check(browser,locale) {
    const page = await browser.newPage({offline:true});
    page.setDefaultTimeout(4000);
    const errors = [];
    page.on('pageerror',e => errors.push(e.message));
    await page.evaluate(() => {
        window.messages = [];
        window.acquireVsCodeApi = () => ({postMessage:m => messages.push(m)});
    });
    await page.setContent(html);
    await page.evaluate(locale => window.dispatchEvent(new MessageEvent('message',{data:{kind:'init',locale,profile:'Review',state:{}}})),locale);
    await page.locator('.welcome .primary').click();
    await page.locator('.url').fill('https://example.test/simple');
    await page.getByRole('button',{name:locale === 'ru' ? 'Код запроса' : 'Generate Code',exact:true}).click();
    assert.deepEqual(await page.locator('dialog .tabs button').allTextContents(),languages);
    const pre = page.locator('.code-dialog pre');
    assert.doesNotMatch(await pre.textContent(),/ORBIT_TOKEN/);
    const base = {url:'https://example.test/api/:id',method:'POST',pathVariables:[{key:'id',value:'a b'}],
        bodyType:'raw',body:"line '\\ \" $(id) \nПривет 🌓 <img src=x> \\u001b",
        headers:[{key:'X-Demo',value:"a'b $(echo no)"}],auth:{type:'bearer',token:'hidden-fixture'}};
    const show = patch => page.evaluate(value=>fixture(value),{...base,...patch});
    for (const language of languages) {
        await show({});
        await page.locator('dialog').getByRole('button',{name:language,exact:true}).click();
        const code = await pre.textContent();
        assert.match(code,/ORBIT_TOKEN/);
        assert.match(code,/\/api\/a%20b/);
        assert.match(code,/Привет/);
        assert.doesNotMatch(code,/hidden-fixture/);
        assert.equal(await page.locator('dialog img').count(),0);
        await page.locator('dialog .footer button.primary').click();
        assert.equal(await page.evaluate(()=>messages.at(-1).body),code);
    }
    await show({auth:{type:'basic',username:'private-account',token:'private-password'}});
    assert.match(await pre.textContent(),/Basic /);
    assert.doesNotMatch(await pre.textContent(),/private-account|private-password/);
    await show({auth:{type:'none'},headers:[{key:'authorization',value:'Bearer private-header'}]});
    assert.doesNotMatch(await pre.textContent(),/private-header/);
    await show({auth:{type:'key',header:'X-Custom',token:'custom-credential'},bodyType:'form',form:[{key:'a',value:'1 & 2'}]});
    assert.match(await pre.textContent(),/X-Custom/);
    assert.match(await pre.textContent(),/a=1\+%26\+2/);
    assert.doesNotMatch(await pre.textContent(),/custom-credential/);
    for (const invalid of [{method:'GET; echo x'},{method:'HEAD'},{timeoutMs:'7); alert(1); ('},
        {url:'file:///tmp/test'},{url:'http://u:password@example.test/'},{params:[{key:'api_key',value:'private'}]},
        {headers:[{key:'X-Demo',value:'a\r\nAnother: b'}]}, {headers:[{key:'Cookie',value:'forbidden'}]},
        {headers:[{key:'X-A',value:'ok'},{key:'x-A',value:'conflict'}]},
        {bodyType:'multipart'},{bodyType:'base64'},{body:'hidden-fixture'},
        {pathVariables:[{key:'id',value:''}]},{options:{unixSocket:'socket'}},
        {auth:{type:'key',placement:'query'}},{auth:{type:'aws'}},{auth:{type:'digest'}},{auth:{type:'jwt'}}]) {
        await show(invalid);
        assert.equal(await pre.count(),0,JSON.stringify(invalid));
    }
    assert(!await page.evaluate(()=>messages.some(m=>m.action === 'run')));
    assert.deepEqual(errors,[]);
    await page.close();
}
(async()=>{
    const browser = await chromium.launch({executablePath:process.env.CHROMIUM,headless:true,args:['--disable-background-networking','--disable-sync']});
    try {
        for (const locale of ['ru','en']) await check(browser,locale);
        console.log('Voyager HTTP code snippets passed (ru, en)');
    } finally { await browser.close(); }
})().catch(err=>{ console.error(err); process.exitCode = 1; });
