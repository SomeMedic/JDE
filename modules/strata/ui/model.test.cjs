const assert = require('node:assert/strict');
const test = require('node:test');
const M = require('./model.js');

test('container links open only a new read-only SQL connection on a published loopback port', () => {
    const port = {name: 'atlas-db', host: '127.0.0.1', port: 49320, engine: 'postgres'};
    for (const engine of ['postgres','mysql','mariadb','sqlserver','oracle']) {
        const c = M.containerDraft({...port, engine, password:'unsafe', readOnly:false, id:'existing', ssh:{host:'other'}});
        assert.deepEqual([c.engine,c.name,c.host,c.port,c.readOnly],[engine,'atlas-db','127.0.0.1',49320,true]);
        assert.ok(!c.id && !c.password && !c.ssh);
    }
    for (const values of [{engine:'sqlite'},{engine:'mongo'},{host:'example.test'},{port:'80'},{port:0},{port:65536},{port:80.5}]) {
        assert.equal(M.containerDraft({...port,...values}),null);
    }
    assert.equal(M.containerDraft(null),null);
});

test('Mission receives a reference and no SQL, path, host or credential', () => {
    const c = {id:'db-1',engine:'postgres',name:'Orders',password:'secret',host:'private',draft:'SELECT 1'};
    assert.deepEqual(M.connectionLink(c),{type:'connection',id:'db-1',label:'PostgreSQL · Orders'});
    assert.match(M.connectionLink({...c,name:'postgres://user:secret@host'}).label,/^PostgreSQL · [A-Z0-9]{7}$/);
    assert.equal(M.connectionLink({...c,id:''}),null);
});

test('connection aliases stay distinct and fit the Mission UTF-8 envelope', () => {
    const names=['Прод-1 / Отчёты','База 2026 (копия)','𐐒'.repeat(55),'mysql://user:secret@host','/private/secret','private.example','SELECT secret FROM x'];
    const links=names.map((name,i)=>M.connectionLink({id:'db-'+i,engine:'postgres',name}));
    assert.equal(new Set(links.map(l=>l.label)).size,names.length);
    assert.match(links[0].label,/Отчёты/);
    assert.match(links[1].label,/копия/);
    for (const [i,link] of links.entries()) {
        assert.equal(link.id,'db-'+i);
        assert.ok(Buffer.byteLength(link.label)<=256);
        assert.doesNotMatch(link.label,/secret|private|user|[\p{Cc}]/u);
    }
});

test('wizard and saved descriptors use the same UTF-8 limits as ConnectionConfig', () => {
    for(const name of ['я'.repeat(80),'a'.repeat(160),'🪐'.repeat(40),'a'+'e\u0301'.repeat(53)]) {
        assert.equal(Buffer.byteLength(name),160);
        assert.equal(M.fieldLimit('name',name),null);
        assert.equal(M.config({name}).name,name);
        const longer=name+'я';
        assert.deepEqual(M.fieldLimit('name',longer),{max:160,bytes:162});
        assert.equal(M.config({name:longer}).name,name);
    }
    assert.equal(M.config({name:'a'.repeat(159)+'🪐'}).name,'a'.repeat(159));
    for(const [path,max] of Object.entries({host:255,username:255,database:4096,oracleClientPath:4096,password:8192,
        'ssh.host':255,'ssh.username':255,'ssh.hostKey':128,'ssh.privateKey':131072,'tls.caPem':131072})){
        assert.equal(M.fieldLimit(path,'a'.repeat(max)),null);
        assert.deepEqual(M.fieldLimit(path,'a'.repeat(max)+'!'),{max,bytes:max+1});
    }
});

test('connection prompts distinguish first setup, picker, disconnect and failed connection',()=>{
    const a={id:'a'},b={id:'b'};
    assert.equal(M.connectionPrompt([]).kind,'new');
    assert.equal(M.connectionPrompt([a,b]).kind,'choose');
    assert.deepEqual(M.connectionPrompt([a,b],a),{kind:'disconnected',connection:a});
    assert.deepEqual(M.connectionPrompt([a,b],a,'b'),{kind:'failed',connection:b});
    assert.equal(M.connectionPrompt([a],b,'b').kind,'choose');
});

