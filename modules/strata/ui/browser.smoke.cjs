/* Real Chromium frontend checks. Fixtures below are test-only, never shipped UI data. */
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const assert = require('node:assert/strict');
const {pathToFileURL} = require('node:url');
const {chromium} = require(process.env.STRATA_PLAYWRIGHT_PATH || 'playwright');
const read = name => fs.readFileSync(path.join(__dirname,name),'utf8');
const temporary = fs.mkdtempSync(path.join(os.tmpdir(),'jde-strata-ui-'));
const captures = process.env.STRATA_SCREENSHOT_DIR;
const themes = ['D1','A1','I1','J1','E1'].map(id=>({id,...JSON.parse(fs.readFileSync(path.join(__dirname,'../../../port/preview/themes',id+'.json'),'utf8'))}));
const html = read('index.html').replace('<!--CSP-->','<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'nonce-test\'; style-src \'unsafe-inline\'; font-src data:; img-src data:">')
    .replace('<!--LOGO-->',read('../../../port/preview/icons/pebble/strata.svg'))
    .replace('<!--ENGINES-->',require('./model.js').engines.map(({id})=>
        `<img data-engine="${id}" alt="" src="data:image/svg+xml;base64,${Buffer.from(read('../assets/engines/'+id+'.svg')).toString('base64')}">`).join(''))
    .replace('<!--STYLE-->','<style>'+read('fonts.css')+'\n'+read('style.css')+'\n:root{--vscode-font-family:"JDE Halo Sans",sans-serif;--vscode-editor-font-family:"JDE Halo Mono",monospace;--vscode-font-size:14px}</style>')
    .replace('<!--MODEL-->','<script nonce="test">'+read('model.js')+'</script>')
    .replace('<!--SCRIPT-->','<script nonce="test">'+read('app.js')+'</script>');
fs.writeFileSync(path.join(temporary,'index.html'),html);

