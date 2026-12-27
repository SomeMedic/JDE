// Exercise Voyager's actual request compiler in an offline JS context without
// a native bridge, browser binaries, user data or network access.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const {webcrypto} = require('node:crypto');
const read = file => fs.readFileSync(path.join(__dirname,file),'utf8');
const sandbox = read('../crates/scripts/src/sandbox.js');
const generator = sandbox.slice(sandbox.indexOf('function dynamic('),sandbox.indexOf('function scope('));
const names = [...generator.matchAll(/case ["'](\$\w+)["']:/g)].map(match => match[1]);
assert.ok(names.includes('$guid') && names.includes('$randomEmail'));
const scriptSample = vm.runInNewContext(generator + '\ndynamic');
const host = {addEventListener() {}, acquireVsCodeApi() {return {postMessage() { throw Error('Unexpected message'); }};}};
const source = read('app.js').replace("post('ready');", [
    'state = {settings:defaults};',
    'window.testAPI = {resolve, prepare, request, pair, setAddress};'
].join('\n'));
vm.runInNewContext(source, {
    window:host, document:{querySelector:() => host}, URL, URLSearchParams, TextEncoder, crypto:webcrypto
}, {filename:'app.js',timeout:3000});
const {resolve,prepare,request,pair,setAddress} = host.testAPI;
const env = {expanded:true,variables:[
    pair('base','https://example.test'),pair('secret_token','masked'),
    {...pair('plain','masked'),type:'secret'}, {...pair('unused','value'),on:false},
    pair('literal','{{$randomEmail}}')
]};
for (const name of names) {
    const value = resolve('{{ ' + name + ' }}',env);
    assert.ok(value && !/[{}\r\n]/.test(value),name);
    assert.equal(typeof value,'string');
    const sample = scriptSample(name);
    assert.notEqual(sample,undefined,name);
    if (typeof sample !== 'string') assert.equal(typeof JSON.parse(value),typeof sample,name);
}
assert.equal(resolve('{{secret_token}}/{{plain}}',env,true),'••••••••/••••••••');
assert.equal(resolve('{{literal}}',env),'{{$randomEmail}}');
assert.equal(resolve('a%24b',env),'a%24b');
assert.equal(resolve('{{%24other}}',{variables:[pair('$other','literal')]}),'{{%24other}}');
assert.throws(() => resolve('{{unused}}',env),/Missing variable/);
assert.throws(() => resolve('{{$randomUnknown}}',env),/Missing variable/);
const custom = {variables:[{...pair('$randomEmail','custom'),type:'secret'}]};
assert.equal(resolve('{{$randomEmail}}',custom),'custom');
assert.equal(resolve('{{$randomEmail}}',custom,true),'••••••••');
assert.equal(resolve('{{%24randomEmail}}',custom,true),'••••••••');
const req = request();
setAddress(req,'{{base}}/items/{{$guid}}?code={{$randomInt}}&mail={{$randomEmail}}&color={{$randomHexColor}}&raw=a%2Bb');
req.method = 'POST';
req.headers = [pair('X-Name','{{$randomFullName}}'),pair('X-Address','{{$randomIP}}')];
req.body = '{"date":"{{$isoTimestamp}}","lat":{{$randomLatitude}},"lon":{{$randomLongitude}},"active":{{$randomBoolean}},"url":"{{$randomUrl}}"}';
const snapshot = JSON.stringify(req);
const prepared = prepare(req,null,env);
assert.equal(JSON.stringify(req),snapshot);
const url = new URL(prepared.url);
assert.equal(url.origin,'https://example.test');
assert.match(url.pathname,/^\/items\/[\da-f]{8}-[\da-f]{4}-4[\da-f]{3}-[89ab][\da-f]{3}-[\da-f]{12}$/);
assert.match(url.searchParams.get('mail'),/^[a-z.]+\d+@example\.test$/);
assert.match(url.searchParams.get('code'),/^(?:\d{1,3}|1000)$/);
assert.match(url.searchParams.get('color'),/^#[0-9a-f]{6}$/);
assert.equal(url.hash,'');
assert.equal(url.searchParams.get('raw'),'a+b');
assert.match(prepared.headers['X-Name'],/^[A-Z][a-z]+ [A-Z][a-z]+$/);
assert.match(prepared.headers['X-Address'],/^192\.0\.2\.\d+$/);
const body = JSON.parse(prepared.body);
assert.ok(Number.isFinite(Date.parse(body.date)));
assert.ok(Math.abs(body.lat) <= 90 && Math.abs(body.lon) <= 180);
assert.equal(typeof body.active,'boolean');
assert.match(body.url,/^https:\/\/[a-z]+\d+\.example\.test$/);
console.log('Voyager request compiler checked ' + names.length + ' dynamic names, masking, URL, query, headers and body');
