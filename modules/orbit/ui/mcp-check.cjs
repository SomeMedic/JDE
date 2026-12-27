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
    const runs = ()=>page.evaluate(()=>actions.filter(a=>a.action==='run'));
    const last = async ()=>(await runs()).at(-1);
    const rpc = async ()=> JSON.parse((await last()).request.body);
    const reply = async result=>post({kind:'result',id:(await last()).id,status:200,body:JSON.stringify({jsonrpc:'2.0',id:1,result}),headers:{}});
    const click=(ru,en)=>page.getByRole('button',{name:t(ru,en),exact:true}).click();
    const browse = async ()=>{
        await click('Обзор MCP','Browse MCP');
        await click('Загрузить возможности','Load Capabilities');
        assert.equal((await rpc()).method,'initialize');
        assert(!JSON.stringify(await last()).includes('private'));
        await reply({protocolVersion:'2025-11-25',serverInfo:{name:'<img src=x>'},capabilities:{tools:{},prompts:{},resources:{},completions:{}}});
        assert.equal((await rpc()).method,'tools/list');
    };
    const dialog = page.locator('dialog');
    const field = name=>dialog.getByLabel(name,{exact:true});
    const submit = ()=>dialog.locator('.footer .primary').click();
    const body = page.locator('.code-input');
    await post({kind:'init',locale,profile:'Review',state:{}});
    await page.locator('.welcome .primary').click();
    await page.locator('.method-button').click();
    await page.getByText('MCP',{exact:true}).click();
    await page.locator('.url').fill('https://api.example.test/mcp');
    await body.fill('private');
    await browse();
    await reply({tools:[{name:'a'}],nextCursor:'abc'});
    await click('Следующая страница','Next Page');
    assert.deepEqual(await rpc(),{method:'tools/list',params:{cursor:'abc'}});
    await reply({tools:[{name:'other'},{name:'find',description:'<img src=x>',inputSchema:{type:'object',properties:{
        limit:{type:'integer',minimum:1},filter:{type:'object'},hidden:{type:'boolean'},tag:{type:'string',enum:['a','b']},
        pref:{type:'string',default:'{{PRIVATE}}'}
    },required:['limit']}}]});
    await dialog.locator('input[type=search]').fill('find');
    await submit();
    assert.match(await dialog.locator('[role=alert]').textContent(),/limit/);
    await field('limit').fill('5');
    await field('filter').fill('{"a":1}');
    await field('hidden').selectOption({label:'false'});
    await field('tag').selectOption({label:'b'});
    assert.equal(await dialog.locator('img').count(),0);
    await submit();
    const call = {method:'tools/call',params:{name:'find',arguments:{limit:5,filter:{a:1},hidden:false,tag:'b',pref:'{{PRIVATE}}'}}};
    assert.deepEqual(JSON.parse(await body.inputValue()),call);
    assert.equal((await runs()).length,3);
    await page.getByRole('checkbox',{name:t('Формы сервера','Server Forms')}).check();
    await page.locator('.send').click();
    assert.equal((await last()).request.options.elicitation,true);
    assert.deepEqual(await rpc(),call);
    const form = async step=>post({kind:'mcpElicit',id:(await last()).id,step,origin:'https://api.example.test',
        message:'Pick a station',schema:{type:'object',properties:{station:{type:'integer'}},required:['station']}});
    const answer = ()=>page.evaluate(()=>actions.filter(a=>a.action==='send').at(-1));
    await form(1);
    await field('station').fill('12');
    await field('station').press('Enter');
    assert.equal(await answer(),undefined);
    await submit();
    assert.deepEqual((await answer()).content,{station:12});
    await form(2);
    await click('Отклонить','Decline');
    assert.equal((await answer()).choice,'decline');
    await form(3);
    await page.keyboard.press('Escape');
    await page.waitForFunction(()=>actions.filter(a=>a.action==='send').length===3);
    assert.equal((await answer()).choice,'cancel');
    await form(4);
    await reply({isError:true});
    assert.equal(await dialog.isVisible(),false);
    await browse();
    assert.equal((await last()).request.options.elicitation,undefined);
    await reply({tools:[]});
    await click('Промпты','Prompts');
    await reply({prompts:[{name:'write',arguments:[{name:'topic',required:true},{name:'style'}]}]});
    await field('topic').fill('Mars');
    await field('style').fill('s');
    await dialog.getByRole('button',{name:t('Подсказать','Suggest')}).last().click();
    assert.deepEqual(await rpc(),{method:'completion/complete',params:{ref:{type:'ref/prompt',name:'write'},argument:{name:'style',value:'s'},context:{arguments:{topic:'Mars'}}}});
    await reply({completion:{values:['short']}});
    await click('short','short');
    await submit();
    assert.deepEqual(JSON.parse(await body.inputValue()),{method:'prompts/get',params:{name:'write',arguments:{topic:'Mars',style:'short'}}});
    await browse();
    await reply({tools:[]});
    await click('Шаблоны URI','URI Templates');
    assert.equal((await rpc()).method,'resources/templates/list');
    await reply({resourceTemplates:[{name:'Demo',uriTemplate:'test://orbit/{id}{?key}'}]});
    await field('id').fill('a/b');
    await field('key').fill('a b');
    await submit();
    assert.deepEqual(JSON.parse(await body.inputValue()),{method:'resources/read',params:{uri:'test://orbit/a%2Fb?key=a%20b'}});
    await browse();
    await reply({tools:[]});
    await click('Ресурсы','Resources');
    await reply({resources:[{uri:'doc://file',name:'readme'}]});
    await submit();
    assert.deepEqual(JSON.parse(await body.inputValue()),{method:'resources/read',params:{uri:'doc://file'}});
    assert.deepEqual(errors,[]);
    await page.close();
}

(async()=>{
    const browser=await chromium.launch({executablePath:process.env.CHROMIUM,headless:true,args:['--disable-background-networking','--disable-sync']});
    try {
        for (const locale of ['ru','en']) await verify(browser,locale);
        console.log('Voyager MCP checks passed (ru, en)');
    } finally { await browser.close(); }
})().catch(err=>{console.error(err);process.exitCode=1;});
