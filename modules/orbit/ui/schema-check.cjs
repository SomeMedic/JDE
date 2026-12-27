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
const scalar = name => ({kind:'SCALAR',name});
const required = ofType => ({kind:'NON_NULL',ofType});
const object = name => ({kind:'OBJECT',name});
const schema = {data:{__schema:{
    queryType:{name:'Read'},mutationType:{name:'Write'},subscriptionType:{name:'Updates'},
    types:[
        {...object('Read'),fields:[{name:'station',description:'<img src=x onerror=alert(1)>',type:required(object('Station')),
            args:[{name:'id',type:required(scalar('ID'))},{name:'limit',type:scalar('Int')}]}]},
        {...object('Station'),fields:[{name:'name',type:scalar('String')},{name:'orbit',type:object('Orbit')}]},
        {...object('Orbit'),fields:[{name:'altitude',type:scalar('Float')}]},
        {...object('Updates'),fields:[{name:'listen',type:object('Station')}]},
        {...object('Write'),fields:[{name:'save',type:scalar('Boolean'),args:[{name:'data',type:required({kind:'LIST',ofType:required({kind:'INPUT_OBJECT',name:'Details'})})}]}]},
        {kind:'INPUT_OBJECT',name:'Details',inputFields:[{name:'visible',type:required(scalar('Boolean'))}]}
    ]
}}};

