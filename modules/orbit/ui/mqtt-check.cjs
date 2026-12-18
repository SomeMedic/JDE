// Exercise MQTT controls in both languages with a local, offline module bridge.
// Independent Rust wire tests cover 3.1.1 and MQTT 5 brokers.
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
    const page = await browser.newPage({offline:true});
    page.setDefaultTimeout(4000);
    const errors = [];
    page.on('pageerror',e => {errors.push(e.message); console.error(e);});
    page.on('request',req => { if (/^https?:/.test(req.url())) errors.push('Unexpected request'); });
    await page.evaluate(() => {
        window.framesSent = [];
        window.acquireVsCodeApi = () => ({postMessage:m => framesSent.push(structuredClone(m))});
    });
    await page.setContent(html);
    const post = data => page.evaluate(data => window.dispatchEvent(new MessageEvent('message',{data})),data);
    const sent = action => page.evaluate(action => framesSent.filter(m => m.action === action).at(-1),action);
    const t = (ru,en) => locale === 'ru' ? ru : en;
    const click = (ru,en) => page.getByRole('button',{name:t(ru,en),exact:true}).click();
    const field = (ru,en) => page.getByLabel(t(ru,en),{exact:true});
    const messages = () => click('Сообщения','Messages');
    await post({kind:'init',locale,profile:'Review',state:{}});
    await page.locator('.welcome .primary').click();
    await page.locator('.method-button').click();
    await page.getByText('MQTT',{exact:true}).click();
    await page.locator('.url').fill('mqtt://127.0.0.1');
    assert.equal(await field('Операция','Operation').inputValue(),'CONNECT');
    await click('Настройки','Options');
    const version = field('Версия MQTT','MQTT Version');
    assert.equal(await version.inputValue(),'5');
    const reconnect = field('Переподключаться при обрыве','Auto Reconnect');
    assert.equal(await reconnect.isChecked(),false);
    await reconnect.check();
    await version.selectOption('3.1.1');
    const properties = field('Свойства сообщения · JSON','Message Properties · JSON');
    assert.equal(await properties.count(),0);
    await version.selectOption('5');
    await field('Тема','Topic').fill('lab/telemetry');
    await field('QoS','QoS').selectOption('1');
    await field('Формат сообщения','Message Format').selectOption('json');
    await properties.fill('{"responseTopic":"reply"}');
    await page.locator('.send').click();
    const {id,request} = await sent('run');
    assert.equal(request.method,'CONNECT');
    assert.equal(request.options.mqttVersion,'5');
    assert.equal(request.options.autoReconnect,true);
    assert.deepEqual(request.options.mqttProperties,{responseTopic:'reply'});
    await post({kind:'connected',body:'MQTT',id});
    for (const [width,height] of [[980,620],[520,610],[1280,800]]) {
        await page.setViewportSize({width,height});
        assert(await page.locator('.composer').evaluate(n => n.scrollWidth <= n.clientWidth + 1));
        assert(await page.locator('.composer textarea').evaluate(n => n.clientWidth >= 180));
        if (process.env.ORBIT_MQTT_ARTIFACTS) await page.screenshot({path:path.join(process.env.ORBIT_MQTT_ARTIFACTS,locale+'-'+width+'.png')});
    }
    await click('Подписаться','Subscribe');
    assert.equal((await sent('subscribe')).topic,'lab/telemetry');
    const editor = page.locator('.composer textarea');
    await editor.fill('not valid JSON');
    await page.locator('.composer .primary').click();
    assert.equal(await sent('send'),undefined);
    assert.match(await page.locator('.events .error').innerText(),/JSON/);
    await editor.fill('{"rpm":24}');
    await page.locator('.composer .primary').click();
    const live = await sent('send');
    assert.equal(live.qos,1);
    assert.equal(live.mqttFormat,'json');
    assert.deepEqual(live.mqttProperties,{responseTopic:'reply'});
    await messages();
    await click('Сохранить сообщение','Save Message');
    const newCollection = field('Название коллекции','Collection name');
    if (await newCollection.isVisible()) await newCollection.fill('Lab');
    await page.locator('dialog .footer .primary').click();
    assert.equal(await page.locator('dialog[open]').count(),0,await page.locator('dialog').textContent());
    await editor.fill('');
    await messages();
    await page.locator('dialog .row').last().click();
    assert.equal(await editor.inputValue(),'{"rpm":24}');
    for (const rpm of [11,22]) await post({id,kind:'message',topic:'lab/telemetry',qos:1,body:JSON.stringify({rpm,info:{temp:-5}})});
    await page.locator('.stream').getByText('{"rpm":22,"info":{"temp":-5}}').waitFor();
    await messages();
    await click('Полученные','Received');
    assert.equal(await page.locator('.stream .item').count(),2);
    await messages();
    await click('График телеметрии','Telemetry Chart');
    await page.locator('dialog canvas').waitFor();
    await page.getByRole('checkbox',{name:'info.temp'}).check();
    await field('График','Chart').selectOption('bars');
    await post({id,kind:'message',topic:'lab/telemetry',qos:1,body:'{"rpm":36,"info":{"temp":-2}}'});
    await page.locator('dialog').getByText(/rpm 36/).waitFor();
    if (process.env.ORBIT_MQTT_ARTIFACTS) await page.screenshot({path:path.join(process.env.ORBIT_MQTT_ARTIFACTS,locale+'-chart.png')});
    assert(await page.locator('dialog canvas').evaluate(c => c.getContext('2d').getImageData(0,0,c.width,c.height).data.some(v => v)));
    await click('Готово','Done');
    await click('Отключиться','Disconnect');
    assert.equal((await sent('finish')).id,id);
    assert.deepEqual(errors,[]);
    await page.close();
}

(async () => {
    const browser = await chromium.launch({executablePath:process.env.CHROMIUM,headless:true,args:['--disable-background-networking','--disable-sync']});
    try {
        for (const locale of ['ru','en']) await check(browser,locale);
        console.log('MQTT UI, message reuse, filters and live telemetry OK · ru + en');
    } finally { await browser.close(); }
})().catch(err => {console.error(err); process.exitCode = 1;});
