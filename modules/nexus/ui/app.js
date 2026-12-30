// An invocation owns one navigator and one connection. Data stays in memory.
// Only saved requests, query history and non-secret settings may be persisted.
(() => {
  'use strict';
  const host=acquireVsCodeApi();
  const byId=id=>document.getElementById(id);
  const nav=byId('navigator'), modes=byId('modes'), canvas=byId('canvas'), dialog=byId('modal');
  const state={saved:[],history:[],connections:[],config:null,database:'',collection:'',mode:'documents',
    collections:[],views:[],databases:[],version:''};
  let ru=false, linksReady=false, seq=0, toastTimer, progressTimer, reviewCancel;
  const inflight=new Map();
  const t=(en,rus)=>ru?rus:en;
  const errors={
    invalid_connection:['Check the connection fields.','Проверьте параметры подключения.'],
    invalid_database:['Check the database name or Redis database number.','Проверьте имя базы или номер базы Redis.'],
    invalid_collection:['Check the collection name.','Проверьте название коллекции.'],
    authentication_failed:['Check your username, password and authentication database.','Проверьте имя пользователя, пароль и базу аутентификации.'],
    password_required:['Enter the password for this destination again.','Заново введите пароль для этого адреса.'],
    permission_denied:['The required access was denied.','Недостаточно прав для этого действия.'],
    connection_failed:['Could not connect. Check the address, port and TLS.','Не удалось подключиться. Проверьте адрес, порт и TLS.'],
    timeout:['The operation timed out. Narrow the query or check the connection.','Время ожидания истекло. Уточните запрос или проверьте соединение.'],
    session_busy:['Wait for the current operation or cancel it.','Дождитесь конца операции или отмените её.'],
    cancelled:['Operation cancelled.','Операция отменена.'],
    keychain_failed:['Could not access the macOS Keychain.','Нет доступа к Связке ключей macOS.'],
    connection_limit:['You can save up to 32 connections.','Можно сохранить до 32 подключений.'],
    invalid_query:['Check query syntax, field types and operators.','Проверьте синтаксис запроса, типы полей и операторы.'],
    unsupported_query:['Use find, countDocuments or aggregate. JavaScript is disabled.','Используйте find, countDocuments или aggregate. Выполнение JavaScript отключено.'],
    unsafe_integer:['Wrap large integers in NumberLong("…").','Для больших целых чисел используйте NumberLong("…").'],
    unsafe_query:['Writing pipelines and server scripts are disabled.','Запись из агрегации и серверные скрипты отключены.'],
    invalid_document:['Check the document and its field types.','Проверьте документ и типы полей.'],
    invalid_pagination:['Invalid offset or page size.','Неверное смещение или размер страницы.'],
    collection_not_found:['Collection no longer exists. Refresh the list.','Коллекция недоступна. Обновите список.'],
    invalid_index:['Check index keys and directions.','Проверьте поля и порядок индекса.'],
    duplicate_key:['A unique key already exists.','Такой уникальный ключ уже есть.'],
    read_only:['This connection is read-only.','Подключение доступно только для чтения.'],
    invalid_review:['Review the change again before applying it.','Проверьте изменение ещё раз перед применением.'],
    conflict:['The original changed. Reload the data before editing again.','Исходные данные изменились. Обновите их перед повторным редактированием.'],
    write_uncertain:['Write outcome unknown. Reconnect and verify before retrying.','Результат записи неизвестен. Подключитесь заново и проверьте данные перед повтором.'],
    database_error:['MongoDB rejected the request. Check the data and access rights.','MongoDB отклонила запрос. Проверьте данные и права доступа.'],
    redis_error:['Redis rejected the request. Check access rights and key type.','Redis отклонила запрос. Проверьте права доступа и тип ключа.'],
    redis_version_unsupported:['Redis 7 or later is required.','Нужен Redis версии 7 или новее.'],
    redis_type_unsupported:['Unsupported Redis data type.','Этот тип данных Redis не поддерживается.'],
    invalid_key:['Check the key.','Проверьте ключ.'],
    invalid_cursor:['Refresh the key list to resume.','Обновите список ключей.'],
    invalid_pattern:['Check the search pattern.','Проверьте шаблон поиска.'],
    invalid_limit:['Invalid page size.','Неверный размер страницы.'],
    invalid_value:['Check the value and data type.','Проверьте значение и тип данных.'],
    invalid_ttl:['Check the key expiration time.','Проверьте срок действия ключа.'],
    unsupported_binary:['This binary value cannot be displayed as UTF-8.','Двоичное значение нельзя показать как текст UTF-8.'],
    not_connected:['Connect to a database first.','Сначала подключитесь к базе.'],
    limit_exceeded:['Size limit reached. Reduce the result or query size.','Превышен лимит. Уменьшите объём результата или запроса.']
  };
  errors.operation_timeout=errors.timeout;
  errors.result_too_large=errors.limit_exceeded;
  function message(err){
    const code=typeof err==='string'?err:err?.message;
    return Object.hasOwn(errors,code)?t(...errors[code]):t('Could not complete the operation.','Не удалось завершить операцию.');
  }
  function notice(text,failed=false){
    const n=byId('notice');
    (dialog.open ? dialog : document.body).append(n);
    n.textContent=text;n.hidden=false;n.classList.toggle('failed',failed);
    clearTimeout(toastTimer);
    toastTimer=setTimeout(()=>{n.hidden=true},failed?6500:3000);
  }
  function error(err){notice(message(err),true)}
  function node(tag,cls,...content){
    const n=document.createElement(tag);if(cls)n.className=cls;
    n.append(...content.flat().filter(x=>x!=null));return n;
  }
  function icon(name,size=16){
    let el;
    const template=byId(name);
    if(template instanceof HTMLTemplateElement) el=template.content.firstElementChild.cloneNode(true);
    else{
      el=document.createElementNS('http://www.w3.org/2000/svg','svg');
      const use=document.createElementNS(el.namespaceURI,'use');
      use.setAttribute('href','#nx-'+name); el.append(use);
    }
    if(name==='hubble') el.style.color='var(--mint)';
    el.classList.add('icon');el.setAttribute('aria-hidden','true');
    el.setAttribute('width',size);el.setAttribute('height',size);return el;
  }
  const grow=()=>node('span','grow');
  function button(label,glyph,act,cls='',small=false){
    const el=node('button',cls,glyph?icon(glyph,small?17:16):null,small?null:label);
    el.type='button';el.title=label;el.setAttribute('aria-label',label);
    el.addEventListener('click',()=>Promise.resolve().then(act).catch(error));
    return el;
  }
  const tool=(name,glyph,act)=>button(name,glyph,act,'tool',true);
  function close(){
    if(dialog.open)dialog.close();
    if(dialog.contains(byId('notice'))){
      byId('notice').hidden=true;
      document.body.append(byId('notice'));
    }
    dialog.replaceChildren();
    reviewCancel?.();reviewCancel=null;
  }
  function modal(title,content,foot){
    if(dialog.open)close();
    dialog.replaceChildren(node('header','row',icon('hubble',25),node('h2','',title),grow(),tool(t('Close','Закрыть'),'close',close)),
      node('section','modal-body',content),node('footer','row',grow(),foot));
    dialog.showModal();
    const focus=dialog.querySelector('input:not([type=hidden]),textarea,footer button');
    focus?.focus();
  }
  dialog.addEventListener('cancel',e=>{e.preventDefault();close()});
  dialog.addEventListener('click',e=>{
    if(e.target!==dialog)return;
    const r=dialog.getBoundingClientRect();
    if(e.clientX<r.left||e.clientX>r.right||e.clientY<r.top||e.clientY>r.bottom)close();
  });
  const cancelButton=()=>button(t('Cancel','Отмена'),'',close);
  let reading=null;
  const reads=new Set(['find','indexes','stats','schema','aggregate','count','explain','redis_get','redis_stats','scan']);
  function rpc(operation,args={}){
    if(!reads.has(operation))return request(operation,args);
    // A fast click on another collection can outrun the previous page. Only
    // supersede a read. Never cancel a confirmed write behind the user's back.
    const previous=reading;
    const current={};
    reading=current;
    current.done=(async()=>{
      if(previous){
        if(previous.started)await cancel();
        await previous.done.catch(()=>{});
        if(reading!==current)throw new Error('cancelled');
      }
      current.started=true;
      return request(operation,args);
    })().finally(()=>{if(reading===current)reading=null});
    return current.done;
  }
  function request(operation,args){
    const id=String(++seq);
    const payload={action:'nexus',id,operation,args:{database:state.database,collection:state.collection,...args}};
    if(['find','aggregate','count','explain','review','indexes','schema','stats','redis_get'].includes(operation)){
      payload.ordered=JSON.stringify(payload.args);
      delete payload.args;
    }
    if(new TextEncoder().encode(JSON.stringify(payload)).length>448*1024)return Promise.reject(new Error('limit_exceeded'));
    return new Promise((resolve,reject)=>{
      const timer=setTimeout(()=>{inflight.delete(id);reject(new Error(operation==='apply'?'write_uncertain':'timeout'))},40000);
      inflight.set(id,{resolve,reject,timer});
      host.postMessage(payload);
    });
  }
  function cancel(){return rpc('cancel').catch(error)}
  function progress(active){
    const p=byId('progress');
    clearTimeout(progressTimer);p.hidden=true;
    if(active)progressTimer=setTimeout(()=>{
      p.replaceChildren(node('i','spin'),t('Working…','Выполнение…'),button(t('Cancel','Отменить'),'debug-stop',cancel));
      p.hidden=false;
    },300);
  }
  function persist(){
    host.postMessage({action:'persist',state:{saved:state.saved,history:state.history}});
    sidebar();
  }
  function reset(keepDrafts=false){
    window.NexusDocuments.reset();
    window.NexusRedis.reset();
    window.NexusQuery.reset(keepDrafts);
  }
  function dismissNavigator(){
    if(matchMedia('(max-width:930px)').matches)byId('nexus').classList.remove('nav-hidden');
  }
  function offline(){
    reset();Object.assign(state,{config:null,collection:'',database:'',databases:[],collections:[],views:[],mode:'documents'});
    render();
  }
  async function review(operation,args){
    if(state.config?.readOnly!==false)throw new Error('read_only');
    const scope={database:state.database,collection:state.collection,...args};
    const context=state.config;
    const result=await rpc('review',{operation,args:scope});
    if(context!==state.config || (operation!=='create_collection'&&
        (scope.database!==state.database||scope.collection!==state.collection)))throw new Error('invalid_review');
    const deletion=['delete','drop_collection','drop_index','redis_delete'].includes(operation);
    const names={
      delete:t('Delete Document','Удалить документ'),drop_collection:t('Drop Collection','Удалить коллекцию'),
      drop_index:t('Drop Index','Удалить индекс'),create_index:t('Create Index','Создать индекс'),
      create_collection:t('Create Collection','Создать коллекцию'),replace:t('Update Document','Изменить документ'),
      insert:t('Add Document','Добавить документ'),redis_delete:t('Delete Key','Удалить ключ'),
      redis_set:t('Write Key','Записать ключ'),redis_ttl:t('Change Expiration','Изменить срок действия')
    };
    const pretty=v=>JSON.stringify(v??null,null,2);
    const frame=node('div','nx-diff');
    const values=operation.startsWith('redis_')
      ?window.NexusRedis.reviewValues(result,t):[result.before,result.after];
    if(!values[0]&&deletion)values[0]=scope;
    values.forEach((v,i)=>{
      if(v==null)return;
      const lines=pretty(v).split('\n'), other=pretty(values[1-i]).split('\n');
      const pre=node('pre','');
      if(lines.length<2000) lines.forEach((line,j)=>pre.append(node('span',other[j]===line?'':i?'inserted':'removed',line+'\n')));
      else pre.textContent=lines.join('\n');
      frame.append(node('div','',node('h3','',i?t('After','После'):t('Before','До')),pre));
    });
    const path=[context.name,scope.database,scope.collection,scope.name,scope.key&&typeof scope.key==='string'?JSON.stringify(scope.key):''].filter(Boolean).join('  /  ');
    const box=node('div','nx-review',node('p','',path),frame);
    if(deletion)box.append(node('p','warn',t('This action cannot be undone.','Это действие нельзя отменить.')));
    const accept=await new Promise(resolve=>{
      const apply=button(names[operation],deletion?'trash':'check',()=>{
        if(requiresName&&confirm.value!==scope.collection)return;
        reviewCancel=null;close();resolve(true);
      },deletion?'danger':'primary');
      const requiresName=operation==='drop_collection';
      let confirm;
      if(requiresName){
        confirm=node('input');confirm.placeholder=scope.collection;apply.disabled=true;
        confirm.oninput=()=>{apply.disabled=confirm.value!==scope.collection};
        box.append(node('label','field',t('Type the collection name to confirm','Для подтверждения введите имя коллекции'),confirm));
      }
      modal(t('Review Changes','Проверьте изменения'),box,[cancelButton(),apply]);
      reviewCancel=()=>resolve(false);
    });
    if(!accept){
      await rpc('discard_review',{token:result.token});
      return false;
    }
    try{await rpc('apply',{token:result.token})}catch(err){if(err.message==='write_uncertain')offline();throw err}
    notice(t('Changes applied','Изменения применены'));return true;
  }
  const api={state,t,icon,rpc,review,modal,close,cancel,persist,switchMode,message,error,notice,linkQuery,
    copy:body=>host.postMessage({action:'copy',body}),export:(name,body)=>host.postMessage({action:'export',name,body})};


  function field(name,value,kind='text'){
    const input=node('input');input.name=name;input.type=kind;
    input.autocomplete='off';input.spellcheck=false;
    if(kind==='checkbox')input.checked=!!value;else input.value=value??'';
    return input;
  }
  const labeled=(text,input)=>node('label',input.type==='checkbox'?'row opt':'field',...(input.type==='checkbox'?[input,text]:[text,input]));
  function wizard(config){
    const editing=!!config?.id,wasActive=editing&&config.id===state.config?.id;
    const id=config?.id||window.NexusNavigation.newId('nx-');
    let engine=config?.engine||'mongo';
    const name=field('name',config?.name||'MongoDB · Local');
    const hostField=field('host',config?.host||'127.0.0.1');
    const port=field('port',config?.port||27017,'number');
    const database=field('database',config?.database||'');
    const username=field('username',config?.username);
    const authDb=field('authDb',config?.authDb??'admin');
    const password=field('password','','password');password.autocomplete='new-password';
    const tls=field('tls',config?.tls,'checkbox');
    const readOnly=field('readOnly',config?.readOnly??true,'checkbox');
    const remember=field('remember',config?.hasPassword??false,'checkbox');
    const feedback=node('p','form-message');feedback.setAttribute('role','status');
    let running=false;
    const title=editing?t('Connection Settings','Настройки подключения'):t('New Connection','Новое подключение');
    const engines=node('div','engines'),form=node('form','fields');
    const renderEngine=()=>{
      const mongo=engine==='mongo';
      if(config?.hasPassword)password.placeholder=t('Saved in Keychain','Сохранён в Связке ключей');
      database.placeholder=mongo?t('All databases','Все базы'):'0';
      engines.replaceChildren(...['mongo','redis'].map(key=>{
        const el=button(key==='mongo'?'MongoDB':'Redis',key,()=>{
          if(engine===key||running)return;
          engine=key;
          const isMongo=engine==='mongo';
          name.value=isMongo?'MongoDB · Local':'Redis · Local';
          port.value=isMongo?'27017':'6379';database.value=isMongo?'':'0';
          password.value='';feedback.textContent='';renderEngine();
        },key===engine?'picked':'');
        el.disabled=editing&&key!==engine;el.setAttribute('aria-pressed',String(key===engine));return el;
      }));
      form.replaceChildren(labeled(t('Connection name','Название подключения'),name),labeled(mongo?t('Database','База данных'):t('Database number','Номер базы'),database),
        labeled(t('Host','Сервер'),hostField),labeled(t('Port','Порт'),port),
        labeled(t('Username','Пользователь'),username),labeled(t('Password','Пароль'),password));
      if(mongo)form.append(labeled(t('Authentication database','База аутентификации'),authDb));
      form.append(labeled(t('Remember in Keychain','Сохранить в Связке ключей'),remember),
        labeled(t('Use TLS','Использовать TLS'),tls),labeled(t('Read-only','Только чтение'),readOnly));
    };
    renderEngine();
    form.oninput=()=>feedback.replaceChildren();
    form.onsubmit=e=>{e.preventDefault();submit('connect')};
    const box=node('div','nx-wizard',engines,form,feedback);
    const test=button(t('Test','Проверить'),'pulse',()=>submit('test'));
    const save=button(t('Save','Сохранить'),'save',()=>submit('save'));
    const open=button(t('Connect','Подключиться'),'plug',()=>submit('connect'),'primary');
    async function submit(action){
      if(running)return;
      const cfg={id,name:name.value.trim(),engine,host:hostField.value.trim(),port:Number(port.value),database:database.value.trim(),
        username:username.value,authDb:engine==='mongo'?authDb.value.trim():'',tls:tls.checked,readOnly:readOnly.checked,
        hasPassword:!!config?.hasPassword&&remember.checked};
      const supplied=password.value;
      const disable=flag=>{running=flag;[test,save,open,...form.elements].forEach(x=>x.disabled=flag)};
      disable(true);feedback.classList.remove('warn');
      feedback.textContent=t('Checking…','Проверка…');
      try{
        if(action==='test'){
          const result=await rpc('test',{config:cfg,password:supplied});
          feedback.textContent=t('Connection succeeded','Соединение установлено')+' · '+(engine==='mongo'?'MongoDB ':'Redis ')+result.version;
          return;
        }
        const {connections}=await rpc('save_connection',{config:cfg,password:remember.checked?supplied:'',forgetPassword:!remember.checked});
        state.connections=connections;
        if(wasActive)await disconnect();
        sidebar();
        if(!box.isConnected)return;
        if(action==='connect'){
          await connect(connections.find(x=>x.id===id),supplied);
        }
        if(box.isConnected)close();
      }catch(err){
        feedback.classList.add('warn');feedback.textContent=message(err);
      }finally{disable(false)}
    }
    modal(title,box,[test,grow(),save,open]);
  }
  async function connect(config,password=''){
    const result=await rpc('connect',{config,password});
    reset();
    collapsed.clear();pages={};
    dismissNavigator();
    const isRedis=config.engine==='redis';
    Object.assign(state,{config,version:result.version,databases:result.databases||[],collections:[],views:[],
      collection:'',database:config.database||'',mode:isRedis?'keys':'documents'});
    render();
    if(isRedis)return;
    const target=state.database||state.databases.find(v=>!['admin','local','config'].includes(v));
    if(target)await chooseDatabase(target);
  }
  async function disconnect(){
    await rpc('disconnect');offline();
  }
  async function chooseDatabase(name,collection=undefined){
    const response=await rpc('collections',{database:name});
    const names=response.collections||[],views=response.views||[];
    const wanted=collection??(state.database===name?state.collection:'');
    const first=names.includes(wanted)||views.includes(wanted)?wanted:names[0]||views[0]||'';
    if(state.database!==name){pages.collections=0;pages.views=0}
    state.database=name; state.collections=names; state.views=views;
    if(collection!==undefined||first!==state.collection||pages.databases==null){
      window.NexusNavigation.reveal({...state,collection:first},collapsed,pages);
    }
    selectCollection(first);
  }
  function selectCollection(name){
    reset(true);dismissNavigator();state.collection=name;state.mode='documents';render();
  }
  async function refresh(){
    if(!state.config)return;
    if(state.config.engine==='redis'){window.NexusRedis.reset();render();return}
    const result=await rpc('databases');state.databases=result.databases;
    if(state.database)await chooseDatabase(state.database);
    else sidebar();
  }
  function createCollection(db=state.database){
    const database=field('database',db||''),collection=field('collection','');
    const submit=button(t('Review','Проверить'),'check',async()=>{
      const args={database:database.value.trim(),collection:collection.value.trim()};
      if(!args.database||!args.collection)return;
      if(await review('create_collection',args)){
        state.databases=(await rpc('databases')).databases;
        await chooseDatabase(args.database,args.collection);
      }
    },'primary');
    modal(t('New Collection','Новая коллекция'),node('div','fields',
      labeled(t('Database','База данных'),database),labeled(t('Collection','Коллекция'),collection)),[cancelButton(),submit]);
  }
  const linkLabel=()=>t('Link to Mission','Связать с задачей Mission');
  function attach(reference){
    if(!reference)return notice(t('This link is no longer available.','Ссылка больше недоступна.'),true);
    close();
    window.jdeLinks.send('mission','attach',reference);
  }
  function linkQuery(entry){
    if(!state.saved.includes(entry))return attach(null);
    if(window.NexusNavigation.prepareQueries(state.saved))persist();
    attach(window.NexusNavigation.queryLink(entry));
  }
  function queryRevision(entry){
    return new Date(entry.at).toLocaleString(document.documentElement.lang||'en');
  }
  function receiveLink({source,type,data}){
    if(dialog.open||inflight.size)return notice(t('Finish the current operation and open the link again.',
      'Завершите текущую операцию и откройте ссылку ещё раз.'),true);
    if(source==='buran'&&type==='connection'){
      const draft=window.NexusNavigation.containerDraft(data);
      if(!draft)return error('invalid_connection');
      wizard(draft);
    }else if(source==='mission'&&type==='resource'){
      if(data?.type==='connection'){
        const cfg=state.connections.find(x=>x.id===data.id);
        if(cfg)return manage(cfg);
      }else if(data?.type==='query'){
        const entry=window.NexusNavigation.resolveQuery(state.saved,data.id);
        if(entry){
          const preview=node('div','nx-diff',node('div','',node('p','',entry.database+' / '+entry.collection),
            node('p','muted',t('Last saved','Последнее сохранение')+' · '+queryRevision(entry)),node('pre','',entry.code)));
          const actions=[button(t('Close','Закрыть'),'',close)];
          if(state.config?.engine==='mongo'&&state.database===entry.database&&state.collection===entry.collection&&
            !window.NexusQuery.hasDraft()){
            actions.push(button(t('Open in Console','Открыть в консоли'),'code',()=>{close();return savedQuery(entry)()},'primary'));
          }
          return modal(entry.name,preview,actions);
        }
        const actions=[button(t('Close','Закрыть'),'',close)];
        if(state.saved.length)actions.push(button(t('Choose a Saved Query','Выбрать сохранённый запрос'),'bookmark',
          ()=>queryList('saved',true),'primary'));
        return modal(t('Query Unavailable','Запрос недоступен'),
          node('p','',t('This query was removed or its old link is ambiguous. To attach another query, choose it and select a task in Mission.',
            'Запрос удалён или старая ссылка неоднозначна. Чтобы привязать другой запрос, выберите его и укажите задачу в Mission.')),actions);
      }
      notice(t('This item is no longer saved in Hubble.','Этот ресурс больше не сохранён в Hubble.'),true);
    }
  }
  function settingsMenu(){
    const items=node('div','nx-menu');
    const add=(name,glyph,act)=>items.append(button(name,glyph,()=>{close();return act()}));
    add(t('New Connection','Новое подключение'),'add',()=>wizard());
    if(state.config){
      const cfg=state.config;
      add(t('Edit Connection','Настройки подключения'),'settings',()=>wizard(cfg));
      if(window.jdeLinks)add(linkLabel(),'pin',()=>attach(window.NexusNavigation.connectionLink(cfg)));
      if(cfg.engine==='mongo'&&!cfg.readOnly){
        add(t('New Collection','Новая коллекция'),'collection',()=>createCollection());
        if(state.collection&&!state.views.includes(state.collection)){
          add(t('Drop Collection','Удалить коллекцию'),'trash',async()=>{
            if(await review('drop_collection',{})) await refresh();
          });
        }
      }
      add(t('Disconnect','Отключиться'),'debug-disconnect',disconnect);
    }
    modal(t('Connection Actions','Действия с подключением'),items);
  }
  function manage(config){
    const active=config.id===state.config?.id;
    const remove=button(t('Remove','Убрать'),'trash',()=>{
      const removeButton=button(t('Remove Connection','Убрать подключение'),'trash',async()=>{
        if(active)await disconnect();
        state.connections=(await rpc('remove_connection',{id:config.id})).connections;
        close();render();
      },'danger');
      modal(t('Remove Connection?','Убрать подключение?'),
        node('p','',config.name+' · '+t('Only this profile and its saved password will be removed. The database is unchanged.',
          'Будут удалены только настройки подключения и сохранённый пароль. База сохранится.')),[cancelButton(),removeButton]);
    },'danger');
    modal(config.name,node('div','nx-menu',
      button(t('Edit Connection','Настройки подключения'),'settings',()=>wizard(config)),
      window.jdeLinks?button(linkLabel(),'pin',()=>attach(window.NexusNavigation.connectionLink(config))):null,
      button(active?t('Disconnect','Отключиться'):t('Connect','Подключиться'),active?'debug-disconnect':'plug',()=>{close();return active?disconnect():tryConnect(config)}),
      remove));
  }
  async function tryConnect(config){
    try{await connect(config)}
    catch(err){wizard(config);const feedback=dialog.querySelector('.form-message');if(feedback){feedback.classList.add('warn');feedback.textContent=message(err)}}
  }
  function savedQuery(entry){
    return async()=>{
      if(!state.config||state.config.engine!=='mongo'){notice(t('Connect to MongoDB first.','Подключитесь к MongoDB.'),true);return}
      if(entry.database!==state.database)await chooseDatabase(entry.database,entry.collection);
      if(entry.collection!==state.collection){
        if(!state.collections.includes(entry.collection)&&!state.views.includes(entry.collection))throw new Error('collection_not_found');
        reset(true);state.collection=entry.collection;
      }
      window.NexusNavigation.reveal(state,collapsed,pages);
      window.NexusQuery.open(entry);
      switchMode('console');
    };
  }
  function queryList(key,relink=false){
    const history=key==='history', all=state[key];
    const items=node('div','nx-menu');
    const paint=()=>{
      items.replaceChildren();
      all.forEach((v,i)=>{
        const title=v.name||v.code.slice(0,55);
        if(relink){
          items.append(button(title+' · '+v.database+' / '+v.collection+' · '+queryRevision(v),'pin',()=>linkQuery(v)));
          return;
        }
        const load=button(title,history?'history':'bookmark',()=>{close();return savedQuery(v)()});
        load.title=v.database+' · '+v.collection+'\n'+v.code.slice(0,340);
        const link=window.jdeLinks&&!history?tool(linkLabel(),'pin',()=>linkQuery(v)):null;
        items.append(node('div','row',load,grow(),link,tool(t('Remove','Удалить'),'trash',()=>{
          if(!history)window.NexusNavigation.prepareQueries(all);
          all.splice(i,1);persist();paint();
        })));
      });
      if(!all.length)items.append(node('p','',t('No queries here yet.','Здесь пока нет запросов.')));
    };
    paint();modal(relink?linkLabel():history?t('Query History','История запросов'):t('Saved Queries','Мои запросы'),items,[cancelButton()]);
  }

  const collapsed=new Set();
  let nativeNavigator=false,revision=0,rows=[],pages={};
  const actions={
    redraw:sidebar,select:selectCollection,connect:cfg=>tryConnect(cfg),manage,mode:switchMode,
    database:db=>chooseDatabase(db),create:()=>createCollection(),saved:()=>queryList('saved'),query:savedQuery
  };
  const tools=new Map([
    ['add',()=>wizard()],['refresh',refresh],['settings',settingsMenu],
    ['history',()=>queryList('history')],['disconnect',disconnect]
  ]);
  function navigate(data){
    if(!nativeNavigator||dialog.open||data.revision!==revision)return;
    const row=Number.isInteger(data.row)?rows[data.row]:null;
    const run=row?(data.menu?row.menu:row.run):tools.get(data.tool);
    if(run)Promise.resolve().then(run).catch(error);
  }
  function treeRow(label,glyph,action,level=0,expanded,selected=false){
    const row=button(label,'',action,'nx-tree'+(selected?' picked':''));
    row.style.setProperty('--level',level);row.dataset.level=level;
    const arrow=expanded==null?node('i','stub'):icon(expanded?'chevron-down':'chevron-right',13);
    row.replaceChildren(arrow,icon(glyph,level?16:19),node('span','nx-caption',label));
    if(expanded!=null)row.setAttribute('aria-expanded',String(expanded));
    return row;
  }
  function sidebar(){
    rows=window.NexusNavigation.build(state,collapsed,pages,actions,t);
    nav.hidden=nativeNavigator;
    if(nativeNavigator){
      host.postMessage(window.NexusNavigation.snapshot(rows,state,++revision));
      return;
    }
    // Hosts predating the native navigator still render the same tree in the page.
    const oldScroll=nav.querySelector('.nx-scroll')?.scrollTop||0;
    const top=node('div','nx-switch',button(t('Files','Файлы'),'folder',()=>host.postMessage({action:'nexus_show_files'})),
      node('span','row',icon('hubble',18),'Hubble'));
    const heading=node('div','row nx-heading',node('h2','',t('Connections','Подключения')),grow(),
      tool(t('New Connection','Новое подключение'),'add',()=>wizard()),
      state.config?tool(t('Refresh','Обновить'),'refresh',refresh):null,tool(t('More','Ещё'),'ellipsis',settingsMenu));
    const tree=node('div','nx-scroll',heading);
    const active=state.config;
    const glyphs={views:'eye',view:'eye',collections:'folder-opened',create:'add',more:'chevron-down',previous:'chevron-right'};
    let branch;
    for(const {kind,label,level,run,menu,expanded,live,count,selected} of rows){
      if(kind==='saved'){
        if(!state.connections.length)tree.append(node('p','muted',t('No connections yet','Пока нет подключений')));
        const list=button(label,expanded?'chevron-down':'chevron-right',run);
        tree.append(node('div','nx-saved',node('div','row',list,grow(),tool(t('Manage Queries','Управление запросами'),'ellipsis',menu))));
        continue;
      }
      const row=treeRow(label,glyphs[kind]||kind,run,level,expanded,selected);
      if(count!=null)row.append(grow(),node('small','',String(count)));
      if(menu){
        tree.append(node('div','row nx-server',row,live?node('i','live-dot'):null,
          tool(t('Connection Settings','Настройки подключения')+' · '+label,'ellipsis',menu)));
      }else if(level===3){
        if(tree.lastElementChild!==branch){branch=node('div','nx-branch');tree.append(branch)}
        branch.append(row);
      }else tree.append(row);
    }
    const foot=node('div','nx-foot');
    if(active?.engine!=='redis')foot.append(button(t('Query History','История запросов'),'history',()=>queryList('history')));
    if(active){
      foot.append(node('div','row',node('i','live-dot'),node('span','nx-caption',(active.engine==='mongo'?'MongoDB ':'Redis ')+state.version),grow(),
        active.readOnly?icon('lock'):null,tool(t('Disconnect','Отключиться'),'debug-disconnect',disconnect)));
    }
    nav.replaceChildren(top,tree,foot);tree.scrollTop=oldScroll;
  }
  function switchMode(mode){
    dismissNavigator();
    if(!byId('notice').classList.contains('failed'))byId('notice').hidden=true;
    state.mode=mode;render();
  }
  function render(){
    sidebar();
    const isRedis=state.config?.engine==='redis';
    const items=isRedis?[['keys','key',t('Keys','Ключи')],['redis_stats','pulse',t('Monitoring','Мониторинг')]]:[
      ['documents','table',t('Documents','Документы')],['console','terminal',t('Console','Консоль')],
      ['builder','type-hierarchy',t('Aggregations','Агрегации')],['indexes','list-flat',t('Indexes','Индексы')],
      ['schema','symbol-structure',t('Schema','Схема')],['stats','pulse',t('Monitoring','Мониторинг')]];
    modes.replaceChildren();
    if(!nativeNavigator)modes.append(tool(t('Navigator','Навигатор'),'layout-sidebar-left',()=>byId('nexus').classList.toggle('nav-hidden')));
    if(state.config&&(isRedis||state.collection)){
      for(const [id,glyph,label] of items){
        const b=button(label,glyph,()=>{if(state.mode!==id)switchMode(id)},state.mode===id?'picked':'');
        b.setAttribute('aria-pressed',String(state.mode===id));b.dataset.mode=id;modes.append(b);
      }
    }
    if(state.config){
      const path=node('div','nx-path row',icon(state.config.engine,19),node('span','nx-caption',state.config.name),
        icon('chevron-right',12),node('span','nx-caption',isRedis?'DB '+state.database:state.database));
      if(state.collection)path.append(icon('chevron-right',12),icon('collection',15),node('b','nx-caption',state.collection));
      path.title=[state.config.name,state.database,state.collection].filter(Boolean).join(' / ');
      modes.append(grow(),path);
    }
    modes.hidden=!modes.childElementCount;
    const root=node('div','nx-view');canvas.replaceChildren(root);
    if(!state.config||(!isRedis&&!state.collection)){
      const disconnected=!state.config;
      const title=disconnected?t('Connect to a database','Подключитесь к базе данных'):t('Select a collection','Выберите коллекцию');
      const detail=disconnected?t('Explore MongoDB documents and Redis keys in this workspace.','Исследуйте документы MongoDB и ключи Redis прямо в JDE.'):
        t('Choose a collection in the navigator.','Выберите коллекцию в навигаторе.');
      const action=disconnected?button(t('New Connection','Новое подключение'),'add',()=>wizard(),'primary'):
        state.config.readOnly?button(t('Refresh','Обновить'),'refresh',refresh):button(t('New Collection','Новая коллекция'),'add',()=>createCollection(),'primary');
      root.append(node('div','nx-empty',icon('hubble',64),node('h1','',title),node('p','',detail),action));
      return;
    }
    const view=isRedis?window.NexusRedis:['console','builder'].includes(state.mode)?window.NexusQuery:window.NexusDocuments;
    view.mount(root,api);
  }
  window.addEventListener('message',({data})=>{
    if(data?.kind==='state'){
      nativeNavigator=data.nexusNavigator===1;
      ru=String(data.locale).toLowerCase().startsWith('ru');document.documentElement.lang=ru?'ru':'en';
      state.connections=data.state.connections||[];state.saved=data.state.saved||[];state.history=data.state.history||[];
      render();
      if(window.jdeLinks&&!linksReady){
        linksReady=true;
        window.jdeLinks.bind(host,receiveLink, 1);
      }
    }else if(data?.kind==='nexus_navigation')navigate(data);
    else if(data?.kind==='progress')progress(data.active);
    else if(data?.kind==='notice'&&typeof data.body==='string')notice(data.body);
    else if(data?.kind==='error')error(data.error);
    else if(data?.kind==='response'){
      const pending=inflight.get(data.id);if(!pending)return;
      clearTimeout(pending.timer);inflight.delete(data.id);
      if(!data.ok)pending.reject(new Error(data.error));
      else if(typeof data.result==='string'){
        try{pending.resolve(JSON.parse(data.result))}catch{pending.reject(new Error('invalid_request'))}
      }else pending.resolve(data.result);
    }
  });
  document.addEventListener('keydown',e=>{
    if(e.key==='Escape'&&!dialog.open&&!byId('progress').hidden)cancel();
  });
  host.postMessage({action:'ready'});
})();