async function check(browser,locale) {
    const page = await browser.newPage({offline:true});
    page.setDefaultTimeout(3500);
    const errors = [];
    page.on('pageerror',e => { errors.push(e.message); console.error(e); });
    page.on('request',req => { if (/^https?:/.test(req.url())) errors.push('Unexpected request'); });
    await page.evaluate(() => {
        window.runs = [];
        window.acquireVsCodeApi = () => ({postMessage:m => { if (m.action === 'run') runs.push(structuredClone(m)); }});
    });
    await page.setContent(html);
    const post = data => page.evaluate(data => window.dispatchEvent(new MessageEvent('message',{data})),data);
    const sent = () => page.evaluate(() => runs);
    const reply = async (json,status = 200) => post({kind:'result',id:(await sent()).at(-1).id,status,headers:{},body:JSON.stringify(json)});
    const click = (ru,en) => page.getByRole('button',{name:locale === 'ru' ? ru : en,exact:true}).click();
    const protocol = async name => {
        await page.locator('.method-button').click();
        await page.getByText(name,{exact:true}).click();
    };
    const schemaButton = () => click('Схема','Schema');
    const submit = () => page.locator('dialog .footer .primary').click();
    const body = page.locator('.code-input');
    const variables = page.locator('.payload .field textarea');
    await post({kind:'init',locale,profile:'Review',state:{}});
    await page.locator('.welcome .primary').click();
    await protocol('GraphQL');
    await page.locator('.url').fill('https://api.example.test/graphql');
    await body.fill('query Private { private }');
    await variables.fill('{ INVALID');
    await schemaButton();
    assert.deepEqual(await sent(),[]);
    await click('Загрузить схему','Load Schema');
    const [introspection] = await sent();
    assert.match(introspection.request.body,/__schema/);
    assert(!JSON.stringify(introspection).includes('private'));
    assert(!('variables' in introspection.request.options));
    await reply({errors:[{message:'Disabled'}]});
    assert.equal(await page.locator('dialog .error').first().textContent(),'Disabled');
    await click('Загрузить схему','Load Schema');
    await reply(schema);
    assert.equal(await page.locator('dialog img').count(),0);
    await page.locator('dialog select').first().selectOption('mutation');
    assert.match(await page.locator('dialog pre').textContent(),/mutation Save\(\$data: \[Details!\]!\)[\s\S]*"visible": false/);
    await page.locator('dialog select').first().selectOption('query');
    await page.getByRole('checkbox',{name:'orbit'}).check();
    await page.getByRole('checkbox',{name:'altitude'}).check();
    await submit();
    assert.match(await body.inputValue(),/query Station\(\$id: ID!\)[\s\S]*orbit \{\s+altitude/);
    assert.deepEqual(JSON.parse(await variables.inputValue()),{id:'1'});
    await body.fill('query Q { alias: station(id:"{}") { orbit { al } } }');
    await body.evaluate(n => { n.selectionStart = n.selectionEnd = n.value.indexOf(' al }') + 3; });
    await body.press('Control+Space');
    await page.locator('dialog .row').filter({hasText:'altitude'}).click();
    assert.match(await body.inputValue(),/orbit \{ altitude \}/);
    await click('Проверить поля','Check Fields');
    assert.match(await page.locator('output').textContent(),/Неизвестных полей не найдено|No unknown fields/);
    await body.fill('query { station(id: "1") { bad } }');
    await click('Проверить поля','Check Fields');
    assert.match(await page.locator('output').textContent(),/Station.bad/);
    await page.locator('.url').fill('https://api.example.test/other');
    await click('Проверить поля','Check Fields');
    assert.match(await page.locator('output').textContent(),/Сначала откройте схему|Open a schema first/);
    await schemaButton();
    await click('Загрузить схему','Load Schema');
    await page.keyboard.press('Escape');
    await reply(schema);
    await schemaButton();
    assert.equal(await page.locator('dialog pre').count(),0);
    await page.keyboard.press('Escape');
    await protocol('GraphQL WS');
    await schemaButton();
    await page.locator('dialog textarea').fill(JSON.stringify(schema));
    await click('Открыть JSON','Open JSON');
    await submit();
    assert.match(await body.inputValue(),/^subscription Listen/);
    await protocol('gRPC');
    await page.locator('.url').fill('');
    await page.locator('.request-panel .tabs button').last().click();
    await page.getByLabel('.proto',{exact:true}).fill('syntax = "proto3";');
    await page.locator('.request-panel .tabs button').nth(2).click();
    await click('Методы','Methods');
    await click('Прочитать .proto','Read .proto');
    const local = (await sent()).at(-1).request;
    assert.equal(local.options.proto,'syntax = "proto3";');
    assert.equal(local.options.discover,true);
    assert.deepEqual(local.headers,{});
    await reply([{rpc:'demo.S/Local',input:'Req',output:'Reply',example:{id:5}}],0);
    await submit();
    assert.match(await body.inputValue(),/^subscription Listen/);
    await page.locator('.request-panel .tabs button').last().click();
    await page.getByLabel('.proto',{exact:true}).fill('');
    await page.locator('.request-panel .tabs button').nth(2).click();
    await page.locator('.url').fill('grpcs://api.example.test:443');
    await body.fill('');
    await click('Методы','Methods');
    assert.equal((await sent()).length,4);
    await click('Рефлексия сервера','Server Reflection');
    assert.equal((await sent()).at(-1).request.options.discover,true);
    await reply([{rpc:'demo.S/Send',input:'Req',output:'Reply',clientStreaming:true,example:{id:3}}],0);
    assert.match(await page.locator('dialog').textContent(),/stream Req → Reply/);
    await submit();
    assert.deepEqual(JSON.parse(await body.inputValue()),{id:3});
    await page.locator('.send').click();
    const requests = await sent();
    assert.equal(requests.length,6);
    assert.equal(requests.at(-1).request.options.rpc,'demo.S/Send');
    assert.equal(requests.at(-1).request.options.discover,false);
    await reply({id:3},0);
    await protocol('Kafka');
    await page.locator('.url').fill('kafka://broker.example.test:9092');
    await page.locator('.request-panel .tabs button').last().click();
    await page.locator('.request-content input[type=password]').last().fill('broker-only');
    await page.locator('.request-panel .tabs button').nth(1).click();
    await page.locator('.body-tools select').first().selectOption('PRODUCE');
    await click('Связать AsyncAPI','Link AsyncAPI');
    const doc = JSON.stringify({asyncapi:'3.0.0',description:'{{literal}}',channels:{
        source:{address:'orders',messages:{created:{payload:{type:'integer'}}}}
    }});
    await page.locator('dialog textarea').first().fill(doc);
    await click('Проверить','Check');
    const schemaRun = async result => {
        const {id,request} = (await sent()).at(-1);
        assert.equal(request.method,'SCHEMA');
        assert.equal(request.url,'kafka://localhost');
        assert.equal(request.options.asyncApi,doc);
        assert(!JSON.stringify(request).includes('broker-only'));
        await post({kind:'result',id,status:200,topics:['orders'],...result});
    };
    await schemaRun({schemaValidation:{status:'unvalidated',reason:'topic'}});
    assert(await page.locator('dialog .footer .primary').isDisabled());
    await page.locator('dialog select').first().selectOption('orders');
    await schemaRun({choices:['created'],selected:'created',payload:{type:'integer'},example:42,
        schemaValidation:{status:'invalid',reason:'shape',path:'/type'}});
    assert.equal(await page.locator('dialog textarea[readonly]').count(),1);
    assert.match(await page.locator('dialog').textContent(),/\/type/);
    await click('Связать и заменить тело примером','Link and Replace Body With Example');
    assert.equal(await body.inputValue(),'42');
    const count = (await sent()).length;
    await page.waitForFunction(count => runs.length > count,count);
    await schemaRun({schemaValidation:{status:'valid'}});
    await page.locator('.body-tools .badge.success').waitFor();
    await page.locator('.send').click();
    const produced = (await sent()).at(-1).request;
    assert.equal(produced.method,'PRODUCE');
    assert.equal(produced.options.asyncApi,doc);
    assert.equal(produced.options.asyncMessage,'created');
    assert.equal(produced.options.topic,'orders');
    assert.equal(produced.body,'42');
    await post({kind:'result',id:(await sent()).at(-1).id,status:200,body:'Offset 1',schemaValidation:{status:'valid'}});
    await page.locator('.result-body .badge.success').waitFor();
    await page.locator('.body-tools button').filter({hasText:'AsyncAPI'}).click();
    await click('Отвязать','Unlink');
    await schemaRun({schemaValidation:{status:'unvalidated',reason:'topic'}});
    assert.equal(await page.locator('dialog[open]').count(),0);
    await page.locator('.send').click();
    assert(!('asyncApi' in (await sent()).at(-1).request.options));
    assert.deepEqual(errors,[]);
    await page.close();
}

(async () => {
    const browser = await chromium.launch({executablePath:process.env.CHROMIUM,headless:true,args:['--disable-background-networking','--disable-sync']});
    try {
        for (const locale of ['ru','en']) await check(browser,locale);
        console.log('Voyager GraphQL, gRPC and Kafka schema checks passed (ru, en)');
    } finally { await browser.close(); }
})().catch(err => { console.error(err); process.exitCode = 1; });
