// Offline conversion and batch integration checks. Playwright is a test tool only.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright-core');

const read = file => fs.readFileSync(path.join(__dirname,file),'utf8');
const html = read('index.html')
    .replace('<!--CSP-->','<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; font-src data:; style-src \'unsafe-inline\'; script-src \'nonce-JDE_NONCE\'">')
    .replace('<!--STYLE-->',() => '<style>' + read('style.css') + '</style>')
    .replace('<!--SCRIPT-->',() => '<script nonce="JDE_NONCE">' + read('app.js') + '</script>');

async function check(browser) {
    const page = await browser.newPage({offline:true,viewport:{width:1250,height:790}});
    const errors = [];
    page.setDefaultTimeout(3000);
    page.on('pageerror',e => { errors.push(e); console.error(e); });
    page.on('request',req => { if (/^https?:/.test(req.url())) errors.push('Unexpected request'); });
    await page.evaluate(() => {
        window.events = [];
        window.acquireVsCodeApi = () => ({postMessage:m => events.push(structuredClone(m))});
    });
    const post = data => page.evaluate(data => window.dispatchEvent(new MessageEvent('message',{data})),data);
    const latest = action => page.evaluate(action => events.filter(m => m.action === action).at(-1),action);
    const init = () => post({kind:'init',locale:'en',profile:'Testing',state:{}});
    const saved = async () => (await latest('persist')).state;
    const submit = () => page.locator('dialog .primary').click();
    const paste = async input => {
        await page.locator('.nav-import').click();
        await page.locator('dialog textarea').fill(typeof input === 'string' ? input : JSON.stringify(input));
        await submit();
    };
    const screen = async name => {
        if (process.env.ORBIT_SCREENSHOTS) {
            fs.mkdirSync(process.env.ORBIT_SCREENSHOTS,{recursive:true});
            await page.screenshot({path:path.join(process.env.ORBIT_SCREENSHOTS,'import-' + name + '.png')});
        }
        assert.deepEqual(errors,[]);
    };
    await page.setContent(html);
    await init();
    const archive = {log:{version:'1.2',entries:[
        {request:{method:'GET',url:'file:///private-example'}},
        {request:{url:'https://user:private-pass@example.test/items?offset=42&token=private-url#private-fragment',method:'POST',
            headers:[{name:'X-Private',value:'private-key'},{name:'Cookie',value:'private-cookie'}],
            postData:{mimeType:'application/json',text:'{"count":21}'}},
         response:{status:201,headers:[{name:'set-cookie',value:'private-cookie'}],content:{text:'{"rows":12}'}}}
    ]}};
    await paste(archive);
    const anonymousRequests = (await saved()).collections[0].requests;
    assert.equal(anonymousRequests.length,1);
    assert.equal(anonymousRequests[0].url,'https://example.test/items');
    assert.equal(anonymousRequests[0].body,'');
    assert.equal(anonymousRequests[0].examples,undefined);
    assert.deepEqual(anonymousRequests[0].params.map(v=>v.value),['','']);
    await page.locator('.nav-import').click();
    await page.locator('dialog textarea').fill(JSON.stringify(archive));
    await page.getByLabel('Include HAR payloads').check();
    await submit();
    const recording = (await saved()).collections.at(-1).requests[0];
    assert.equal(recording.body,'{"count":21}');
    assert.equal(recording.examples[0].body,'{"rows":12}');
    assert.deepEqual(recording.params.map(v=>v.value),['42','']);
    assert(!JSON.stringify(await saved()).includes('private-'));
    assert.equal(await latest('run'),undefined);
    await init();
    await paste({_postman_variable_scope:'environment',name:'Test',values:[
        {key:'base',value:'https://example.test'}, {key:'api_token',value:'private-env'},
        {key:'session',type:'secret',value:'private-secret'}, {key:'unused',value:'disabled',enabled:false}
    ]});
    const env = (await saved()).environments.at(-1);
    assert.deepEqual(env.variables.map(v => v.value),['https://example.test','','','disabled']);
    assert.equal(env.variables.at(-1).on,false);
    await page.getByLabel('Export Environment',{exact:true}).click();
    await submit();
    assert(JSON.parse((await latest('export')).body).values.every(v=>v.value===''));
    await page.getByLabel('Export Environment',{exact:true}).click();
    await page.getByLabel('Include values').check();
    await submit();
    const exportedEnv = JSON.parse((await latest('export')).body);
    assert.equal(exportedEnv._postman_variable_scope,'environment');
    assert.equal(exportedEnv.values[0].value,'https://example.test');
    assert.equal(exportedEnv.values.at(-1).enabled,false);
    assert(!JSON.stringify(exportedEnv).includes('private-'));
    await paste(exportedEnv);
    assert.deepEqual((await saved()).environments.at(-1).variables,env.variables);
    await paste({_postman_variable_scope:'globals',values:[{key:'region',value:'east'},{key:'password',value:'private-global'}]});
    await paste({_postman_variable_scope:'globals',values:[{key:'region',value:'west'}]});
    assert.equal((await saved()).globals[0].value,'east');
    await page.getByLabel('Export Environment',{exact:true}).click();
    await page.getByLabel('Scope',{exact:true}).selectOption('globals');
    await page.getByLabel('Include values').check();
    await submit();
    const globals = JSON.parse((await latest('export')).body);
    assert.equal(globals._postman_variable_scope,'globals');
    assert.equal(globals.values[0].value,'east');
    assert(!JSON.stringify(globals).includes('private-'));
    await paste({
        info:{name:'Nested',description:{content:'Example'}},
        event:[{listen:'prerequest',script:{exec:['pm.variables.set("user","A");']}},
            {listen:'test',script:{exec:['pm.test("collection", () => {});']}}],
        variable:[{key:'version',value:'v2'},{key:'password',value:'private-pass'}],
        item:[{name:'Folder',event:[{listen:'prerequest',script:{exec:['// folder']}}],item:[{name:'Inner',item:[
            {name:'Upload',event:[{listen:'prerequest',script:{exec:['// request']}},
                {listen:'test',script:{exec:['pm.test("ok", () => {});']}}],request:{
                method:'POST',url:{host:['{{base}}'],path:['{{version}}','items',':id'],query:[
                    {key:'active',value:'1'},{key:'hidden',value:'0',disabled:true}]},
                body:{mode:'formdata',formdata:[{key:'name',value:'test'},{key:'attachment',type:'file',src:'private-file'}]},
                header:[{key:'X-Test',value:'OK',disabled:true},{key:'Authorization',value:'private-header'}]
            }},
            {name:'Graph',request:{method:'POST',url:'https://example.test/graphql',body:{mode:'graphql',graphql:{query:'query Demo { users }',variables:'{}'}}}},
            {name:'Form',request:{method:'POST',url:'https://example.test/form',body:{mode:'urlencoded',urlencoded:[{key:'a',value:'b'}]},auth:{type:'basic',basic:[{key:'password',value:'private-pass'}]}}}
        ]}]}]
    });
    const collection = (await saved()).collections.at(-1);
    assert(!JSON.stringify(collection).includes('private-'));
    const [upload,graph,form] = collection.requests;
    assert.equal(upload.folder,'Folder/Inner');
    assert.equal(upload.url,'{{base}}/{{version}}/items/:id');
    assert.equal(upload.pathVariables[0].value,'{{id}}');
    assert.equal(upload.params[1].on,false);
    assert.equal(upload.headers[0].on,false);
    assert.equal(upload.form[1].file,true);
    assert.equal(graph.protocol,'graphql');
    assert.equal(form.auth.type,'basic');
    assert.equal(form.bodyType,'form');
    assert.equal(await latest('run'),undefined);
    assert(!collection.scriptsEnabled && !upload.scriptsEnabled);
    assert.equal(collection.preScript,'pm.variables.set("user","A");');
    assert.equal(upload.postScript,'pm.test("ok", () => {});');
    assert.deepEqual(collection.variables.map(v => v.value),['v2','']);
    await page.locator('.section .soft').first().click();
    await submit();
    const orbit = JSON.parse((await latest('export')).body);
    assert.equal(orbit.collection.variables[0].value,'v2');
    assert.equal(orbit.collection.requests[0].postScript,upload.postScript);
    assert(!JSON.stringify(orbit).includes('private-'));
    orbit.collection.scriptsEnabled = orbit.collection.requests[0].scriptsEnabled = true;
    orbit.collection.requests[0].auth = {type:'bearer',connection:'private-slot'};
    orbit.collection.requests[0].options.unixSocket = 'private-socket';
    await paste(orbit);
    const restored = (await saved()).collections.at(-1);
    assert.equal(restored.preScript,collection.preScript);
    assert.equal(restored.requests[0].postScript,upload.postScript);
    assert.deepEqual(restored.variables,collection.variables);
    assert(!restored.scriptsEnabled && !restored.requests[0].scriptsEnabled);
    assert(!JSON.stringify(restored).includes('private-'));
    await page.locator('.section .soft').first().click();
    await page.locator('dialog select').selectOption('postman');
    await screen('postman');
    await submit();
    const exportData = await latest('export');
    assert(!exportData.body.includes('private-') && !exportData.body.includes('pm.test('));
    const exported = JSON.parse(exportData.body);
    const requests = exported.item[0].item[0].item.map(item => item.request);
    assert.equal(requests[0].url.query[1].disabled,true);
    assert.equal(requests[0].body.formdata[1].src,null);
    assert.equal(requests[1].body.mode,'graphql');
    assert.equal(requests[2].body.mode,'urlencoded');
    assert.equal(exported.variable.find(v => v.key === 'version').value,'v2');
    assert(exported.variable.filter(v => v.key !== 'version').every(v => v.value === ''));
    await page.locator('.section .soft').first().click();
    await page.locator('dialog select').selectOption('postman');
    await page.getByLabel('Include scripts in file').check();
    await submit();
    const withScripts = JSON.parse((await latest('export')).body);
    const uploadEvents = withScripts.item[0].item[0].item[0].event;
    assert.deepEqual(uploadEvents.map(e => e.listen),['prerequest','test']);
    assert.deepEqual(uploadEvents[0].script.exec,['// request']);
    assert.deepEqual(withScripts.item[0].event[0].script.exec,['// folder']);
    assert.equal(withScripts.item[0].event[0].disabled,true);
    assert.equal(restored.folders[0].preScript,'// folder');
    assert.notEqual(restored.folders[0].id,collection.folders[0].id);
    assert.equal(restored.folders[1].parentId,restored.folders[0].id);
    assert.equal(restored.requests[0].folderId,restored.folders[1].id);
    assert.deepEqual(withScripts.event.map(e => e.listen),['prerequest','test']);
    assert([...withScripts.event,...uploadEvents].every(e => e.disabled));
    const uploadEvent = uploadEvents[1];
    assert.equal(withScripts.event[0].listen,'prerequest');
    assert.equal(withScripts.event[0].disabled,true);
    assert.equal(withScripts.event[0].script.exec.join('\n'),collection.preScript);
    assert.equal(uploadEvent.listen,'test');
    assert.equal(uploadEvent.disabled,true);
    assert.equal(uploadEvent.script.exec.join('\n'),upload.postScript);
    await paste(withScripts);
    const inert = (await saved()).collections.at(-1);
    assert.equal(inert.requests[0].postScript,upload.postScript);
    assert(!inert.scriptsEnabled && !inert.requests[0].scriptsEnabled);
    assert.equal(await latest('run'),undefined);
    await paste(exported);
    assert.equal((await saved()).collections.at(-1).requests[0].url,upload.url);
    await init();
    const scripts = scope => ['prerequest','test'].map(listen=>({listen,script:{exec:['// '+scope+' '+listen]}}));
    const pathRequest = (name,value) => ({
        name,id:name,event:scripts(name),request:{method:'GET',description:{content:'Read a record'},
            url:{raw:'https://example.test/items/:id?filter={{id}}',query:[{key:'filter',value:'{{id}}'},{key:'off',value:'0',disabled:true}],
                variable:[{key:'id',value,description:'Request only'}]},
            header:[{key:'X-State',value:'{{id}}'},{key:'Ignored',value:'secret',disabled:true}]}
    });
    const pathItem = pathRequest('Path','a/b c');
    pathItem.response = [{name:'Success',status:'OK',code:200,body:'{"visible":true}',
        originalRequest:{method:'GET',url:'https://example.test/items/123?api_key=private-api&topic=public',
            header:[{key:'Authorization',value:'private-original'}]},
        header:[{key:'Content-Type',value:'application/json'},{key:'Set-Cookie',value:'private-session'}]},
        {name:'Denied',status:'Forbidden',code:403,body:'{"token":"private-bearer"}'}];
    await paste({info:{name:'Paths',_postman_id:'paths-id'},event:scripts('collection'),auth:{type:'bearer',bearer:[{key:'token',value:'private-root'}]},
        variable:[{key:'id',value:'global'},{key:'hidden',value:'zzz',disabled:true}],
        item:[{name:'a/b',id:'outer',auth:{type:'noauth'},event:[...scripts('outer'),{listen:'test',disabled:true,script:{exec:['// dormant']}}],
            item:[{name:'Inner',id:'inner',event:scripts('inner'),item:[pathItem,pathRequest('Second','two')]}]},
            {name:'Middle',request:'https://example.test/other'},
            {name:'a/b',id:'different',auth:{type:'apikey',apikey:[{key:'key',value:'x-test'},{key:'in',value:'query'},{key:'value',value:'private-key'}]},item:[]}]});
    const paths = (await saved()).collections.at(-1);
    assert.equal(paths.folders.length,3);
    assert.equal(paths.folders[0].name,'a/b');
    assert.equal(paths.requests[0].examples[1].body,'');
    assert.equal(paths.variables[1].on,false);
    assert(!JSON.stringify(paths).includes('private-'));
    await page.locator('.nav-collections').click();
    assert.equal(await page.locator('.tree .folder').count(),3);
    await page.locator('.tree .folder').first().click();
    assert.equal(await page.locator('.tree .leaf').count(),1);
    await page.locator('.tree .folder').first().click();
    await page.keyboard.press('Escape');
    await page.locator('.page .tabs button').filter({hasText:'Examples'}).click();
    await page.locator('summary').first().click();
    assert.equal(await page.locator('details .sample').first().innerText(),'{"visible":true}');
    const exportPaths = async (type,examples) => {
        await page.locator('.section .soft').first().click();
        await page.locator('dialog select').selectOption(type);
        if (type==='postman') await page.getByLabel('Include scripts in file').check();
        if (examples) await page.getByLabel('Examples',{exact:true}).check();
        await submit();
        return JSON.parse((await latest('export')).body);
    };
    const defaultExport = await exportPaths('orbit',false);
    assert.equal(defaultExport.collection.requests[0].examples,undefined);
    await paste(await exportPaths('orbit',true));
    const again = await exportPaths('postman',true);
    assert.equal(again.info._postman_id,'paths-id');
    assert.deepEqual(again.item.map(x=>x.name),['a/b','Middle','a/b']);
    assert.equal(again.auth.type,'bearer');
    assert.equal(again.item[0].auth.type,'noauth');
    assert.equal(again.item[0].item[0].auth,undefined);
    assert.deepEqual(again.item[2].item,[]);
    assert.equal(again.item[2].auth.apikey.find(a=>a.key==='in').value,'query');
    assert.equal(again.item[0].event[2].disabled,true);
    assert.equal(again.item[0].event[2]['x-orbit-disabled'],undefined);
    assert.equal(again.variable.find(v=>v.key==='hidden').disabled,true);
    const restoredPath = again.item[0].item[0].item[0];
    assert.equal(restoredPath.request.url.path[1],':id');
    assert.equal(restoredPath.request.url.variable[0].value,'a/b c');
    assert.equal(restoredPath.request.url.query[1].disabled,true);
    assert.equal(restoredPath.request.description,'Read a record');
    assert.equal(restoredPath.response[0].header.length,1);
    assert.equal(restoredPath.response[0].originalRequest.url.raw,'https://example.test/items/123?api_key=&topic=public');
    assert.equal(restoredPath.response[0].originalRequest.header[0].value,'');
    assert.equal(restoredPath.response[1].code,403);
    assert(!JSON.stringify(again).includes('private-'));
    await init();
    await paste(again);
    await page.locator('.nav-collections').click();
    await page.locator('.tree .leaf').nth(1).click();
    await page.locator('.send').click();
    const plain = await latest('run');
    assert.equal(plain.request.url,'https://example.test/items/two?filter=global');
    assert.deepEqual(plain.request.headers,{'X-State':'global'});
    await post({kind:'result',id:plain.id,status:200,body:''});
    await page.locator('.nav-collections').click();
    await page.locator('.tree .collection').first().click();
    await page.locator('.page .tabs button').filter({hasText:'Authorization'}).click();
    await page.getByLabel('Collection or folder').selectOption({index:2});
    assert.equal(await page.getByLabel('Auth type').inputValue(),'inherit');
    await page.getByLabel('Collection or folder').selectOption({index:0});
    await page.locator('.page .tabs button').filter({hasText:'Scripts'}).click();
    const approve = async () => {
        await page.getByRole('button',{name:'Enable',exact:true}).click();
        await submit();
    };
    await approve();
    await page.getByLabel('Collection or folder').selectOption({index:1});
    await approve();
    await page.getByLabel('Collection or folder').selectOption({index:2});
    await approve();
    await page.locator('.nav-collections').click();
    await page.locator('.tree .leaf').first().click();
    await page.locator('.request-panel .tabs button').filter({hasText:'Scripts'}).click();
    await approve();
    const phases = async phase => {
        for (const owner of ['collection','outer','inner','Path']) {
            const s = await latest('run');
            assert.equal(s.request.protocol,'script');
            assert.equal(s.request.phase,phase);
            assert.equal(s.request.script,'// '+owner+' '+phase);
            assert(!Object.hasOwn(s.request.collectionVariables,'hidden'));
            await post({...s.request,kind:'result',id:s.id,tests:[],logs:[]});
        }
    };
    await page.locator('.send').click();
    await phases('prerequest');
    const scoped = await latest('run');
    assert.equal(scoped.request.url,'https://example.test/items/a%2Fb%20c?filter=global');
    await post({kind:'result',id:scoped.id,status:200,body:''});
    await phases('test');
    await init();
    await page.evaluate(()=>events.length=0);
    await paste({name:'Unsafe',requests:[],folders:[{id:'one',parentId:'one',name:'Loop'}]});
    assert.match(await page.locator('dialog .error').innerText(),/Invalid folder hierarchy/);
    await page.keyboard.press('Escape');
    await paste({name:'Unsafe',requests:[{name:'Orphan',folderId:'missing',url:'https://example.test/'}]});
    assert.match(await page.locator('dialog .error').innerText(),/Invalid request folder/);
    await page.keyboard.press('Escape');
    let deep = {name:'file',request:'https://example.test/ok'};
    for (let i=0;i<21;i++) deep={name:'Deep',item:[deep]};
    await paste({info:{name:'Unsafe'},item:[deep]});
    assert.match(await page.locator('dialog .error').innerText(),/nesting limit/);
    await page.keyboard.press('Escape');
    assert.equal(await latest('persist'),undefined);
    const schema = {
        openapi:'3.1.0',info:{title:'Example'},servers:[{url:'https://example.test/v1'}],
        paths:{'/users/{id}':{parameters:[{in:'path',name:'id',required:true,example:42}],post:{
            operationId:'updateUser', parameters:[{$ref:'#/components/parameters/sort'}],
            requestBody:{content:{'application/json':{schema:{$ref:'#/components/schemas/User'}}}},
            security:[{bearer:[]}]
        }}},
        components:{parameters:{sort:{in:'query',name:'sort',schema:{default:'ascending'}}},
            schemas:{User:{type:'object',properties:{name:{type:'string',example:'Demo'},active:{type:'boolean',default:true}}}},
            securitySchemes:{bearer:{type:'http',scheme:'bearer'}}}
    };
    await paste('openapi: 3.1.0\ninfo:\n  title: Example');
    const parse = await latest('parseYaml');
    assert(parse.body.includes('openapi:'));
    await post({kind:'yaml',id:parse.id,data:schema});
    const api = (await saved()).collections.at(-1).requests[0];
    assert.equal(api.url,'https://example.test/v1/users/{{id}}');
    assert.equal(api.params[0].value,'ascending');
    assert.equal(api.auth.type,'bearer');
    assert.deepEqual(JSON.parse(api.body),{name:'Demo',active:true});
    assert.equal((await saved()).collections.at(-1).variables[0].value,'42');
    await paste({openapi:'3.0.1',paths:{'/':{$ref:'https://example.test/untrusted'}}});
    assert.match(await page.locator('dialog .error').innerText(),/local/);
    await page.keyboard.press('Escape');
    await paste({swagger:'2.0',host:'example.test',basePath:'/v1',paths:{'/add':{post:{
        consumes:['multipart/form-data'],parameters:[{in:'formData',name:'upload',type:'file',required:true}]
    }}}});
    const swagger = (await saved()).collections.at(-1).requests[0];
    assert.equal(swagger.url,'https://example.test/v1/add');
    assert.equal(swagger.bodyType,'multipart');
    assert.equal(swagger.form[0].file,true);
    await paste("curl -GsS 'https://example.test/items' -d 'x=one&y=two'");
    await page.locator('.send').click();
    const get = await latest('run');
    assert.equal(get.request.url,'https://example.test/items?x=one&y=two');
    assert.equal(get.request.method,'GET');
    await post({kind:'result',id:get.id,status:200,body:''});
    await paste("curl -XPUT 'https://example.test/items' -H'X-Foo: bar' --data-urlencode 'name=A & B' -m 5");
    await page.locator('.send').click();
    const curl = (await latest('run')).request;
    assert.equal(curl.method,'PUT');
    assert.equal(curl.body,'name=A+%26+B');
    assert.equal(curl.headers['X-Foo'],'bar');
    assert.equal(curl.timeoutMs,5000);
    await paste("curl -d @local-file https://example.test");
    assert(await page.locator('dialog .error').isVisible());
    await page.keyboard.press('Escape');
    await init();
    await paste({name:'Run',scriptsEnabled:true,preScript:'throw new Error("disabled");',requests:[{
        name:'Lookup',url:'https://example.test/items/{{id}}',method:'GET',protocol:'http',
        tests:[{target:'status',op:'eq',expected:'200'}]
    }]});
    await page.locator('.section .primary').click();
    const openData = () => page.getByRole('button',{name:'Iteration Data'}).click();
    await openData();
    await page.locator('dialog textarea').fill('id,id\nx,y');
    await submit();
    assert(await page.locator('dialog .error').isVisible());
    await page.locator('dialog textarea').fill('id,note\r\nprivate-one,"A ""quoted""\nline"\r\nprivate-two,"x,y"\r\nprivate-three,z');
    await submit();
    await page.getByLabel('Delay, ms').fill('15');
    await page.getByLabel('Stop',{exact:true}).check();
    await screen('runner');
    await page.locator('.section .primary').click();
    await page.waitForFunction(() => events.some(m => m.action === 'run' && m.request.url.endsWith('private-one')));
    const first = await latest('run');
    assert.equal(first.request.url,'https://example.test/items/private-one');
    const answer = {kind:'result',body:'private-response',status:200,elapsedMs:13,statusText:'OK'};
    await post({...answer,id:first.id});
    await page.waitForFunction(id => events.some(m => m.action === 'run' && m.id !== id && m.request.url.endsWith('private-two')),first.id);
    const second = await latest('run');
    await post({...answer,id:second.id,status:500,statusText:'Internal Server Error'});
    await page.getByRole('button',{name:'Export Report'}).click();
    const report = await latest('export');
    assert(!report.body.includes('private-'));
    assert.equal(JSON.parse(report.body).completed,2);
    assert.equal(JSON.parse(report.body).planned,3);
    assert.equal(JSON.parse(report.body).failed,1);
    assert.equal(JSON.parse(report.body).results[1].failed,1);
    assert.equal(JSON.parse(report.body).stopped,true);
    await screen('report');
    await page.getByRole('button',{name:'Edit Run'}).click();
    await openData();
    await page.locator('dialog textarea').fill('[{"id":42}]');
    await submit();
    await page.locator('.section .primary').click();
    await page.waitForFunction(() => events.some(m => m.action === 'run' && m.request.url.endsWith('/42')));
    const third = await latest('run');
    assert.equal(third.request.url,'https://example.test/items/42');
    await post({...answer,id:third.id});
    await page.getByRole('button',{name:'Edit Run'}).click();
    await openData();
    await page.locator('dialog textarea').fill('[{"id":11},{"id":22}]');
    await submit();
    await page.getByLabel('Delay, ms').fill('60000');
    await page.locator('.section .primary').click();
    await page.waitForFunction(() => events.some(m => m.action === 'run' && m.request.url.endsWith('/11')));
    const fourth = await latest('run');
    await post({...answer,id:fourth.id});
    await page.getByRole('button',{name:'Cancel',exact:true}).click();
    await page.getByRole('button',{name:'Export Report'}).click();
    const stopped = JSON.parse((await latest('export')).body);
    assert.equal(stopped.delayMs,60000);
    assert.equal(stopped.planned,2);
    assert.equal(stopped.completed,1);
    assert.equal(stopped.stopped,true);
    assert(!JSON.stringify(await saved()).includes('private-'));
    await init();
    await paste({name:'Monitoring',requests:[{name:'Status',url:'https://example.test/status',method:'GET',protocol:'http'}]});
    await page.locator('.section .primary').click();
    const click = name => page.getByRole('button',{name,exact:true}).click();
    const starts = () => page.evaluate(() => events.filter(m => m.action === 'run' && m.request.url === 'https://example.test/status').length);
    const respond = async status => post({...answer,status,id:(await latest('run')).id});
    await page.clock.install();
    await page.getByLabel('Interval, min').fill('0');
    await page.getByLabel('Runs (2–100)').fill('999');
    await page.getByLabel('Runs (2–100)').blur();
    assert.equal(await page.getByLabel('Interval, min').inputValue(),'1');
    assert.equal(await page.getByLabel('Runs (2–100)').inputValue(),'100');
    await page.getByLabel('Runs (2–100)').fill('2');
    assert.equal(await starts(),0);
    await click('Start Monitor');
    assert.equal(await starts(),1);
    await respond(200);
    await screen('scheduled');
    await page.clock.fastForward(61000);
    assert.equal(await starts(),2);
    await respond(500);
    await page.clock.fastForward(61000);
    assert.equal(await starts(),2);
    await page.getByLabel('Run history').selectOption('run0');
    await click('Export Report');
    assert.equal(JSON.parse((await latest('export')).body).passed,1);
    await page.getByLabel('Run history').selectOption('run1');
    await click('Export Report');
    assert.equal(JSON.parse((await latest('export')).body).failed,1);
    await click('Edit Run');
    await click('Start Monitor');
    await respond(200);
    await click('Stop Monitor');
    await page.clock.fastForward(61000);
    assert.equal(await starts(),3);
    await click('Edit Run');
    await click('Start Monitor');
    const pending = await latest('run');
    await click('Stop Monitor');
    assert.equal((await latest('cancel')).id,pending.id);
    await post({kind:'error',id:pending.id,body:'cancelled'});
    await page.clock.fastForward(61000);
    assert.equal(await starts(),4);
    await click('Edit Run');
    await click('Start Monitor');
    await respond(200);
    assert(!JSON.stringify(await saved()).includes('"monitor"'));
    await post({kind:'init',locale:'en',profile:'Second profile',state:{}});
    await page.clock.fastForward(90000000);
    assert.equal(await starts(),5);
    assert.deepEqual(errors,[]);
    await page.close();
    console.log('Voyager roundtrip, folder inheritance, script consent and order, variables, examples, YAML, cURL, runner, monitoring and reports: OK');
}
(async () => {
    const browser = await chromium.launch({executablePath:process.env.CHROMIUM,headless:true,args:['--disable-background-networking','--disable-sync']});
    try { await check(browser); } finally { await browser.close(); }
})().catch(err => {console.error(err); process.exitCode = 1;});
