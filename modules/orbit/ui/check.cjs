// Offline integration check. Run with the design workspace's Playwright Core on NODE_PATH.
// Set CHROMIUM to a browser executable and ORBIT_SCREENSHOTS to an optional output directory.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { chromium } = require('playwright-core');

const source = name => fs.readFileSync(path.join(__dirname,name),'utf8');
const html = source('index.html')
    .replace('<!--CSP-->', '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; font-src data:; style-src \'unsafe-inline\'; script-src \'nonce-JDE_NONCE\'">')
    .replace('<!--STYLE-->', () => '<style>' + source('style.css') + '</style>')
    .replace('<!--SCRIPT-->', () => '<script nonce="JDE_NONCE">' + source('app.js') + '</script>');
const output = process.env.ORBIT_SCREENSHOTS;
if (output) fs.mkdirSync(output, {recursive:true});

async function check(browser,locale) {
    const page = await browser.newPage({viewport:{width:1389,height:786}, offline:true});
    const errors = [];
    page.setDefaultTimeout(2800);
    page.on('pageerror',err => { errors.push(err); console.error(err); });
    page.on('console',msg => { if (msg.type() === 'error') errors.push(msg.text()); });
    page.on('request',req => { if (/^https?:/.test(req.url())) errors.push('Unexpected request'); });
    await page.evaluate(() => {
        window.messages = [];
        window.acquireVsCodeApi = () => ({postMessage: m => window.messages.push(structuredClone(m))});
    });
    const post = data => page.evaluate(data => window.dispatchEvent(new MessageEvent('message',{data})), data);
    const last = action => page.evaluate(action => window.messages.filter(m => m.action === action).at(-1),action);
    const init = state => post({kind:'init',locale,profile:'Review',state});
    const t = (ru,en) => locale === 'ru' ? ru : en;
    const shot = async name => {
        await page.evaluate(async () => { await document.fonts.ready; });
        if (output) await page.screenshot({animations:'disabled',path:path.join(output,locale + '-' + name + '.png')});
        assert.deepEqual(errors,[]);
        const overflow = await page.evaluate(() => [...document.querySelectorAll('main, .topbar, #library, .page, .editor, .result-head, .send-line, .request-panel, .response, .req-head')]
            .filter(n => n.scrollWidth > n.clientWidth + 1).map(n => [n.className,n.clientWidth,n.scrollWidth]));
        assert.deepEqual(overflow,[],name + ': ' + JSON.stringify(overflow));
    };
    await page.setContent(html);
    assert.deepEqual(await last('ready'),{action:'ready'});
    await init({});
    const collections = page.locator('.nav-collections');
    const library = page.locator('#library');
    const find = page.locator('#filter');
    await shot('welcome');
    assert.equal(await page.locator('aside').count(),0);
    assert.equal(await page.locator('main').evaluate(el=>el.clientWidth),page.viewportSize().width);
    await collections.click();
    assert.equal(await collections.getAttribute('aria-expanded'),'true');
    await collections.click();
    assert(await library.isHidden());
    await collections.click();
    await page.locator('.welcome h1').click();
    assert(await library.isHidden());
    assert.match(await page.locator('.welcome .bare').textContent(),/Aurora API/);
    await page.locator('.welcome .bare').click();
    assert.equal(await last('run'),undefined);
    assert.equal(await page.locator('.url').inputValue(),'{{base_url}}/v1/missions/aurora-7?include=telemetry');
    await page.locator('.send').click();
    const req = await last('run');
    assert.equal(req.request.url,'https://api.aurora.test/v1/missions/aurora-7?include=telemetry');
    const result = {kind:'result',id:req.id,status:200,statusText:'OK',body:JSON.stringify({id:'aurora-7',name:'Aurora VII',status:'in_orbit',altitude_km:412.6,crew:3,telemetry:{battery:98,signal:'stable'}}),elapsedMs:128,bytes:284,
        timing:{headersMs:115,downloadMs:13},cookies:['s=private-cookie; Secure; HttpOnly'],headers:{server:'Test','content-type':'application/json','set-cookie':'s=private-cookie'}};
    await post(result);
    await shot('request');
    const pane = await page.locator('.panes').boundingBox();
    await collections.click();
    assert.deepEqual(await page.locator('.panes').boundingBox(),pane);
    await shot('collections');
    assert(await find.evaluate(el=>document.activeElement===el));
    const folder = library.locator('.folder').first();
    await folder.click();
    assert.equal(await folder.getAttribute('aria-expanded'),'false');
    assert(await folder.evaluate(el=>document.activeElement===el));
    await page.keyboard.press('Enter');
    assert.equal(await folder.getAttribute('aria-expanded'),'true');
    await find.fill('no-such-request');
    await library.locator('.empty button').click();
    assert.equal(await find.inputValue(),'');
    await page.keyboard.press('Escape');
    assert(await library.isHidden());
    assert(await collections.evaluate(el=>document.activeElement===el));
    await page.keyboard.press('Meta+f');
    await find.fill('aurora-7');
    await find.press('Enter');
    assert(await library.isHidden());
    assert.equal(await page.locator('.doc').count(),0);
    await page.setViewportSize({width:320,height:470});
    await collections.click();
    await shot('compact-menu');
    const bounds = await library.boundingBox();
    assert(bounds.x>=0 && bounds.x+bounds.width<=320 && bounds.y+bounds.height<=470);
    await page.keyboard.press('Escape');
    await page.setViewportSize({width:1389,height:786});
    assert.equal(await page.locator('.result-nav .tabs .count').last().textContent(),'2/3');
    await page.locator('.result-nav .tabs button').last().click();
    await shot('tests');
    await page.locator('.result-nav .tabs button').first().click();
    await page.setViewportSize({width:980,height:600});
    await shot('compact');
    await page.setViewportSize({width:490,height:620});
    await shot('split');
    await page.setViewportSize({width:1389,height:786});
    await page.locator('.request-panel .tabs button').nth(3).click();
    await page.locator('.auth select').first().selectOption('bearer');
    await page.locator('.auth input[type=password]').fill('private-token');
    await page.locator('.save').click();
    await page.locator('dialog .primary').click();
    await page.locator('.send').click();
    const auth = await last('run');
    assert.equal(auth.request.headers.Authorization,'Bearer private-token');
    await post({...result,id:auth.id});
    const saved = await last('persist');
    assert(!JSON.stringify(saved).includes('private-'));
    assert(!JSON.stringify(saved).includes('battery'));
    await collections.click();
    await page.locator('.group .collection').first().click();
    await shot('collection');
    await page.locator('.section .primary').click();
    await shot('runner');
    await page.locator('.page .item input').evaluateAll(nodes => nodes.slice(1).forEach(n => n.click()));
    await page.locator('.section .primary').click();
    await post({...result,id:(await last('run')).id});
    await shot('report');
    await page.locator('.nav-history').click();
    await shot('history');
    await page.locator('.filters input').fill('no-match');
    assert.equal(await page.locator('.history .item').count(),0);
    await page.locator('.filters input').fill('aurora');
    assert(await page.locator('.history .item').count() > 0);
    await page.locator('.nav-mock').click();
    await shot('mock');
    await page.locator('.env').click();
    await page.locator('dialog').getByText(t('Все окружения','All Environments')).click();
    await shot('environment');
    await page.locator('.topbar > .tool').click();
    await shot('settings');
    await init(saved.state);
    await collections.click();
    await page.locator('.leaf').first().click();
    assert(!await page.locator('.result-head').count());
    assert(!await page.locator('body').textContent().then(s => s.includes('private-token')));
    await collections.click();
    await page.locator('.leaf').last().click();
    await page.locator('.send').click();
    const ws = await last('run');
    await post({kind:'connected',id:ws.id,body:'OK'});
    await post({kind:'message',id:ws.id,body:'<script>window.injected=true</script>'});
    await page.locator('.composer textarea').fill('hello');
    await page.locator('.composer .primary').click();
    assert.equal((await last('send')).body,'hello');
    await shot('stream');
    assert.equal(await page.evaluate(() => !!window.injected),false);
    await page.locator('.send').click();
    assert.equal((await last('finish')).id,ws.id);
    await post({kind:'error',id:ws.id,body:'Test error'});
    await shot('error');
    const importText = async s => {
        await page.locator('.nav-import').click();
        await page.locator('dialog textarea').fill(s);
        await page.locator('dialog .primary').click();
    };
    await init({});
    await importText(JSON.stringify({info:{name:'Postman'},item:[{name:'Folder',item:[{name:'Query',request:{
        url:{raw:'https://example.test/items?api_key=private-query&limit=5'},method:'POST',
        header:[{key:'X-API-Key',value:'private-key'}],body:{raw:'{"password":"private-body"}'}
    }}]}]}));
    assert(!JSON.stringify(await last('persist')).includes('private-'));
    await page.locator('.section .soft').click();
    await shot('export');
    await page.locator('dialog .primary').click();
    const exported = await last('export');
    assert(!exported.body.includes('private-'));
    assert.equal(JSON.parse(exported.body).collection.requests[0].folder,'Folder');
    await importText(exported.body);
    await importText(JSON.stringify({openapi:'3.0.0',info:{title:'Schema'},servers:[{url:'https://example.test'}],
        paths:{'/items/{id}':{get:{summary:'Get item'}}}}));
    assert.equal((await last('persist')).state.collections.at(-1).requests[0].url,'https://example.test/items/{{id}}');
    await importText("curl -X POST -H 'Authorization: Bearer private-token' --data 'payload' https://example.test");
    await page.locator('.req-head .tool').first().click();
    await shot('code');
    await page.locator('dialog .primary').click();
    const copy = await last('copy');
    assert(copy.body.includes('payload') && !copy.body.includes('private-token'));
    await page.locator('.send').click();
    assert.equal((await last('run')).request.headers.Authorization,'Bearer private-token');
    await init({});
    await page.locator('.welcome .primary').click();
    const tab = async index => page.locator('.request-panel .tabs button').nth(index).click();
    await page.locator('.url').fill('https://example.test/endpoint');
    await page.keyboard.press('Control+f');
    await find.fill('keep this draft');
    await page.keyboard.press('Escape');
    assert.equal(await page.locator('.url').inputValue(),'https://example.test/endpoint');
    await tab(3);
    await page.locator('.auth select').first().selectOption('bearer');
    await page.locator('.auth button').click();
    const inputs = page.locator('dialog input');
    await inputs.first().fill('demo');
    assert.equal(await inputs.nth(1).inputValue(),'https://example.test');
    await inputs.last().fill('private-pass');
    await shot('keychain');
    await page.locator('dialog .primary').click();
    assert.equal((await last('connect')).origin,'https://example.test');
    await post({kind:'connections',connections:[{name:'demo',origin:'https://example.test'}]});
    await page.locator('.send').click();
    assert.equal((await last('run')).request.connection,'demo');
    await page.locator('.send').click();
    assert.equal((await last('cancel')).id,(await last('run')).id);
    await init({});
    await page.locator('.welcome .primary').click();
    const names = {soap:'SOAP',graphql:'GraphQL','graphql-ws':'GraphQL WS',ws:'WebSocket',socketio:'Socket.IO',sse:'SSE',
        grpc:'gRPC',data:'Data / SQL',ai:'AI',mqtt:'MQTT',kafka:'Kafka',mcp:'MCP',webhook:'Webhook'};
    for (const [protocol,label] of Object.entries(names)) {
        await page.locator('.method-button').click();
        await page.locator('dialog').getByRole('button',{name:label,exact:true}).click();
        if (protocol !== 'webhook') await page.locator('.url').fill('https://example.test');
        if (protocol === 'grpc') {
            await tab(-1);
            await page.locator('[aria-label=clientKey]').fill('private-tls');
            await shot('grpc');
        }
        if (protocol === 'mcp') {
            await page.locator('.body-tools select').selectOption('stdio');
            await page.locator('.url').fill('demo-mcp');
            await shot('mcp');
        }
        if (protocol === 'webhook') {
            await tab(-1);
            await page.locator('[aria-label=hmacSecret]').fill('private-hmac');
        }
        await page.locator('.send').click();
        const run = await last('run');
        assert.equal(run.request.protocol,protocol);
        if (protocol === 'mcp') assert.equal(run.request.options.transport,'stdio');
        if (protocol === 'webhook') assert.equal(run.request.options.requireSignature,true);
        if (protocol === 'grpc') assert.equal(run.request.options.clientKey,'private-tls');
        await post({...result,id:run.id,status:protocol === 'grpc' ? 3 : 200});
        if (protocol === 'grpc') assert(await page.locator('.result-head .failure').count());
    }
    await page.locator('.save').click();
    await page.locator('dialog input:visible').nth(1).fill('Saved');
    await page.locator('dialog .primary').click();
    const savedHook = await last('persist');
    assert.equal(savedHook.state.collections[0].requests[0].options.requireSignature,true);
    assert(!JSON.stringify(savedHook).includes('private-'));
    await collections.click();
    await find.fill('pluto');
    await shot('empty-search');
    await page.close();
    console.log(locale + ': OK');
}
(async () => {
    const browser = await chromium.launch({executablePath:process.env.CHROMIUM,headless:true,args:['--disable-background-networking','--disable-sync']});
    try {
        if (process.env.JDE_ORBIT_BIN) await require('./live.cjs')(browser, process.env.JDE_ORBIT_BIN);
        await check(browser,'ru');
        await check(browser,'en');
    }
    finally { await browser.close(); }
})().catch(err => {console.error(err); process.exitCode = 1;});
