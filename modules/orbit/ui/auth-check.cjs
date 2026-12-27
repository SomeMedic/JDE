// Offline request preparation and history checks. No sockets or credential files.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const crypto = require('node:crypto').webcrypto;
const events = [];
const context = {
    crypto, TextEncoder, URL, URLSearchParams, btoa,
    window: { addEventListener(){}, acquireVsCodeApi: () => ({postMessage:m=>events.push(structuredClone(m))}) },
    document: {querySelector:()=>({addEventListener(){}})}
};
const code = fs.readFileSync(path.join(__dirname,'app.js'),'utf8').replace("post('ready');", [
    "renderTree = () => {};",
    "state = {settings:{...defaults,recordBodies:true,followRedirects:true},collections:[],history:[],globals:[],environments:[{id:'e',name:'Tests',variables:[]}]};",
    "globalThis.orbit = {request,library,prepare,safeRequest,safeCollection,actualAuth,run,receive,state};"
].join('\n'));
vm.runInNewContext(code,context,{filename:'app.js'});
const {request,library,prepare,safeRequest,safeCollection,actualAuth,run,receive,state} = context.orbit;

(async () => {
    const collection = library('Auth');
    state.collections.push(collection);
    const r = request('http','https://example.test/endpoint');
    const env = state.environments[0];
    collection.requests.push(r);
    const cases = [
        {type:'key',placement:'query',header:'access',token:'private-query'},
        {type:'digest',username:'private-user',token:'private-password'},
        {type:'jwt',algorithm:'HS256',secretKey:'private-hmac',payload:'{"sub":"private-subject"}',jwtHeader:'{"kid":"private-id"}'},
        {type:'jwt',algorithm:'ES256',secretKey:'private-pem',placement:'query'},
        {type:'oauth1',consumerKey:'private-consumer',consumerSecret:'private-secret',token:'private-token',tokenSecret:'private-token-secret'},
        {type:'oauth1',algorithm:'RSA-SHA256',consumerKey:'private-consumer',secretKey:'private-pem'},
        {type:'hawk',id:'private-id',secretKey:'private-hawk',ext:'private-extension',includeHash:false},
        {type:'edgegrid',clientToken:'private-client',clientSecret:'private-secret',token:'private-access',headersToSign:'foo'}
    ];
    for (const auth of cases) {
        r.auth = auth;
        const prepared = prepare(r,collection,env);
        const {signAuth,...plain} = prepared;
        assert.equal(signAuth.type,auth.type);
        assert.equal(plain.options.followRedirects,false);
        assert.equal(plain.options.useCookies,false);
        assert(!JSON.stringify(plain).includes('private-'));
        assert(!JSON.stringify(safeRequest(r)).includes('private-'));
        assert(!JSON.stringify(safeCollection(collection)).includes('private-'));
        for (const [k,v] of Object.entries(auth)) assert.equal(signAuth[k],v);
    }
    collection.auth = cases[0];
    const parent = {id:'a',name:'Outer',parentId:'',auth:cases[1]};
    const child = {id:'b',name:'Inner',parentId:'a',auth:{type:'inherit'}};
    collection.folders = [parent,child];
    Object.assign(r,{auth:{type:'inherit'},folderId:'b',folder:'Outer/Inner'});
    assert.equal(actualAuth(r,collection),parent.auth);
    assert.equal(prepare(r,collection,env).signAuth.type,'digest');
    child.auth = {type:'none'};
    assert.equal(prepare(r,collection,env).signAuth,undefined);
    child.auth = cases[2];
    assert.equal(prepare(r,collection,env).signAuth.type,'jwt');
    assert(!JSON.stringify(safeCollection(collection)).includes('private-'));
    for (const protocol of ['graphql','soap','sse']) {
        assert.equal(prepare({...r,protocol},collection,env).signAuth.type,'jwt');
    }
    assert.throws(()=>prepare({...r,protocol:'ws'},collection,env));
    r.examples = [{name:'Response',code:200,body:'duplicate'}];
    const d = {r,collectionId:collection.id};
    await run(d,()=>{});
    const message = events.find(m=>m.action==='run');
    assert.equal(message.request.signAuth.type,'jwt');
    child.auth = {type:'none'};
    await receive({kind:'result',id:message.id,status:200,body:'private-server-echo'});
    const saved = events.findLast(m=>m.action==='persist').state;
    assert.equal(saved.history.length,1);
    assert.equal(saved.history[0].request.examples,undefined);
    assert(!JSON.stringify(saved).includes('private-'));
    console.log('Voyager auth preparation, inheritance, redaction and history passed.');
})().catch(err=>{console.error(err);process.exitCode=1;});