(async()=>{
    let browser;
    try {
        browser=await chromium.launch({executablePath:process.env.STRATA_CHROMIUM,headless:true});
        const page=await browser.newPage({viewport:{width:1280,height:800},reducedMotion:'reduce'});
        const errors=[],requests=[];
        page.on('pageerror',error=>errors.push(error.message));
        page.on('request',request=>{if(/^https?:/.test(request.url()))requests.push(request.url());});
        await page.addInitScript(()=>{
            const config={id:'development',name:'Development',engine:'postgres',host:'localhost',port:5432,database:'strata_test',username:'tester',readOnly:false,timeoutSeconds:30,tls:{mode:'verify-full',caPem:'',certificatePem:''},ssh:null};
            const columns=[{name:'id',dataType:'INTEGER',primaryKey:true,nullable:false},{name:'name',dataType:'TEXT',nullable:false},{name:'active',dataType:'BOOLEAN',nullable:true}];
            const structure={columns,indexes:[{name:'users_pkey',columns:['id'],unique:true}],foreignKeys:[],triggers:[],primaryKey:['id'],editable:true};
            const rows=Array.from({length:1000},(_,i)=>[i+1,i===0?'<img src=x onerror="window.injected=true">':'User '+(i+1),true]);
            const send=data=>window.dispatchEvent(new MessageEvent('message',{data}));
            window.fixture={messages:[],saved:null,connections:[config,{...config,id:'readonly',name:'Read Only',readOnly:true}],connection:null,transaction:'idle',queryDelay:0,held:null,locale:'en',pushLocale(locale){this.locale=locale;this.boot();},boot(){send({kind:'state',locale:this.locale,state:{version:1,connections:this.connections,drafts:{development:'SELECT id, name FROM users;',readonly:'SELECT id FROM users;'}}});}};
            const f=window.fixture;
            window.jdeLinks={
                bind(api,receive){f.receive=receive;f.bound=(f.bound||0)+1;},
                send(target,type,data){f.sent={target,type,data};}
            };
            f.structure=structure;
            const reply=(message,result,error)=>send({kind:'response',id:message.id,ok:!error,result:{...result,transaction:{state:f.transaction}},error});
            const session=()=>send({kind:'session',status:{connected:!!f.connection,connection:f.connection,transaction:{state:f.transaction}}});
            window.acquireVsCodeApi=()=>({postMessage(message){
                f.messages.push(message);
                if(message.action==='ready'){setTimeout(()=>f.boot(),0);return;}
                if(message.action==='persist'){f.saved=message.state;return;}
                if(message.action!=='strata')return;
                const {operation:op,args}=message;
                if(op==='cancel'&&f.held){const held=f.held;f.held=null;f.connection=null;f.transaction='unknown';session();reply(held,null,'cancelled');reply(message,{requested:true});return;}
                if(op==='query'&&f.queryDelay){f.held=message;return;}
                setTimeout(()=>{
                    let result={};
                    if(op==='connect'&&f.rejectConnection){reply(message,null,'invalid_connection');return;}
                    if(op==='connect'){f.connection=args.config;f.transaction='idle';result={connected:true};}
                    else if(op==='disconnect'){f.connection=null;f.transaction='idle';}
                    else if(op==='schema')result={tables:[{schema:'public',name:'users',kind:'table'},{schema:'public',name:'orders',kind:'table'}]};
                    else if(op==='structure')result=f.structure;
                    else if(op==='data')result={columns,rows:rows.slice(args.offset,args.offset+args.limit),affected:0,truncated:args.offset===0,hasMore:args.offset===0,structure:f.structure,editable:!f.connection.readOnly};
                    else if(op==='query')result=f.wide?{columns:Array.from({length:256},(_,i)=>({name:'column_'+i,dataType:'INTEGER'})),rows:Array.from({length:100},(_,r)=>Array.from({length:256},(_,c)=>r+c)),affected:0,truncated:false}:{columns,rows,affected:0,truncated:true,elapsedMs:3};
                    else if(op==='test_connection')result={success:true,engine:args.config.engine};
                    else if(op==='save_connection'){const c={...args.config};delete c.password;delete c.tls.privateKeyPem;f.connections.push(c);result={connection:c,connections:f.connections};}
                    else if(op==='save_secret')result={saved:true};
                    else if(op==='get_secret')result={saved:false};
                    else if(op==='file_grants')result=[{key:'strata.stale-db',path:'/test-only/unavailable.sqlite',kind:'sqlite_read',available:false}];
                    else if(op==='review_changes')result={reviewId:'review-1',statements:[{sql:'UPDATE "public"."users" SET "name" = $1 WHERE "id" = $2',params:[args.changes[0]?.values?.name,1]}]};
                    else if(op==='apply_changes'){f.transaction='open';result={applied:1,committed:false};}
                    else if(op==='commit'||op==='rollback'){f.transaction='idle';result={committed:op==='commit'};}
                    else if(op==='explain')result={estimated:!args.analyze,analyze:args.analyze,format:'postgres-json',plan:[{Plan:{'Node Type':'Hash Join','Total Cost':91,'Plan Rows':100,'Actual Total Time':args.analyze?2.3:undefined,'Actual Rows':args.analyze?98:undefined,'Actual Loops':args.analyze?1:undefined,Plans:[{'Node Type':'Seq Scan','Relation Name':'users','Total Cost':30,'Plan Rows':100},{'Node Type':'Hash','Total Cost':28,'Plan Rows':10,Plans:[{'Node Type':'Seq Scan','Relation Name':'orders','Total Cost':18,'Plan Rows':10}]}]}}]};
                    else if(op==='relations')result={tables:[{schema:'public',name:'users',columns:[...columns,...Array.from({length:7},(_,i)=>({name:'extra_'+i,dataType:'TEXT'}))]},{schema:'public',name:'orders',columns:[{name:'id',dataType:'INTEGER',primaryKey:true},{name:'user_id',dataType:'INTEGER'}]}],relationships:[{name:'orders_user_fkey',schema:'public',table:'orders',columns:['user_id'],referencedSchema:'public',referencedTable:'users',referencedColumns:['id'],onDelete:'CASCADE',onUpdate:'NO ACTION'}]};
                    else if(op==='monitoring')result={result:{columns:[{name:'state',dataType:'TEXT'},{name:'connections',dataType:'INTEGER'}],rows:[['active',1]]},readOnly:true,requiresDatabasePrivileges:true};
                    else if(op==='history')result={history:[{operation:'SELECT',elapsedMs:3,rows:1000,affected:0,connectionId:'development'}]};
                    else if(op==='admin_review')result={reviewId:'ddl-1',statements:[{sql:args.sql,params:[]}],implicitCommit:false,requiresConfirmation:true};
                    else if(op==='admin_apply'){f.transaction='open';result={applied:1};}
                    if(op==='explain'&&f.planOverride)result=f.planOverride;
                    if(!['save_connection','save_secret','get_secret','test_connection','prepare_restart','save_state','file_grants'].includes(op))session();
                    if(op==='file_grants')send({kind:'response',id:message.id,ok:true,result});else reply(message,result);
                },8);
            }});
        });
        const shot=async name=>{if(captures){fs.mkdirSync(captures,{recursive:true});await page.screenshot({path:path.join(captures,name+'.png')});}};
        const click=async name=>page.getByRole('button',{name,exact:true}).click();
        const count=async op=>page.evaluate(operation=>fixture.messages.filter(m=>m.operation===operation).length,op);
        await page.goto(pathToFileURL(path.join(temporary,'index.html')).href);
        await page.getByRole('heading',{name:'Saved Connections'}).waitFor();
        await click('Choose a Connection');
        assert.equal(await page.locator('dialog .connection').count(),2);
        await page.keyboard.press('Escape');
        assert.equal(await count('connect'),0);
        await page.evaluate(()=>document.fonts.ready);
        assert.ok(await page.evaluate(()=>document.fonts.size>=3),'bundled Halo fonts missing');
        assert.equal(await page.locator('.statusbar,.app-titlebar').count(),0,'module repeats native chrome');
        const inbound = message => page.evaluate(m=>fixture.receive(m),message);
        const buran = {source:'buran',type:'connection',data:{host:'127.0.0.1',name:'atlas-db',port:43123,engine:'postgres'}};
        await inbound(buran);
        assert.equal(await page.locator('[data-path="port"]').inputValue(),'43123');
        assert.equal(await page.locator('[data-path="host"]').inputValue(),'127.0.0.1');
        await page.locator('[data-path="name"]').fill('Keep this');
        await inbound(buran);
        assert.equal(await page.locator('[data-path="name"]').inputValue(),'Keep this');
        await page.keyboard.press('Escape');
        await click('Link a Connection to Mission');
        const checkConnectionRow = async name => {
            const logo = page.locator('dialog .engine').first();
            await logo.waitFor();
            await shot(name);
            const {width,height,offset} = await logo.evaluate(el => {
                const mark = el.getBoundingClientRect();
                const row = el.parentElement.getBoundingClientRect();
                return {width:mark.width,height:mark.height,offset:mark.y+mark.height/2-row.y-row.height/2};
            });
            assert.ok(width >= 20 && width <= 28 && height === width, `Unexpected engine mark ${width} × ${height}`);
            assert.ok(Math.abs(offset) <= 1, 'Engine mark is misaligned');
        };
        await checkConnectionRow('mission-picker');
        await page.locator('dialog button:has(.engine)').first().click();
        const link=await page.evaluate(()=>fixture.sent);
        assert.deepEqual(link,{target:'mission',type:'attach',data:{type:'connection',id:'development',label:'PostgreSQL · Development'}});
        await inbound({source:'mission',type:'resource',data:link.data});
        assert.match(await page.locator('dialog').innerText(),/Development/);
        await checkConnectionRow('mission-resource');
        await page.keyboard.press('Escape');
        for(const op of ['get_secret','save_connection','test_connection','connect','query'])assert.equal(await count(op),0);
        await page.evaluate(()=>fixture.pushLocale('ru'));
        await page.getByRole('heading',{name:'Сохранённые подключения'}).waitFor();
        await click('Выберите подключение');
        assert.equal(await page.locator('dialog .connection').count(),2);
        await page.keyboard.press('Escape');
        // The native webview supplies its own body padding and default font size.
        await page.evaluate(()=>{
            const style=document.createElement('style');
            style.textContent='body{padding:0 20px;font-size:14px}';
            document.head.prepend(style);
            fixture.original=fixture.connections;
            fixture.connections=[];
            fixture.pushLocale('ru');
        });
        await page.getByRole('heading',{name:'Подключитесь к базе данных'}).waitFor();
        await shot('00-ru-empty');
        // A document tab can start anywhere above this strip. Its fill must
        // continue across both halves, with the divider below the controls.
        const checkStrip = async () => {
            const geometry = await page.evaluate(() => {
                const left = document.querySelector('.navigator-switch');
                const right = document.querySelector('.tabs');
                const a = left.getBoundingClientRect(), b = right.getBoundingClientRect();
                const box = node => {
                    const {top, bottom} = node.getBoundingClientRect();
                    return [top, bottom, getComputedStyle(node).fontSize];
                };
                const background = node => getComputedStyle(node).backgroundColor;
                return {
                    seam: b.left - a.right,
                    step: a.bottom - b.bottom,
                    left: box(left.querySelector('.active')),
                    right: box(right.querySelector('.tab.active')),
                    colors: [background(left), background(right), background(document.documentElement)],
                    treeOffset: document.querySelector('.navigator-heading').getBoundingClientRect().top - b.bottom
                };
            });
            assert.equal(geometry.seam,0,'divider crosses the navigation strip');
            assert.equal(geometry.step,0,'uneven bottom rule');
            assert.equal(geometry.treeOffset,0,'tree header gap or overlap');
            assert.deepEqual(geometry.left,geometry.right,'different navigation text or button heights');
            assert.equal(new Set(geometry.colors).size,1,'navigation fill changes under document tabs');
        };
        for(const [width,size] of [[1376,14],[1024,16],[901,18],[900,14],[830,14],[720,16],[651,18]]){
            await page.setViewportSize({width,height:760});
            await page.evaluate(px=>document.documentElement.style.setProperty('--vscode-font-size',px+'px'),size);
            const panel=await page.locator('.navigator').evaluate(nav=>({
                start:nav.getBoundingClientRect().left,
                end:document.querySelector('.workbench').getBoundingClientRect().right,
                duplicated:!!nav.querySelector('.strata-mark,.primary'),
                overflow:[...nav.querySelectorAll('button,.navigator-switch > *')].filter(n=>n.scrollWidth>n.clientWidth+1).map(n=>n.innerText),
                tabs:[...nav.querySelectorAll('.navigator-switch > *')].map(n=>n.offsetHeight)
            }));
            assert.equal(panel.start,0);
            assert.equal(panel.end,width);
            assert.equal(panel.duplicated,false);
            assert.deepEqual(panel.overflow,[]);
            assert.ok(panel.tabs.every(h=>h<=36),'wrapped navigator tabs');
            await checkStrip();
        }
        await page.setViewportSize({width:1280,height:800});
        await page.evaluate(()=>{
            document.documentElement.style.removeProperty('--vscode-font-size');
            fixture.connections=fixture.original;
            fixture.pushLocale('en');
        });
        await checkStrip();
        await page.locator('.navigator-heading button').click();
        assert.equal(await page.locator('.engine-card').count(),6);
        const logos=page.locator('.engine-card img');
        assert.equal(await logos.count(),6);
        assert.equal(await logos.evaluateAll(async imgs=>{
            await Promise.all(imgs.map(img=>img.decode()));
            return new Set(imgs.filter(img=>img.naturalWidth && img.src.startsWith('data:image/svg+xml;base64,')).map(img=>img.src)).size;
        }),6);
        assert.ok(await page.locator('.tree-row.connection img').count()>=2);
        await shot('01-engines');
        await click('SQL Server');
        assert.ok((await page.locator('dialog').innerText()).includes('minimal privileges'));
        await page.getByLabel('Host',{exact:true}).fill('localhost');
        await page.getByLabel('Database',{exact:true}).fill('test_only');
        const nameField=page.getByLabel('Name',{exact:true});
        await nameField.fill('я'.repeat(81));
        await click('Next');
        assert.equal(await nameField.inputValue(),'я'.repeat(81));
        assert.equal(await nameField.getAttribute('aria-invalid'),'true');
        assert.match(await page.locator('#field-name').innerText(),/162 \/ 160/);
        assert.equal(await count('save_connection'),0);
        await nameField.fill('я'.repeat(80));
        assert.equal(await page.locator('#field-name').isVisible(),false);
        await click('Next');
        assert.ok((await page.locator('dialog').innerText()).includes('not client PEM'));
        assert.equal(await page.getByLabel('Client Certificate PEM',{exact:true}).count(),0);
        await page.keyboard.press('Escape');
        await page.locator('.navigator-heading button').click();
        await click('PostgreSQL');
        await page.getByLabel('Name',{exact:true}).fill('Wizard Connection');
        await page.getByLabel('Host',{exact:true}).fill('localhost');
        await page.getByLabel('Database',{exact:true}).fill('strata_test');
        await page.getByLabel('Password',{exact:true}).fill('TEST_ONLY_SECRET_NOT_PERSISTED');
        await click('Read and Write');
        await click('Next');
        assert.equal(await page.getByLabel('TLS Verification').inputValue(),'verify-full');
        await page.getByLabel('Connect Through SSH').check();
        await page.getByLabel('SSH Host').fill('ssh.example.test');
        await page.getByLabel('Server Key SHA256 Fingerprint').fill('SHA256:test-only-fingerprint');
        await shot('02-ssh-tls');
        await click('Next');
        await click('Test Connection');
        await page.getByRole('heading',{name:'Connection Verified'}).waitFor();
        assert.equal(await count('query'),0,'test connection executed editor SQL');
        await click('Save Only');
        await page.locator('dialog').waitFor({state:'hidden'});
        const leakedPaths=await page.evaluate(()=>{const found=[];const walk=(value,path)=>{if(typeof value==='string'&&value.includes('TEST_ONLY_SECRET'))found.push(path);else if(value&&typeof value==='object')for(const[k,v]of Object.entries(value))walk(v,path+'.'+k);};walk(fixture.saved,'state');return found;});
        assert.deepEqual(leakedPaths,[],'secret reached persisted UI state');
        await page.evaluate(()=>fixture.rejectConnection=true);
        await click('Choose a Connection');
        await page.locator('dialog').getByRole('button',{name:'Development',exact:true}).click();
        await page.getByRole('heading',{name:'Could Not Connect'}).waitFor();
        await page.evaluate(()=>fixture.rejectConnection=false);
        await click('Retry');
        await page.locator('.editor-stack textarea').waitFor();
        await click('Disconnect');
        await page.getByRole('heading',{name:'Disconnected'}).waitFor();
        await click('Reconnect');
        await page.locator('.editor-stack textarea').waitFor();
        await page.keyboard.press('Meta+s');
        await page.waitForFunction(()=>fixture.messages.some(m=>m.operation==='save_state'));
        assert.ok(await page.locator('.tabs').evaluate(nav=>[...nav.querySelectorAll('.tab')].every((node,index,all)=>!index||node.getBoundingClientRect().left>=all[index-1].getBoundingClientRect().right-1)),'top tabs overlap');
        await click('Run');
        await page.locator('.grid-row').first().waitFor();
        assert.ok(await page.locator('.grid-row').count()<50,'grid renders the entire result');
        assert.equal(await page.locator('.grid-cell img').count(),0,'database text was parsed as HTML');
        assert.equal(await page.evaluate(()=>window.injected),undefined,'database text executed');
        assert.ok((await page.locator('.grid-cell').allTextContents()).some(t=>t.includes('<img src=x')));
        await page.locator('.grid-wrap').evaluate(node=>node.scrollTop=31000);
        await page.waitForFunction(()=>document.querySelector('.grid-row')?.getAttribute('aria-rowindex')>950);
        assert.ok(await page.locator('.grid-row').count()<50);
        await shot('03-query-grid');
        await page.evaluate(()=>fixture.wide=true);
        await click('Run');
        await page.waitForFunction(()=>document.querySelector('[role=grid]')?.getAttribute('aria-colcount')==='257');
        assert.ok(await page.locator('[role=gridcell]').count()<500,'wide result grid did not virtualize columns');
        await page.locator('.grid-wrap').evaluate(node=>node.scrollLeft=32000);
        await page.waitForFunction(()=>[...document.querySelectorAll('[role=gridcell]')].some(n=>Number(n.style.gridColumn)>=240));
        const scroll=await page.locator('.grid-wrap').evaluate(async node=>{
            const samples=[];for(let i=0;i<30;i++){const start=performance.now();node.scrollTop=i*32;await new Promise(requestAnimationFrame);await new Promise(requestAnimationFrame);samples.push(performance.now()-start);}return samples;
        });
        await page.evaluate(()=>fixture.wide=false);
        await page.getByRole('button',{name:'users',exact:true}).click();
        await page.locator('[data-delete-row]').waitFor();
        await click('Filter Rows');
        await page.getByLabel('Column',{exact:true}).selectOption('name');
        await page.getByLabel('Equals',{exact:true}).fill("x' OR 1=1 --");
        await click('Apply Filter');
        await page.waitForFunction(()=>fixture.messages.filter(m=>m.operation==='data').at(-1)?.args.filter.value==="x' OR 1=1 --");
        assert.deepEqual(await page.evaluate(()=>fixture.messages.filter(m=>m.operation==='data').at(-1).args.filter),{column:'name',value:"x' OR 1=1 --"});
        await click('Clear Filter');
        await page.waitForFunction(()=>!document.querySelector('.operation'));
        await page.locator('.grid-wrap').focus();
        await page.keyboard.press('ArrowDown');
        await page.keyboard.press('ArrowRight');
        assert.equal(await page.evaluate(()=>document.activeElement.dataset.column),'1','grid arrows lost focus');
        await page.keyboard.press('Enter');
        await page.getByRole('heading',{name:'Edit Cell',exact:true}).waitFor();
        await page.locator('dialog').getByRole('button',{name:'Cancel',exact:true}).click();
        await page.locator('.grid-row').first().getByRole('gridcell').nth(1).dblclick();
        await page.getByLabel('Value',{exact:true}).fill('Changed name');
        await page.locator('dialog').getByRole('button',{name:'Save',exact:true}).click();
        assert.equal(await count('apply_changes'),0,'editing wrote before review');
        await click('Review Changes');
        await page.locator('.sql-review').waitFor();
        assert.ok((await page.locator('.sql-review').innerText()).includes('Changed name'));
        await shot('04-review');
        await click('Apply in Transaction');
        await page.locator('.transaction-bar').waitFor();
        assert.equal(await count('commit'),0,'apply committed implicitly');
        await shot('05-transaction');
        await click('Commit');
        await page.locator('dialog').getByRole('button',{name:'Yes',exact:true}).click();
        await page.locator('.transaction-bar').waitFor({state:'hidden'});
        assert.equal(await count('commit'),1);
        await click('Read Only');
        await page.getByRole('button',{name:'users',exact:true}).click();
        assert.equal(await page.getByRole('button',{name:'Add Row',exact:true}).isEnabled(),false);
        assert.equal(await page.getByRole('button',{name:'Next Page',exact:true}).isEnabled(),true,'read-only pagination missing');
        await click('Next Page');
        await page.waitForFunction(()=>document.querySelector('.grid-footer')?.textContent.includes('Page 2'));
        await click('Query');
        const priorExplain=await count('explain');
        await click('Analyze');
        assert.equal(await count('explain'),priorExplain,'ANALYZE executed without consent');
        await shot('06-analyze-confirmation');
        await click('Execute and Analyze');
        await page.locator('.plan-map').waitFor();
        assert.ok((await page.locator('.plan-map').innerText()).includes('2.3 ms'));
        assert.equal(await page.locator('.plan-children .plan-branch').count(),3,'plan map lost parent relationships');
        await click('Tree');
        assert.equal(await page.locator('.plan-node').count(),4);
        await page.evaluate(()=>fixture.planOverride={format:'sqlserver-xml',analyze:false,plan:'<ShowPlanXML xmlns="http://schemas.microsoft.com/sqlserver/2004/07/showplan"><RelOp PhysicalOp="Nested Loops" EstimatedTotalSubtreeCost="8.5" EstimateRows="10"><NestedLoops><RelOp PhysicalOp="Index Scan" EstimatedTotalSubtreeCost="3" EstimateRows="10"/></NestedLoops></RelOp></ShowPlanXML>'});
        await click('Explain');
        await page.waitForFunction(()=>document.querySelector('.plan-node')?.textContent.includes('Nested Loops'));
        assert.equal(await page.locator('.plan-node').count(),2);
        await page.evaluate(()=>fixture.planOverride={format:'oracle-text',analyze:false,plan:{columns:[{name:'PLAN_TABLE_OUTPUT'}],rows:[['Plan hash value: 123'],['| 0 | SELECT STATEMENT |'],['| 1 | TABLE ACCESS FULL | USERS |']]}});
        await click('Explain');
        await page.waitForFunction(()=>document.querySelector('#view')?.textContent.includes('TABLE ACCESS FULL'));
        assert.equal(await page.locator('.plan-node').count(),0,'text plan invented generic nodes');
        await page.evaluate(()=>delete fixture.planOverride);
        await click('Relations');
        await page.locator('.entity').first().waitFor();
        assert.equal(await page.locator('.entity').first().locator('.field').count(),10,'ER fields were truncated away from endpoints');
        await page.locator('.graph-lines path').click({force:true});
        await page.locator('.inspector').waitFor();
        assert.ok(await page.locator('.tabs').evaluate(nav=>[...nav.querySelectorAll('.tab')].every((node,index,all)=>!index||node.getBoundingClientRect().left>=all[index-1].getBoundingClientRect().right-1)),'relations top tabs overlap');
        await shot('07-relations');
        await page.locator('.tabs').getByRole('button',{name:'History',exact:true}).click();
        await page.locator('.history-row').waitFor();
        assert.ok((await page.locator('.history-row').innerText()).includes('SELECT'));
        assert.equal(await page.getByRole('button',{name:'Use Query',exact:true}).count(),0,'metadata-only history invented SQL');
        await click('Development');
        await click('Monitoring');
        await page.locator('.grid-row').first().waitFor();
        await click('Create Table');
        await page.locator('dialog').getByRole('button',{name:'SQL Review',exact:true}).click();
        await page.getByRole('button',{name:'Apply Reviewed SQL',exact:true}).waitFor();
        assert.equal(await count('admin_apply'),0);
        await click('Apply Reviewed SQL');
        await page.locator('.transaction-bar').waitFor();
        await click('Roll Back');
        await page.locator('dialog').getByRole('button',{name:'Yes',exact:true}).click();
        await page.locator('.transaction-bar').waitFor({state:'hidden'});
        await click('Query');
        await page.evaluate(()=>fixture.queryDelay=100000);
        await click('Run');
        await page.getByRole('button',{name:'Stop',exact:true}).waitFor({state:'visible'});
        await click('Stop');
        await page.getByRole('heading',{name:'Disconnected'}).waitFor();
        assert.ok((await page.locator('.transaction-bar').innerText()).includes('Unknown'),'cancellation hid ambiguous transaction outcome');
        await page.evaluate(()=>{fixture.queryDelay=0;fixture.transaction='idle';fixture.pushLocale('ru');});
        await page.locator('.navigator-heading button').click();
        assert.ok(await page.locator('.context').evaluate(n=>n.offsetHeight<=48),'toolbar wraps at desktop width');
        await shot('08-russian-engines');
        await click('Закрыть');
        await click('Development');
        await page.locator('dialog').getByRole('button',{name:'Да',exact:true}).click();
        await page.getByRole('button',{name:'users',exact:true}).click();
        await page.locator('.grid-row').first().waitFor();
        await page.evaluate(()=>fixture.structure={...fixture.structure,editable:false,writeSafety:'non-transactional'});
        await page.getByRole('button',{name:'users',exact:true}).click();
        await page.waitForFunction(()=>document.querySelector('.draft-bar')?.textContent.includes('не поддерживает откат'));
        await page.evaluate(()=>{fixture.structure={...fixture.structure,editable:true,writeSafety:'transactional'};window.dispatchEvent(new MessageEvent('message',{data:{kind:'credential_warning',error:'stored_credentials_unavailable'}}));});
        assert.ok((await page.locator('#notice').innerText()).includes('Связка ключей недоступна'));
        assert.equal(await page.locator('#notice').evaluate(note=>{
            const footer=document.querySelector('.grid-footer').getBoundingClientRect();
            return footer.bottom<=note.getBoundingClientRect().top+1;
        }),true,'Keychain warning overlapped result pagination');
        await page.getByRole('button',{name:'users',exact:true}).click();
        assert.ok(await page.locator('.connection-name').evaluateAll(nodes=>nodes.length>0&&nodes.every(n=>n.parentElement.title===n.innerText&&n.clientHeight<=24)));
        for(const theme of themes){
            await page.evaluate(theme=>{for(const [key,value]of Object.entries(theme.colors))document.documentElement.style.setProperty('--vscode-'+key.replaceAll('.','-'),value);document.body.classList.toggle('vscode-light',theme.type==='light');},theme);
            assert.ok(await page.locator('.grid-wrap').isVisible(),'theme scenario does not contain real working grid');
            await checkStrip();
            await shot('theme-'+theme.id);
        }
        await page.evaluate(()=>{fixture.transaction='open';window.dispatchEvent(new MessageEvent('message',{data:{kind:'session',status:{connected:true,connection:fixture.connection,transaction:{state:'open'}}}}));});
        await click('Доступ к локальным файлам');
        await page.getByRole('heading',{name:'Доступ к локальным файлам',exact:true}).waitFor();
        assert.ok((await page.locator('dialog').innerText()).includes('Файл сейчас недоступен'));
        await shot('10-file-access');
        await click('Отозвать доступ');
        await page.locator('dialog').getByRole('button',{name:'Да',exact:true}).click();
        await page.getByRole('heading',{name:'Откатить',exact:true}).waitFor();
        await page.locator('dialog').getByRole('button',{name:'Да',exact:true}).click();
        await page.waitForFunction(()=>fixture.messages.some(m=>m.action==='strata_revoke_files'));
        const revokeFlow=await page.evaluate(()=>fixture.messages.slice(fixture.messages.findLastIndex(m=>m.operation==='file_grants')).filter(m=>['rollback','disconnect','prepare_restart'].includes(m.operation)||m.action==='strata_revoke_files').map(m=>m.operation||m.action));
        assert.deepEqual(revokeFlow,['rollback','disconnect','prepare_restart','strata_revoke_files'],'file access revoked before resolving live transaction');
        await page.setViewportSize({width:480,height:800});
        if(!await page.locator('.navigator-heading button').isVisible())await page.locator('.nav-toggle').click();
        await page.locator('.navigator-heading button').click();
        await shot('08-compact-engines');
        await click('Oracle');
        await shot('09-compact-russian-wizard');
        assert.ok(await page.locator('dialog').evaluate(n=>n.getBoundingClientRect().right<=innerWidth),'dialog escaped compact viewport');
        assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),'view has horizontal overflow');
        assert.ok(await page.getByLabel('Каталог Oracle Instant Client').isVisible());
        await page.evaluate(()=>document.documentElement.style.setProperty('--vscode-font-size','18px'));
        const lastField=page.getByLabel('Каталог Oracle Instant Client');
        await page.locator('[data-path="timeoutSeconds"]').focus();
        await page.keyboard.press('Tab');
        assert.ok(await lastField.evaluate(input=>{
            const box=input.getBoundingClientRect();
            const body=document.querySelector('dialog .modal-body').getBoundingClientRect();
            return document.activeElement===input&&box.top>=body.top-1&&box.bottom<=body.bottom+1&&
              box.bottom<=document.querySelector('.modal-footer').getBoundingClientRect().top+1;
        }),'Tab must reveal the last connection field above the footer');
        await page.evaluate(()=>document.documentElement.style.removeProperty('--vscode-font-size'));
        assert.ok((await page.locator('dialog').innerText()).includes('минимальными правами'));
        await page.getByLabel('Название',{exact:true}).fill('Test Oracle');
        await page.getByLabel('Адрес',{exact:true}).fill('localhost');
        await page.getByLabel('База данных',{exact:true}).fill('test_only');
        await click('Далее');
        assert.ok((await page.locator('dialog').innerText()).includes('внешний wallet'));
        await page.keyboard.press('Escape');
        await page.setViewportSize({width:1280,height:800});
        assert.deepEqual(errors,[],'browser errors');
        assert.deepEqual(requests,[],'offline view issued remote requests');
        const ordered=scroll.slice().sort((a,b)=>a-b);
        console.log(JSON.stringify({ok:true,checks:['six-engine wizard','engine-specific capability notices','verified TLS and SSH pin UI','modal autofocus preserves active input','acknowledged draft save','secret-free persistence','1000-row virtualization','256-column virtualization','keyboard grid navigation and editing','literal SQL data','bound filter values','review-before-apply','explicit commit and rollback','sequential dialog confirmations','transaction-safe exact file access revocation','read-only pagination','explicit ANALYZE','ER field endpoints','hierarchical plans','inert SQL Server XML','Oracle raw plan fidelity','metadata-only history','DDL review','cancel connection/TX loss and recovery','nonoverlapping top tabs','continuous navigation strip','EN/RU','five actual repository palettes with working grid','compact viewport','bundled fonts','offline CSP'],headlessScrollTwoFramesMs:{median:ordered[15],p95:ordered[28],samples:ordered.length},screenshots:captures||null},null,2));
    } finally {await browser?.close();fs.rmSync(temporary,{recursive:true,force:true});}
})().catch(error=>{console.error(error);process.exitCode=1;});
