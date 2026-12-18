// Exercise the actual embedded UI and Rust binary. Only the JDE frame relay and
// profile storage are test doubles. The browser has no network access.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const http = require('node:http');
const { spawn } = require('node:child_process');
const { createInterface } = require('node:readline');
const { once } = require('node:events');
const path = require('node:path');
const manifest = require('../module.json');

module.exports = async function live(browser, binary) {
    const policy = fs.readFileSync(path.resolve(__dirname,
        '../../../native/crates/app/src/workbench/jde_modules/panel_csp.html'), 'utf8');
    const page = await browser.newPage({offline: true});
    page.setDefaultTimeout(5000);
    const requests = [];
    const observed = [];
    const server = http.createServer((req, res) => {
        requests.push([req.method, req.url]);
        observed.push([req.headers['x-test'],req.headers.cookie]);
        res.writeHead(200, {'Content-Type': 'application/json','Set-Cookie':'orbit=live; HttpOnly; Path=/'});
        res.end('{"name":"OrbitLocalReply","verified":true}');
    });
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    const child = spawn(binary, [], {stdio: ['pipe', 'pipe', 'inherit'], env: {}});
    const send = frame => child.stdin.write(JSON.stringify(frame) + '\n');
    const frames = createInterface({input: child.stdout});
    const stored = new Map();
    const errors = [];
    page.on('pageerror', err => errors.push(err));
    let finished = false;
    try {
        await page.exposeFunction('input', message => send({type: 'input', message}));
        await page.evaluate(() => {
            window.acquireVsCodeApi = () => ({postMessage: m => window.input(m)});
        });
        const relay = async () => {
            for await (const line of frames) {
                const frame = JSON.parse(line);
                if (frame.type === 'ready') {
                    send({type:'invoke', command:'open', args:{profile:'Test'}, settings:{}, locale:'en'});
                    continue;
                }
                assert.equal(frame.type, 'call', line.slice(0, 100));
                const r = frame.request;
                let result = null;
                switch (r.type) {
                    case 'open_view':
                        await page.setContent(r.html.replace('<!--CSP-->', policy).replaceAll('JDE_NONCE','b3JiaXR0ZXN0'));
                        break;
                    case 'post_message':
                        await page.evaluate(data => window.dispatchEvent(new MessageEvent('message',{data})), r.message);
                        break;
                    case 'list_connections': result = []; break;
                    case 'load': result = stored.get(r.key) ?? null; break;
                    case 'store': stored.set(r.key, r.value); break;
                    default: assert.fail('Unexpected broker request: ' + r.type);
                }
                send({type:'reply', id:frame.id, result:{Ok:result}});
            }
            if (!finished) throw Error('Orbit stopped before the request finished');
        };
        const exercise = async () => {
            await page.locator('.welcome .bare').click();
            await page.locator('.url').fill('http://127.0.0.1:' + server.address().port + '/orbit?ui=1');
            await page.locator('.send').click();
            await page.locator('.response').getByText(/OrbitLocalReply/).first().waitFor();
            assert.deepEqual(requests, [['GET', '/orbit?ui=1']]);
            await page.locator('.request-panel').getByText('Scripts',{exact:true}).click();
            await page.locator('.script-code').fill('pm.request.headers.upsert({key:"X-Test",value:"yes"});');
            await page.getByText('Post-response',{exact:true}).click();
            await page.locator('.script-code').fill([
                'pm.test("Payload check",()=>pm.expect(pm.response.json().verified).to.equal(true));console.log("done");',
                'pm.visualizer.set("<table>{{#each rows}}<tr><td>{{name}}</td><td>{{#if verified}}OK{{else}}failed{{/if}}</td></tr>{{/each}}</table>", {rows:[pm.response.json()]});'
            ].join('\n'));
            await page.getByText('Scripts disabled',{exact:true}).waitFor();
            await page.getByRole('button',{name:'Enable',exact:true}).click();
            await page.getByText('Allow for This Session').click();
            await page.locator('.send').click();
            await page.locator('.response').getByText(/Payload check/).waitFor();
            await page.getByText('Visualize',{exact:true}).click();
            assert.deepEqual(await page.locator('.visualizer td').allTextContents(),['OrbitLocalReply','OK']);
            assert.deepEqual(observed,[[undefined,undefined],['yes','orbit=live']]);
            await page.locator('.script-code').fill('console.log(1)');
            await page.getByText('Scripts disabled',{exact:true}).waitFor();
            await page.locator('aside').getByText('Mock Server').click();
            await page.getByText('New Example').click();
            await page.locator('dialog .primary').click();
            await page.getByText('New Example').click();
            await page.locator('dialog').getByLabel('Name',{exact:true}).fill('Slow response');
            await page.locator('dialog').getByLabel('Status',{exact:true}).fill('503');
            await page.getByText('Response Matching',{exact:true}).click();
            await page.getByLabel('Response ID').fill('busy');
            await page.getByLabel('Request Headers',{exact:true}).fill('{"X-Mode":"busy"}');
            await page.locator('dialog .primary').click();
            await page.locator('.mock .primary').click();
            const url = await page.locator('.mock code.mint').innerText();
            assert.match(url,/^http:\/\/127\.0\.0\.1:\d+$/);
            assert.deepEqual(await (await fetch(url+'/health')).json(),{ok:true});
            assert.equal((await fetch(url+'/health',{headers:{'X-Mode':'busy','x-mock-response-id':'busy'}})).status,503);
            assert.equal((await fetch(url+'/health',{headers:{'x-mock-response-id':'busy'}})).status,404);
            assert.equal((await fetch(url+'/unknown')).status,404);
            await page.locator('.mock-feed').getByText(/health/).first().waitFor();
            await page.getByRole('button',{name:'Stop',exact:true}).click();
            await page.getByText('New Example').waitFor();
            await assert.rejects(fetch(url+'/health'));
            assert.equal(stored.get('workspace').examples[0].path,'/health');
            // Exercise the real Postman importer, collection consent and runner.
            const base = 'http://127.0.0.1:' + server.address().port;
            const collection = {
                info:{name:'Branching'},
                event:[{listen:'prerequest',script:{exec:['if (pm.info.requestName === "skip") pm.execution.skipRequest();']}},
                    {listen:'test',script:{exec:[
                    'if (pm.info.requestName === "one") pm.execution.setNextRequest("id-three");',
                    'else pm.execution.setNextRequest(null);'
                ]}}],
                item:['skip','one','two','three','four'].map(name=>({
                    name,id:'id-'+name,request:{method:'GET',url:base+'/'+name}
                }))
            };
            await page.locator('.sidehead .tool').nth(1).click();
            await page.locator('dialog textarea').fill(JSON.stringify(collection));
            await page.locator('dialog .primary').click();
            await page.locator('main .tabs').getByText('Scripts',{exact:true}).click();
            await page.getByRole('button',{name:'Enable',exact:true}).click();
            await page.getByText('Allow for This Session').click();
            await page.locator('.section .primary').click();
            await page.locator('.section .primary').click();
            await page.getByText('Run Results',{exact:true}).waitFor();
            await page.getByText('1 skipped',{exact:true}).waitFor();
            assert.deepEqual(requests.slice(2),[['GET','/one'],['GET','/three']]);
            await page.getByText('Edit Run',{exact:true}).click();
            await page.getByLabel('Duration, s (5–120)').fill('5');
            await page.getByLabel('Load profile').selectOption('peak');
            const offset = requests.length;
            await page.getByText('Test Performance',{exact:true}).click();
            await page.locator('.load-chart').waitFor();
            await page.getByText('Passed',{exact:true}).waitFor({timeout:11000});
            assert(requests.length >= offset+5);
            assert.deepEqual(requests[offset],['GET','/skip']);
            assert(observed.slice(offset).every(([header,cookie])=>!header&&!cookie));
            await page.getByText('Edit Run',{exact:true}).click();
            await page.getByText('Test Performance',{exact:true}).click();
            await page.getByText('Cancel',{exact:true}).click();
            await page.getByText('Stopped',{exact:true}).waitFor();
            const finalCount = requests.length;
            await new Promise(resolve=>setTimeout(resolve,450));
            assert.equal(requests.length,finalCount);
            assert.deepEqual(errors, []);
            finished = true;
        };
        send({type:'hello',protocol:1,permissions:manifest.permissions});
        await Promise.race([relay(), exercise()]);
        console.log('Embedded Orbit UI → Rust HTTP, cookies, script consent, local mock, performance and cancellation: OK');
    } finally {
        finished = true;
        child.stdin.end();
        child.kill();
        server.close();
        await page.close();
    }
};