test('public connection persistence excludes every credential and arbitrary UI field', () => {
    const saved = M.persistent({connections:[{id:'dev',engine:'postgres',name:'Development',database:'app',password:'private',tls:{privateKeyPem:'private',caPem:'public certificate'},ssh:{host:'ssh.example.test',hostKey:'SHA256:pinned',password:'private',privateKey:'private'},oracleClientPath:'/approved/client'}],drafts:{dev:'SELECT 1'},history:[{password:'private'}],html:'unsafe'});
    assert.equal(JSON.stringify(saved).includes('private'), false);
    assert.equal(saved.connections[0].tls.caPem, 'public certificate');
    assert.equal(saved.connections[0].oracleClientPath, '/approved/client');
    assert.deepEqual(Object.keys(saved).sort(), ['connections','drafts','version']);
    assert.equal(saved.connections[0].readOnly, true);
});
test('saved drafts and public settings have explicit count and byte bounds', () => {
    const saved = M.persistent({connections:Array.from({length:100},()=>({})),drafts:Object.fromEntries(Array.from({length:100},(_,i)=>['d'+i,'a'.repeat(140000)]))});
    assert.equal(saved.connections.length,32);
    assert.equal(Object.keys(saved.drafts).length,64);
    assert.equal(saved.drafts.d0.length,131072);
    assert.deepEqual(M.persistent({drafts:{'../escape':'sql',valid:{password:'bad'}}}).drafts,{valid:''});
});
test('connection defaults retain verified TLS and safe access', () => {
    assert.equal(M.config({}).tls.mode,'verify-full');
    assert.equal(M.config({readOnly:false,tls:{mode:'disable'}}).readOnly,false);
    assert.equal(M.config({tls:{mode:'unrecognized'}}).tls.mode,'verify-full');
    assert.equal(M.config({engine:'sqlite'}).tls.mode,'disable');
    assert.equal(M.engines.length,6);
});
test('virtual range remains bounded at top, middle and end', () => {
    for (const scroll of [0,16000,31999]) {
        const range=M.windowRange(1000,scroll,500);
        assert.ok(range.end-range.start<=27);
        assert.ok(range.start>=0 && range.end<=1000);
        assert.equal(range.total,32000);
    }
    assert.deepEqual(M.windowRange(0,0,500),{start:0,end:0,total:0});
});
test('cell parsing keeps decimal and big integer precision', () => {
    assert.equal(M.parseCell('90071992547409931234','BIGINT',false),'90071992547409931234');
    assert.equal(M.parseCell('0.1234567890123456789','DECIMAL',false),'0.1234567890123456789');
    assert.equal(M.parseCell('42','INTEGER',false),42);
    assert.equal(M.parseCell('false','BOOLEAN',false),false);
    assert.equal(M.parseCell('','INTEGER',true),null);
    assert.throws(()=>M.parseCell('','INTEGER',false));
    assert.throws(()=>M.parseCell('1.5','INTEGER',false));
    assert.throws(()=>M.parseCell('yes','BOOLEAN',false));
});
test('review changes preserve original values for optimistic conflict checks', () => {
    const columns=[{name:'id'},{name:'name'}],rows=[[1,'first'],[2,'second'],[3,'third']];
    const updates=new Map([[0,{name:'changed'}],[1,{name:'second'}]]);
    assert.deepEqual(M.changes(rows,columns,updates,[{name:'new'}],new Set([2])),[
        {kind:'update',original:{id:1,name:'first'},values:{name:'changed'}},
        {kind:'delete',original:{id:3,name:'third'},values:{}},
        {kind:'insert',original:{},values:{name:'new'}},
    ]);
    assert.equal(rows[0][1],'first');
});
test('CSV preserves text, quotes, embedded line breaks and nulls', () => {
    assert.equal(M.csv({columns:[{name:'name'},{name:'value'}],rows:[['a,b','"quoted"'],['a\nb',null]]}), 'name,value\r\n"a,b","""quoted"""\r\n"a\nb",');
});
test('execution plan distinguishes optimizer cost and actual milliseconds', () => {
    const nodes=M.planNodes([{'Plan':{'Node Type':'Hash Join','Total Cost':91,'Plan Rows':12,'Actual Total Time':2.3,'Actual Rows':9,'Actual Loops':1,Plans:[{'Node Type':'Seq Scan','Relation Name':'users','Total Cost':30}]}}]);
    assert.equal(nodes.length,2);
    assert.deepEqual([nodes[0].cost,nodes[0].actualTime,nodes[1].parent,nodes[1].depth],[91,2.3,0,1]);
    assert.equal(M.planNodes('plain engine text').length,0);
    let plan={'Node Type':'x'};for(let i=0;i<100;i++)plan={'Node Type':'x',Plans:[plan]};
    assert.ok(M.planNodes(plan).length<=65);
});
test('typed JSON null and binary edits preserve their meaning',()=>{
    assert.deepEqual(M.parseCell('null','JSONB',false),{json:null});
    assert.equal(M.parseCell('null','JSONB',true),null);
    assert.deepEqual(M.parseCell('{"id":1}','JSON',false),{json:{id:1}});
    assert.equal(M.cell({json:{id:1}}),'{"id":1}');
    assert.deepEqual(M.parseCell('AQID','BYTEA',false),{base64:'AQID'});
    assert.equal(M.cell({base64:'AQID',kind:'blob',truncated:false}),'AQID');
    assert.throws(()=>M.parseCell('not base64','BLOB',false));
    assert.throws(()=>M.parseCell('{invalid','JSON',false));
});
test('SQLite and MySQL plans retain their native hierarchy and only supplied metrics',()=>{
    const sqlite=M.planNodes({columns:[{name:'id'},{name:'parent'},{name:'notused'},{name:'detail'}],rows:[[2,0,0,'SCAN users'],[5,2,0,'SEARCH orders USING INDEX orders_user_id']]},'sqlite');
    assert.equal(sqlite[1].parent,0);
    assert.equal(sqlite[0].cost,undefined);
    const mysql=M.planNodes({query_block:{select_id:1,cost_info:{query_cost:'8.25'},nested_loop:[{table:{table_name:'users',access_type:'ALL',rows_examined_per_scan:20}},{table:{table_name:'orders',access_type:'ref',rows_produced_per_join:9,cost_info:{prefix_cost:'8.25'}}}] }},'mysql-json');
    assert.deepEqual(mysql.map(n=>n.label),['Query Block','ALL users','ref orders']);
    assert.equal(mysql[2].parent,0);
    assert.equal(mysql[2].cost,'8.25');
    assert.deepEqual(M.planNodes({unknown_schema:'no pretend Plan node'}),[]);
});
