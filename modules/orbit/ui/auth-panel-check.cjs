// Same offline Playwright setup as check.cjs. Only the module bridge is simulated.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const {chromium} = require('playwright-core');
const source = name => fs.readFileSync(path.join(__dirname,name),'utf8');
const html = source('index.html')
    .replace('<!--CSP-->', '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; font-src data:; style-src \'unsafe-inline\'; script-src \'nonce-JDE_NONCE\'">')
    .replace('<!--STYLE-->', () => '<style>' + source('style.css') + '</style>')
    .replace('<!--SCRIPT-->', () => '<script nonce="JDE_NONCE">' + source('app.js') + '</script>');

async function check(browser,locale) {
    const page = await browser.newPage({offline:true,viewport:{width:1250,height:755}});
    const errors = [];
    page.setDefaultTimeout(2800);
    page.on('pageerror',err=>errors.push(err.message));
    page.on('request',req=>{if (/^https?:/.test(req.url())) errors.push('Unexpected request');});
    await page.evaluate(()=>{
        window.actions=[];
        window.acquireVsCodeApi=()=>({postMessage:m=>actions.push(structuredClone(m))});
    });
    const post = data=>page.evaluate(data=>window.dispatchEvent(new MessageEvent('message',{data})),data);
    const latest = action=>page.evaluate(a=>actions.findLast(m=>m.action===a),action);
    const t = (ru,en)=>locale==='ru'?ru:en;
    await page.setContent(html);
    await post({kind:'init',locale,profile:'Review',state:{}});
    await page.locator('.welcome .bare').click();
    await page.locator('.request-panel .tabs button').nth(3).click();
    const auth = page.locator('.request-panel');
    const field = (ru,en)=>auth.getByLabel(t(ru,en||ru),{exact:true});
    const choose = type=>field('Тип авторизации','Auth type').selectOption(type);
    const algorithm = value=>field('Алгоритм','Algorithm').selectOption(value);
    const send = async (type,fields) => {
        await page.locator('.send').click();
        const {id,request} = await latest('run');
        const {signAuth,...plain} = request;
        assert.equal(signAuth.type,type);
        assert.equal(plain.options.followRedirects,false);
        assert.equal(plain.options.useCookies,false);
        assert(!JSON.stringify(plain).includes('private-'));
        for (const [k,v] of Object.entries(fields)) assert.equal(signAuth[k],v);
        await post({kind:'result',id,status:200,body:'private-server-echo',headers:{}});
        assert(!JSON.stringify(await latest('persist')).includes('private-'));
        assert.deepEqual(errors,[]);
    };
    await choose('digest');
    await field('Пользователь','User').fill('private-name');
    await field('Пароль','Password').fill('private-password');
    await send('digest',{username:'private-name',token:'private-password'});

    await choose('key');
    await field('Добавить в','Add to').selectOption('query');
    await field('Имя параметра','Parameter Name').fill('access');
    await field('Значение','Value').fill('private-query');
    await send('key',{token:'private-query',placement:'query',header:'access'});

    await choose('jwt');
    await field('Общий секрет','Shared Secret').fill('private-secret');
    await field('Данные JWT · JSON','JWT Payload · JSON').fill('{"sub":"private-subject"}');
    await send('jwt',{secretKey:'private-secret',payload:'{"sub":"private-subject"}'});
    await algorithm('ES256');
    const privateKey = field('Закрытый ключ PKCS#8','PKCS#8 Private Key');
    assert.equal(await privateKey.inputValue(),'');
    await privateKey.fill('private-pem');
    await send('jwt',{algorithm:'ES256',secretKey:'private-pem'});

    await choose('oauth1');
    await field('Consumer Key').fill('private-client');
    await field('Consumer Secret').fill('private-secret');
    await send('oauth1',{consumerKey:'private-client',consumerSecret:'private-secret'});
    await algorithm('RSA-SHA256');
    await privateKey.fill('private-pem');
    await send('oauth1',{algorithm:'RSA-SHA256',secretKey:'private-pem',consumerSecret:undefined});

    await choose('hawk');
    await field('Hawk ID').fill('private-hawk-id');
    await field('Hawk Key').fill('private-secret');
    await field('Хеш тела запроса','Payload Hash').uncheck();
    await send('hawk',{secretKey:'private-secret',includeHash:false});

    await choose('edgegrid');
    await field('Client Token').fill('private-client');
    await field('Client Secret').fill('private-secret');
    await field('Access Token').fill('private-token');
    await send('edgegrid',{clientToken:'private-client',clientSecret:'private-secret',token:'private-token'});
    await page.locator('.save').click();
    await page.locator('dialog .primary').click();
    const saved = await latest('persist');
    assert(!JSON.stringify(saved).includes('private-'));
    assert(saved.state.collections.some(c=>c.requests.some(r=>r.auth.type==='edgegrid')));
    assert.deepEqual(errors,[]);
    await page.close();
    console.log(locale + ': Voyager HTTP auth panel passed.');
}
(async () => {
    const browser = await chromium.launch({executablePath:process.env.CHROMIUM,headless:true,args:['--disable-background-networking','--disable-sync']});
    try { await check(browser,'ru'); await check(browser,'en'); }
    finally { await browser.close(); }
})().catch(err=>{console.error(err);process.exitCode=1;});
