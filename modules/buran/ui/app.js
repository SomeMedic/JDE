// One workbench navigator. This webview only draws the editor surface.
(() => {
  'use strict';
  const host=acquireVsCodeApi(), M=BuranModel;
  const $=id=>document.getElementById(id), view=$('view'), tabs=$('tabs');
  const empty=()=>({containers:[],projects:[],images:[],volumes:[],networks:[],files:[]});
  const state={...empty(),engine:'jde-buran'};
  let ru=false,native=false,ready=false,connected=false,busy=false,offline='',tools={},prefs={};
  let mode='overview',project='',selected='',pane='logs',query='',statusFilter='',network='',zoom=1;
  let revision=0,destinations=[],lastNav='',counter=0,toastTimer;
  let stats=new Map(),events=[],generation=0,dispose=()=>{},updateMetrics=()=>{},updateEvents=()=>{};
  let operation=null,queued=0,tail=Promise.resolve(),refreshing=false,probe=false;
  const folded=new Set(),collapsed=new Set(),pending=new Map();
  const t=(en,rus)=>ru?rus:en;
  const services=()=>state.containers.filter(c=>!project||c.project===project);
  const current=()=>state.containers.find(c=>c.id===selected);
  const running=c=>c.state==='running';
  const managed=()=>state.engine==='jde-buran';
  const name=c=>c.service||c.name;
  const number=(value,digits=1)=>value.toLocaleString(ru?'ru':'en',{maximumFractionDigits:digits});
  function size(n){
    if(n==null)return '—';
    const i=Math.max(0,Math.min(4,Math.floor(Math.log2(n||1)/10)));
    return number(n/1024**i)+' '+(ru?['Б','КБ','МБ','ГБ','ТБ']:['B','KB','MB','GB','TB'])[i];
  }
  function el(tag,cls,...children){
    const node=document.createElement(tag);
    if(cls)node.className=cls;
    node.append(...children.filter(v=>v!=null&&v!==false));
    return node;
  }
  function svg(tag,props){
    const s=document.createElementNS('http://www.w3.org/2000/svg',tag);
    for(const [k,v] of Object.entries(props))s.setAttribute(k,v);
    return s;
  }
  function icon(key){
    const s=svg('svg',{class:'icon',width:18,height:18,'aria-hidden':'true'});
    s.append(svg('use',{href:'#pi-'+key}));
    return s;
  }
  function button(key,label,title,fn,cls=''){
    const b=el('button',cls,key?icon(key):null,label||null);
    b.type='button';
    if(title){b.title=title;b.setAttribute('aria-label',title);}
    b.onclick=e=>{Promise.resolve().then(()=>fn(e)).catch(fail);};
    return b;
  }
  const tool=(key,title,fn,cls='')=>button(key,'',title,fn,'tool '+cls);
  const action=(key,label,fn,cls='')=>button(key,label,label,fn,cls);
  const heading=(title,...children)=>el('div','bar heading',el('h1','',title),...children);
  const spacer=()=>el('span','spacer');
  const muted=text=>el('span','dim',text);
  const badge=v=>el('span','badge',String(v));
  function toast(text){
    const out=$('notice');out.textContent=text;out.hidden=false;
    clearTimeout(toastTimer);toastTimer=setTimeout(()=>out.hidden=true,6000);
  }
  function explain(e){
    const code=String(e?.message||e);
    const errors={
      unknown_engine:t('Choose a supported local Docker engine.','Выберите локальный движок Docker.'),
      engine_unavailable:t('The engine is not responding.','Движок не отвечает.'),
      invalid_path:t('Choose a file inside the trusted project.','Выберите файл внутри доверенного проекта.'),
      invalid_request:t('Check the names, paths and arguments.','Проверьте имена, пути и параметры.'),
      cancelled:t('Request cancelled. Check the engine for any changes.','Запрос отменён. Проверьте состояние движка.'),
      limit_exceeded:t('The result exceeds the size limit.','Результат превышает допустимый размер.'),
      unsafe_compose:t('Review the Compose file. Use project paths and unprivileged services.','Проверьте Compose. Используйте пути внутри проекта и сервисы без привилегий.'),
      project_not_shared:t('Restart the Buran VM and allow access to this project to use bind mounts.','Перезапустите виртуальную машину Buran и разрешите доступ к этому проекту для подключения его файлов.'),
      shell_failed:t('Could not start this shell. Check that the container is running and try /bin/sh.','Не удалось открыть терминал. Проверьте, что контейнер запущен, и попробуйте /bin/sh.'),
      shell_missing:t('Session closed. Connect again to start a new shell.','Сеанс завершён. Подключитесь заново, чтобы открыть терминал.'),
      timeout:t('The operation timed out. Refresh the engine status.','Время ожидания истекло. Обновите состояние движка.'),
      config_unavailable:t('Cannot open the managed Docker configuration.','Не удалось открыть настройки Docker для Buran.'),
      missing_colima:t('Install Colima to start the local VM.','Для запуска локальной машины установите Colima.'),
      missing_docker:t('Install the Docker CLI.','Установите Docker CLI.'),
      operation_in_progress:t('Wait for the current operation.','Дождитесь завершения текущей операции.'),
      confirmation_required:t('Confirm the operation.','Подтвердите действие.'),
      terminal_unavailable:t('Could not open this shell. Try /bin/sh.','Не удалось открыть оболочку. Попробуйте /bin/sh.')
    };
    return Object.hasOwn(errors,code)?errors[code]:code;
  }
  function fail(error){toast(explain(error));}
  function sheet(title,content,buttons=[],cls=''){
    const dlg=el('dialog','sheet '+cls);
    const dismiss=tool('x',t('Close','Закрыть'),()=>dlg.close());
    dlg.append(el('div','bar',el('h2','',title),spacer(),dismiss),content);
    if(buttons.length)dlg.append(el('div','bar foot',spacer(),...buttons));
    dlg.setAttribute('aria-label',title);
    dlg.addEventListener('close',()=>dlg.remove());
    document.body.append(dlg);dlg.showModal();
    return dlg;
  }
  function confirm(title,detail,label,danger=false){
    return new Promise(resolve=>{
      const cancel=action('',t('Cancel','Отмена'),()=>dlg.close());
      const dlg=sheet(title,el('p','copy',detail),[cancel,action('',label,()=>dlg.close('yes'),danger?'danger':'primary')]);
      cancel.focus();
      dlg.onclose=()=>resolve(dlg.returnValue==='yes');
    });
  }
  function options(title,choices){
    const body=el('div','choices');
    const dlg=sheet(title,body,[],'compact');
    for(const [key,label,fn,style] of choices)body.append(action(key,label,()=>{dlg.close();return fn();},style||''));
  }
  function select(label,items,value,fn){
    const field=el('select','');
    field.setAttribute('aria-label',label);field.title=label;
    for(const [v,name] of items)field.append(new Option(name,v));
    field.value=value;
    field.onchange=()=>fn(field.value);
    return field;
  }
  function search(label,value,fn){
    const field=el('input','');field.placeholder=label;field.type='search';field.value=value;
    field.setAttribute('aria-label',label);field.oninput=()=>fn(field.value);
    return el('label','search',icon('search'),field);
  }
  function post(operation,args,id){
    return new Promise((resolve,reject)=>{
      pending.set(id,{resolve,reject});
      host.postMessage({action:'buran',operation,id,args});
    });
  }
  // Foreground operations are never retried. Terminal reads and writes do not
  // wait behind Docker CLI work. Background refreshes skip occupied slots.
  function call(op,args={}){
    const id='b'+(++counter),payload={engine:state.engine,...args};
    if(op.startsWith('shell_')||op==='preferences')return post(op,payload,id);
    if(queued>=16)return Promise.reject(Error('operation_in_progress'));
    queued++;
    const result=tail.then(async()=>{
      if(payload.engine!==state.engine)throw Error('cancelled');
      operation={id,op};
      const timer=setTimeout(()=>{
        const parent=document.querySelector('dialog[open] .br-foot')||tabs;
        const stop=action('x',t('Cancel Request','Отменить запрос'),()=>{
          host.postMessage({action:'cancel',id});stop.disabled=true;
        },'cancel-job');
        parent.append(stop);
        operation.stop=stop;
      },2600);
      try{return await post(op,payload,id);}
      finally{clearTimeout(timer);operation.stop?.remove();operation=null;}
    }).finally(()=>queued--);
    tail=result.catch(()=>{});
    return result;
  }
  async function act(op,args={}){
    if(busy)throw Error('operation_in_progress');
    busy=true;view.setAttribute('aria-busy','true');
    try{
      let result;
      const engine=state.engine;
      try{result=await call(op,args);}
      catch(e){
        // The broker has only resolved the model at this point. Require an
        // explicit choice before starting a service on a non-loopback address.
        if(e.message!=='compose_external_ports'||!['compose_up','compose_start','compose_restart'].includes(op))throw e;
        const proceed=await confirm(t('Allow Network Access?','Разрешить доступ по сети?'),
          engine+'  ·  '+args.file+'\n'+t('This project publishes ports beyond localhost. Other devices may be able to reach its services. To keep them local, bind ports to 127.0.0.1 in Compose.',
          'В проекте есть порты без ограничения на localhost. Сервисы могут стать доступны другим устройствам. Для локального доступа укажите 127.0.0.1 в Compose.'),
          t('Allow and Continue','Разрешить и продолжить'),true);
        if(!proceed||engine!==state.engine)throw Error('cancelled');
        result=await call(op,{...args,allowPublished:true});
      }
      await refresh(true);
      return result;
    }finally{busy=false;view.setAttribute('aria-busy','false');}
  }
  const B={el,button,icon,call,act,state,t,toast,explain,confirm};
  const resources=window.BuranResources(B);
  const resourceModes=['images','networks','volumes','compose'];
  const links=window.jdeLinks;
  const remote=links&&BuranLinks.remoteSession((...args)=>links.send(...args),paintRemote);
  function navigator(){
    if(remote?.state)return;
    const {rows,destinations:targets}=M.navigation(state,mode,project,selected,folded,t);
    publishRows(rows,targets,connected?state.engine:null);
  }
  function publishRows(rows,targets,liveHost){
    destinations=targets;
    const snapshot={rows,liveHost};
    if(remote?.state)snapshot.remoteDocker=true;
    const key=JSON.stringify([snapshot,targets]);
    if(!native||key===lastNav)return;
    lastNav=key;
    host.postMessage({action:'buran_navigator',revision:++revision,...snapshot});
  }
  function go(dest){
    if(!dest||busy||document.querySelector('dialog[open]'))return;
    if(dest.mode){
      if(!connected)return contexts();
      project='';selected='';mode=dest.mode;
    }else if(dest.project){
      if(project===dest.project){
        if(folded.has(project))folded.delete(project);else folded.add(project);
      }else folded.delete(dest.project);
      project=dest.project;mode='overview';selected='';
    }else if(dest.id){
      const c=state.containers.find(v=>v.id===dest.id);
      if(!c)return;
      project=c.project;mode=mode==='map'?'map':'containers';selected=c.id;pane='logs';
    }
    network='';zoom=1;query='';statusFilter='';render();
  }
  function navigate(msg){
    if(msg.revision!==revision||document.querySelector('dialog[open]'))return;
    if(remote?.state){
      if(msg.tool==='context')return leaveRemote();
      if(msg.tool)return msg.tool==='refresh'?remote.request('list'):
        toast(t('Open local Docker to manage Compose projects.','Управление Compose доступно в локальном Docker.'));
      const target=destinations[msg.row];
      if(target?.id)return remote.request('logs',remote.state.containers.find(c=>c.id===target.id));
      return remote.request('list');
    }
    if(msg.tool==='context')return contexts();
    if(msg.tool==='settings')return settings();
    if(msg.tool==='refresh')return refresh(true);
    if(msg.tool==='add')return connected?resources.compose(state.files[0]):contexts();
    go(destinations[msg.row]);
  }
  async function contexts(){
    if(busy||queued>2)throw Error('operation_in_progress');
    const found=await call('engines');
    options(t('Docker Engine','Движок Docker'),found.engines.map(entry=>[
      entry.id===state.engine?'check':'server',entry.id+'   ·   '+(entry.available?t('Socket found','Сокет найден'):t('Offline','Выключен')),
      async()=>{
        if(busy)throw Error('operation_in_progress');
        if(state.engine!==entry.id){
          prefs=await call('preferences',{...prefs,engine:entry.id});
          dispose();dispose=()=>{};
          Object.assign(state,empty(),{engine:entry.id});
          connected=false;selected='';project='';network='';events=[];stats.clear();mode='overview';folded.clear();
          offline='';render();
        }
        await refresh(true);
      },entry.id===state.engine?'active':'']));
  }
  async function settings(){
    const scope=state.engine;
    const fields=el('div','settings');
    fields.append(el('b','',scope));
    const inputs={};
    function field(key,title,min,max){
      const input=el('input','');input.type='number';input.min=min;input.max=max;input.value=prefs[key];input.required=true;
      inputs[key]=input;fields.append(el('label','bar',title,spacer(),input));
    }
    field('refresh',t('Refresh interval, s','Интервал обновления, с'),3,60);
    if(managed()){
      fields.append(el('h3','',t('Local Virtual Machine','Локальная виртуальная машина')));
      field('cpu',t('CPU cores','Ядра ЦП'),1,16);field('memory',t('Memory, GiB','Память, ГиБ'),1,64);field('disk',t('Disk, GiB','Диск, ГиБ'),8,512);
      fields.append(muted(t('Changes apply on the next VM start. A disk can only grow.','Изменения применятся при следующем запуске. Диск можно только увеличить.')));
    }
    const save=async()=>{
      const values={engine:scope};
      for(const [key,input] of Object.entries(inputs)){
        if(!input.reportValidity())return false;
        values[key]=Number(input.value);
      }
      prefs=await call('preferences',{...prefs,...values});
      dlg.close();return true;
    };
    const buttons=[action('check',t('Save','Сохранить'),save,'primary')];
    if(managed())buttons.unshift(action('power',connected?t('Stop VM','Выключить ВМ'):t('Start VM','Запустить ВМ'),async()=>{
      if(await save())await machine(!connected);
    }));
    const dlg=sheet(t('Buran Settings','Настройки Buran'),fields,buttons);
  }
  async function machine(start){
    if(!managed()||busy)return;
    const share=el('input','');share.type='checkbox';
    const copy=start?t('Start the isolated Colima profile jde-buran? The first launch downloads Linux.','Запустить отдельный профиль Colima jde-buran? При первом запуске загрузится Linux.'):
      t('All containers on jde-buran will stop. Their volumes will be kept.','Все контейнеры на jde-buran остановятся. Тома сохранятся.');
    const body=el('div','settings',el('p','copy',copy));
    if(start)body.append(muted(prefs.cpu+' CPU   ·   '+prefs.memory+' GiB RAM   ·   '+prefs.disk+' GiB'),
      el('label','bar',share,t('Allow read and write access to this project','Разрешить чтение и запись в проекте')+'  ·  '+(tools.project||'')));
    const dlg=sheet(start?t('Start Engine','Запуск движка'):t('Stop Engine','Остановка движка'),body,[
      action('',t('Cancel','Отмена'),()=>dlg.close()),action('power',start?t('Start','Запустить'):t('Stop','Остановить'),async()=>{
        dlg.close();
        try{await act(start?'vm_start':'vm_stop',start?{cpu:prefs.cpu,memory:prefs.memory,disk:prefs.disk,share:share.checked,confirmed:true}:{confirmed:true});}
        catch(e){sheet(t('Virtual Machine','Виртуальная машина'),el('p','copy',explain(e)));}
      },start?'primary':'danger')]);
  }
  function enginePage(){
    const panel=el('div','welcome',el('div','hero-art'),$('mark').content.cloneNode(true),el('h1','','Buran'));
    if(!offline){panel.append(muted(t('Checking Docker Engine…','Проверка Docker Engine…')));return panel;}
    panel.append(el('h2','',state.engine),el('p','copy',offline));
    const controls=el('div','bar');
    if(managed()&&tools.colima&&tools.docker)controls.append(action('power',t('Start Engine','Запустить движок'),()=>machine(true),'primary'));
    else if(!tools.docker||managed()&&!tools.colima)panel.append(muted(t('Install the tools in Terminal, then refresh.','Установите инструменты в терминале и обновите список.')),el('code','','brew install colima docker docker-compose docker-buildx'));
    controls.append(action('server',t('Choose Engine','Выбрать движок'),contexts),tool('refresh',t('Refresh','Обновить'),()=>refresh(true)));
    panel.append(controls);return panel;
  }
  async function refresh(force=false){
    if(remote?.state)return;
    if(refreshing){if(force)await probe;else return;}
    if(!force&&(busy||queued||document.hidden||document.querySelector('dialog[open]')))return;
    const scope=state.engine;
    refreshing=true;
    probe=(async()=>{
      let next;
      try{
        if(force||!connected)tools=await call('engines');
        next=await call('snapshot');
      }catch(e){
        if(scope!==state.engine)return;
        const reason=explain(e);
        if(connected||offline!==reason){
          offline=reason;connected=false;
          Object.assign(state,empty());stats.clear();events=[];selected='';project='';mode='overview';render();
        }
        return;
      }
      if(scope!==state.engine)return;
      // Docker includes continuously changing human-readable ages. Ignore just
      // these fields, otherwise a refresh steals keyboard focus and scroll.
      const stable=v=>JSON.stringify(v,(k,x)=>['CreatedSince','RunningFor','LastUsedSince'].includes(k)?undefined:x);
      const changed=!connected||Object.keys(next).some(k=>stable(next[k])!==stable(state[k]));
      const previous=current(),previousProject=project;
      connected=true;offline='';
      Object.assign(state,next);
      if(selected&&!current())selected='';
      if(project&&!state.containers.some(c=>c.project===project)&&!state.projects.some(p=>p.Name===project))project='';
      if(force||changed){
        if(resourceModes.includes(mode)){navigator();resources.render(mode,view);}
        else if((mode==='containers'||mode==='map')&&$('desk')){
          navigator();
          if(previousProject!==project)navigationBar();
          if(mode==='map')networkOptions($('network-filter'));
          paintDesk();
          const c=current();
          if(!c||previous?.state!==c.state||previous?.started!==c.started||
             (pane!=='terminal'&&(previous?.name!==c.name||pane==='inspect'&&stable(previous)!==stable(c))))renderPane();
        }else render();
      }
      if(next.composeError&&force)toast(t('Compose is unavailable.','Compose недоступен.')+' '+next.composeError);
    })().finally(()=>{refreshing=false;});
    await probe;
  }
  async function sample(){
    if(remote?.state||document.hidden||busy||queued||refreshing||!connected||document.querySelector('dialog[open]'))return;
    const scope=state.engine;
    try{
      if(mode==='overview'){
        const data=await call('events');
        if(scope!==state.engine)return;
        events=data;updateEvents();
      }
      if(!queued&&!busy&&['overview','containers','map'].includes(mode)&&state.containers.some(running)){
        const data=await call('stats');
        if(scope!==state.engine)return;
        stats=M.series(stats,data,performance.now());updateMetrics();
      }
    }catch(e){if(scope===state.engine)fail(e);}
  }

  function status(c){
    const messages={running:t('Running','Работает'),paused:t('Paused','На паузе'),created:t('Created','Создан'),
      exited:t('Stopped','Остановлен'),restarting:t('Restarting','Перезапуск'),dead:t('Failed','Ошибка'),
      removing:t('Removing','Удаляется'),unhealthy:t('Unhealthy','Сбой проверки'),starting:t('Starting','Запускается')};
    const code=running(c)&&['starting','unhealthy'].includes(c.health)?c.health:c.state;
    return el('span','status '+code,el('i','dot'),messages[code]||code);
  }
  function glyph(c){
    const image=c.image.toLowerCase();
    const [symbol,color]=image.includes('redis')?['image','red']:/postgres|maria|mysql|mongo/.test(image)?['volume','blue']:
      /nginx|caddy|web/.test(image)?['network','mint']:/api|rust/.test(image)?['settings','amber']:['cube','violet'];
    return el('span','glyph '+color,icon(symbol));
  }
  function firstEndpoint(items){
    let database,custom;
    for(const c of items)for(const p of c.ports){
      const endpoint=BuranLinks.endpoint(c,p);
      if(!endpoint)continue;
      if(endpoint.url)return {c,p,endpoint};
      if(endpoint.engine){if(links)database??={c,p,endpoint};}
      else custom??={c,p,endpoint};
    }
    return database||custom;
  }
  function portAction(c,p,endpoint,external=false){
    if(!endpoint.url&&!endpoint.engine)
      return ['network',t('Choose Protocol','Выбрать протокол')+' · '+p.host,()=>portOptions(c,p,endpoint)];
    const scope=state.engine;
    const scheme=endpoint.url?.split(':',1)[0];
    async function open(){
      if(remote?.state||scope!==state.engine)return;
      // Re-read port mappings after the click. An old action sheet must not
      // open another service that just claimed the same published port.
      const snapshot=await call('snapshot');
      const match=snapshot.containers.find(item=>item.id===c.id);
      const bound=match?.ports.find(item=>item.host===p.host&&item.target===p.target&&BuranLinks.endpoint(match,item));
      if(scope!==state.engine||!bound||remote?.state){
        toast(t('Port mapping changed. Refresh the service.','Порт изменился. Обновите список сервисов.'));return;
      }
      if(external)return call('open_port',{id:c.id,port:bound.host,scheme});
      if(endpoint.engine)return links.send(...BuranLinks.connection(match,bound.host,endpoint.engine));
      links.send('horizon','open',{url:endpoint.url});
    }
    if(external)return ['external',t('Open in System Browser','Открыть в системном браузере')+' · '+scheme.toUpperCase(),open];
    const title=endpoint.engine?BuranLinks.drivers[endpoint.engine]+' · '+
      (BuranLinks.destination(endpoint.engine)==='hubble'?'Hubble':'Kepler'):
      t('Open in Horizon','Открыть в Horizon')+' · '+scheme.toUpperCase();
    return [endpoint.engine?'volume':'network',title+' · '+p.host,open];
  }
  function portOptions(c,p,endpoint){
    const title=c.name+' · '+p.host,choices=[];
    function web(e){return links?[portAction(c,p,e),portAction(c,p,e,true)]:[portAction(c,p,e,true)];}
    function protocols(){
      return ['https','http'].flatMap(scheme=>web({url:BuranLinks.webUrl(p.host,scheme)}));
    }
    if(endpoint.engine)choices.push(portAction(c,p,endpoint));
    else if(endpoint.url)choices.push(...web(endpoint));
    else choices.push(...protocols());
    if(links)choices.push(['volume',t('Choose Database Type','Выбрать тип базы данных'),()=>
      options(title,Object.keys(BuranLinks.drivers).map(engine=>portAction(c,p,{engine})))]);
    if(endpoint.engine||endpoint.url)choices.push(['network',t('Other Protocol…','Другой протокол…'),()=>options(title,protocols())]);
    options(title,choices);
  }
  async function openLinkedContainer(data){
    if(remote.state||busy||document.querySelector('dialog[open],.pty'))throw Error('operation_in_progress');
    const scope=state.engine;
    if(data?.type!=='container'||!data.id.startsWith(scope+':')){
      toast(t('Choose the original Docker engine before opening this link.',
        'Сначала выберите исходный движок Docker для этой ссылки.'));return;
    }
    await refresh(true);
    if(remote.state||busy||scope!==state.engine||document.querySelector('dialog[open],.pty'))return;
    const c=state.containers.find(item=>scope+':'+item.id===data.id);
    if(!c){
      toast(t('Container unavailable on','Контейнер недоступен в')+' '+scope);return;
    }
    collapsed.delete(c.project);folded.delete(c.project);
    go({id:c.id});
    view.querySelector('.line.chosen')?.scrollIntoView({block:'nearest'});
  }
  function ports(c){
    if(!c.ports.length)return muted('—');
    const list=el('div','ports');
    for(const p of c.ports){
      const label=p.host+':'+p.target.replace('/tcp','');
      const endpoint=BuranLinks.endpoint(c,p);
      if(endpoint&&(links||!endpoint.engine))
        list.append(button('',label,endpoint.engine?BuranLinks.drivers[endpoint.engine]:endpoint.url||t('Choose Protocol','Выбрать протокол'),
          ()=>portOptions(c,p,endpoint),'port'));
      else list.append(el('code','',label));
    }
    return list;
  }
  function selectContainer(c,tab='logs'){
    if(!c||c.id===selected&&tab===pane&&$('bottom')&&!$('bottom').hidden)return;
    selected=c.id;pane=tab;
    if(mode!=='map'&&mode!=='containers'){mode='containers';render();return;}
    navigator();
    view.querySelectorAll('[data-cid]').forEach(n=>n.classList.toggle('chosen',n.dataset.cid===selected));
    if(mode==='map')paintDesk();
    renderPane();
  }
  const verbs=()=>({start:t('Start','Запустить'),stop:t('Stop','Остановить'),restart:t('Restart','Перезапустить'),
    pause:t('Pause','Приостановить'),unpause:t('Resume','Возобновить'),remove:t('Remove','Удалить'),rename:t('Rename','Переименовать')});
  async function containerAction(c,verb){
    if(busy)return;
    const args={id:c.id},engine=state.engine,label=verbs()[verb];
    if(verb==='remove'){
      if(!await confirm(label+' '+c.name+'?',engine+'\n'+t('Changes to the container filesystem will be lost. Volumes are kept.','Изменения внутри контейнера будут потеряны. Тома сохранятся.'),label,true))return;
      args.confirmed=true;
    }
    if(verb==='rename'){
      const input=el('input','');input.value=c.name;input.maxLength=128;
      const dlg=sheet(label,input,[action('check',label,async()=>{
        if(!/^[A-Za-z0-9][A-Za-z0-9_.-]*$/.test(input.value)||engine!==state.engine){
          input.setCustomValidity(t('Check the container name.','Проверьте имя контейнера.'));input.reportValidity();return;
        }
        dlg.close();await act('container_rename',{...args,name:input.value});
      },'primary')]);
      input.oninput=()=>input.setCustomValidity('');input.select();return;
    }
    if(engine===state.engine)await act('container_'+verb,args);
  }
  function containerTools(c,small=false){
    const tools=el('div','bar tools'), commands=verbs();
    const toggle=c.state==='paused'?'unpause':running(c)?'stop':'start';
    tools.append(tool(toggle==='stop'?'stop':'play',commands[toggle],()=>containerAction(c,toggle)));
    if(!small&&running(c))tools.append(tool('refresh',commands.restart,()=>containerAction(c,'restart')));
    if(running(c))tools.append(tool('terminal',t('Terminal','Терминал'),()=>selectContainer(c,'terminal')));
    const choices=[['logs',t('Logs','Логи'),()=>selectContainer(c)],
      ['info',t('Inspect','Сведения'),()=>selectContainer(c,'inspect')],
      ['chart',t('Statistics','Статистика'),()=>selectContainer(c,'stats')]];
    if(links){
      choices.push(['link',t('Link to Mission Task','Связать с задачей Mission'),
        ()=>links.send('mission','attach',BuranLinks.containerRef(c,state.engine))]);
      for(const p of c.ports){
        const endpoint=BuranLinks.endpoint(c,p);
        if(endpoint)choices.push(portAction(c,p,endpoint));
      }
    }
    if(running(c))choices.push(['pause',commands.pause,()=>containerAction(c,'pause')],['refresh',commands.restart,()=>containerAction(c,'restart')]);
    choices.push(['edit',commands.rename,()=>containerAction(c,'rename')]);
    if(!running(c)&&c.state!=='paused')choices.push(['trash',commands.remove,()=>containerAction(c,'remove'),'red']);
    tools.append(tool('more',t('More Actions','Другие действия'),()=>options(c.name,choices)));
    return tools;
  }
  function projectTools(p,items,primary=false){
    const file=state.projects.find(row=>row.Name===p)?.localFile||items.find(c=>c.file)?.file;
    if(!file)return action('compose','Compose',()=>resources.compose('',p));
    const active=items.some(running),controls=el('div','bar tools');
    for(const verb of active?['stop','restart']:['start']){
      const run=async()=>{
        const scope=state.engine;
        if(await confirm(verbs()[verb]+' · '+p+'?',scope+'   /   '+file+'\n'+items.map(name).join(', '),verbs()[verb])&&scope===state.engine)
          await act('compose_'+verb,{file,projectName:p});
      };
      const key=verb==='stop'?'stop':verb==='restart'?'refresh':'play';
      controls.append(button(key,primary&&verb!=='restart'?verbs()[verb]:'',verbs()[verb],run,primary?'outline':'tool'));
    }
    controls.append(tool('more','Compose',()=>resources.compose(file,p)));
    return controls;
  }
  function chart(values,color,small=false){
    const last=values.slice(-36).filter(v=>Number.isFinite(v));
    const height=small?24:54,width=small?80:320;
    const s=svg('svg',{viewBox:'0 0 '+width+' '+height,class:'plot '+color,preserveAspectRatio:'none','aria-hidden':true});
    if(!last.length)return s;
    const max=Math.max(0.01,...last)*1.1;
    const coords=last.map((v,i)=>[(last.length===1?1:i/(last.length-1))*width,height-4-(height-6)*v/max]);
    if(coords.length===1)coords.unshift([0,coords[0][1]]);
    const points=coords.map(p=>p.join(',')).join(' ');
    const id='line'+(++counter);
    const g=svg('linearGradient',{id,x1:0,x2:0,y1:0,y2:1});
    for(const [offset,alpha] of [[0,0.32],[1,0]])g.append(svg('stop',{offset,'stop-color':'currentColor','stop-opacity':alpha}));
    s.append(g,svg('polygon',{points:'0,'+height+' '+points+' '+width+','+height,fill:'url(#'+id+')'}),
      svg('polyline',{points,stroke:'currentColor','stroke-width':1.9,'stroke-linejoin':'round',fill:'none','vector-effect':'non-scaling-stroke'}));
    return s;
  }
  function metrics(root,items){
    const history=M.totals(items,stats),last=history.at(-1);
    const fields=[
      ['cpu','cpu','mint',t('CPU','ЦП'),last?number(last.cpu)+' %':'—'],
      ['ram','ram','violet',t('Memory','Память'),size(last?.ram)],
      ['rate','wifi','blue',t('Network','Сеть'),last?.rate==null?'—':size(last.rate)+t('/s','/с')]
    ];
    root.replaceChildren(...fields.map(([key,glyph,clr,label,value])=>
      el('div','measure',el('div','bar',icon(glyph),el('b','',label),spacer(),el('strong',clr,value)),chart(history.map(p=>p[key]),clr))));
  }
  function activity(list){
    const names={start:t('started','запущен'),stop:t('stopped','остановлен'),die:t('exited','завершён'),
      restart:t('restarted','перезапущен'),create:t('created','создан'),destroy:t('removed','удалён'),
      pause:t('paused','приостановлен'),unpause:t('resumed','возобновлён'),kill:t('terminated','остановлен'),
      'health_status: healthy':t('healthy','прошёл проверку'),'health_status: unhealthy':t('unhealthy','не прошёл проверку')};
    const data=events.filter(e=>!project||e.project===project).slice(0,14);
    list.replaceChildren(...data.map(e=>el('div','event',el('span','disc '+(['kill','die','destroy'].includes(e.action)?'amber':'mint'),
      icon(({start:'play',stop:'stop',restart:'refresh',create:'cube',destroy:'trash'})[e.action]||'check')),
      el('div','',el('b','',(e.service||e.name||'Docker')+' · '+(names[e.action]||e.action)),el('small','dim',
        new Date(e.time*1000).toLocaleTimeString(ru?'ru':'en',{hour12:false})+(e.project?'   ·   '+e.project:''))))));
    if(!data.length)list.append(muted(t('No container events in the last 24 hours.','За сутки событий не было.')));
  }
  function overview(){
    const items=services(),live=items.filter(running),file=items.find(c=>c.file)?.file;
    const hero=el('section','hero',el('div','hero-art'));
    const all=live.length===items.length&&live.length&&!items.some(c=>c.health==='unhealthy');
    const summary=all?t('All services running','Все сервисы работают'):items.length?
      t('Running','Работают')+' '+live.length+' / '+items.length:t('Engine ready','Движок готов');
    hero.append(el('div','bar '+(all||!items.length?'mint':'amber'),el('i','dot'),summary),
      el('h1','',project||state.engine),el('div','bar dim',icon(project?'compose':'server'),file||'Docker Engine',' · ',
      t('Containers','Контейнеры')+' '+items.length,' · ',t('Volumes','Тома')+' '+new Set(items.flatMap(c=>c.volumes)).size));
    const controls=el('div','bar hero-actions');
    const target=firstEndpoint(live);
    if(target){
      const [symbol,label,open]=portAction(target.c,target.p,target.endpoint,!links);
      controls.append(action(symbol,label,open,'primary'));
    }
    if(project)controls.append(projectTools(project,items,true));
    else controls.append(action('plus',t('Run Container','Запустить контейнер'),()=>resources.run(),target?'outline':'primary'),
      action('compose','Compose',()=>resources.compose(state.files[0]),'outline'));
    hero.append(controls);
    const plots=el('section','metrics');
    updateMetrics=()=>metrics(plots,items);updateMetrics();
    const allContainers=()=>{mode='containers';selected='';render();};
    const list=el('section','services',el('div','bar',el('h2','',t('Services','Сервисы')),badge(items.length),spacer(),
      action('chevron-right',t('All Containers','Все контейнеры'),allContainers,'link')));
    for(const c of items.slice(0,80)){
      const label=button('',name(c),c.name,()=>selectContainer(c),'name');label.prepend(glyph(c));
      list.append(el('div','service',label,status(c),ports(c),containerTools(c,true)));
    }
    if(!items.length)list.append(el('div','empty',icon('cube'),el('b','',t('No containers yet','Контейнеров пока нет')),
      action('download',t('Pull Image','Скачать образ'),()=>resources.pull(),'outline')));
    const timeline=el('div','timeline');
    updateEvents=()=>activity(timeline);updateEvents();
    const recent=el('section','events',el('div','bar',el('h2','',t('Events','События')),spacer(),
      tool('refresh',t('Refresh','Обновить'),async()=>{events=await call('events');updateEvents();})),timeline);
    view.append(el('div','overview',hero,plots,el('div','lower',list,recent)));
  }
  function table(root,items){
    const list=el('div','table');
    const rows=[];
    const headers=[t('Name','Имя'),t('Image','Образ'),t('Status','Состояние'),t('Ports','Порты'),t('CPU','ЦП'),t('Memory','Память'),t('Actions','Действия')];
    list.append(el('div','line header',...headers.map(h=>el('span','',h))));
    function row(key,group,children){
      const cpu=el('span','cpu-value'),ram=el('span','ram-value');
      const host=el('div','line '+(group?'group':'entry'),...children.slice(0,4),cpu,ram,children[4]);
      rows.push({cpu,ram,key,group});
      list.append(host);return host;
    }
    for(const [p,cs] of M.group(items)){
      if(p){
        const opened=!collapsed.has(p);
        const head=button(opened?'chevron-down':'chevron-right',p,p,()=>{if(opened)collapsed.add(p);else collapsed.delete(p);paintDesk();},'name');
        head.insertBefore(icon('compose'),head.lastChild);head.append(badge(cs.length));head.setAttribute('aria-expanded',opened);
        row(cs,true,[head,null,el('span','status mint',el('i','dot'),cs.filter(running).length+t(' of ',' из ')+cs.length),
          tool('network',t('Dependencies','Связи'),()=>{project=p;selected='';mode='map';network='';render();}),projectTools(p,cs)]);
        if(!opened)continue;
      }
      for(const c of cs){
        const label=button('',name(c),c.name,()=>selectContainer(c),'name');label.prepend(glyph(c));
        const img=el('code','dim truncate',c.image);img.title=c.image;
        const node=row([c],false,[label,img,status(c),ports(c),containerTools(c)]);
        node.dataset.cid=c.id;node.classList.toggle('indented',!!p);node.classList.toggle('chosen',c.id===selected);
        node.onclick=e=>{if(!e.target.closest('button'))selectContainer(c);};
      }
    }
    if(!items.length)root.append(el('div','empty',icon('search'),t('No matching containers','Нет подходящих контейнеров')));
    else root.append(list);
    updateMetrics=()=>{
      for(const {cpu,ram,key,group} of rows){
        const data=M.totals(key,stats);
        const last=data.at(-1);cpu.textContent=last?number(last.cpu)+' %':'—';
        if(last&&!group)cpu.append(chart(data.map(p=>p.cpu),'mint',true));
        ram.textContent=size(last?.ram);
      }
      if(pane==='stats'&&$('pane-stats')&&current())metrics($('pane-stats'),[current()]);
    };
    updateMetrics();
  }
  function map(root,items){
    const {nodes,links,width,height}=M.graph(items);
    const wrap=el('div','graph-wrap'),board=el('div','graph');
    const lines=svg('svg',{width,height,viewBox:'0 0 '+width+' '+height});
    board.style.width=width+'px';board.style.height=height+'px';board.style.transform='scale('+zoom+')';
    wrap.style.width=width*zoom+'px';wrap.style.height=height*zoom+'px';board.append(lines);
    for(const {from:a,to:b} of links){
      const x=a.x+202,y=a.y+44,end=b.x,ey=b.y+44;
      const color=a.c.id===selected||b.c.id===selected?'var(--mint)':'var(--blue)';
      lines.append(svg('path',{d:'M'+x+' '+y+' C'+(x+46)+' '+y+' '+(end-46)+' '+ey+' '+end+' '+ey,stroke:color,fill:'none','stroke-width':2}),
        svg('path',{d:'M'+(end-10)+' '+(ey-5)+' l7 5 -7 5',fill:'none',stroke:color,'stroke-width':2}));
    }
    for(const {c,x,y} of nodes){
      const card=button('',null,c.name,()=>selectContainer(c,pane),'node');
      card.dataset.cid=c.id;card.classList.toggle('chosen',c.id===selected);
      card.style.left=x+'px';card.style.top=y+'px';
      card.append(el('span','bar',glyph(c),el('b','truncate',name(c)),spacer(),el('i','dot '+(running(c)?'mint':'dim'))),
        el('code','truncate dim',c.image));
      board.append(card);
      const extra=el('div','annotations');
      extra.style.left=x+'px';extra.style.top=y+89+'px';
      if(c.ports.length)extra.append(ports(c));
      if(c.volumes.length){
        const volumes=el('span','bar violet truncate',icon('volume'),c.volumes.join(', '));volumes.title=c.volumes.join(', ');extra.append(volumes);
      }
      board.append(extra);
    }
    wrap.append(board);root.append(wrap);
    if(!items.length)root.append(el('div','empty',t('No services on this network.','Нет сервисов в этой сети.')));
    updateMetrics=()=>{if(pane==='stats'&&$('pane-stats')&&current())metrics($('pane-stats'),[current()]);};
  }

  function paintDesk(){
    const desk=$('desk');if(!desk)return;
    const {scrollLeft:x,scrollTop:y}=desk;
    desk.replaceChildren();
    const items=services().filter(c=>mode==='map'?(!network||c.networks.includes(network)):
      (!statusFilter||(statusFilter==='live'?running(c):!running(c)))&&
      [c.name,c.image,c.service,c.project,c.id,...c.ports.map(p=>String(p.host))].some(s=>s.toLowerCase().includes(query.toLowerCase())));
    if(mode==='map')map(desk,items);else table(desk,items);
    desk.scrollTo(x,y);
    if($('total'))$('total').textContent=items.length;
  }
  function networkOptions(field){
    const nets=[...new Set(services().flatMap(c=>c.networks))];
    if(!nets.includes(network))network='';
    field.replaceChildren(new Option(t('All Networks','Все сети'),''),...nets.map(n=>new Option(n,n)));
    field.value=network;
  }
  function dispatcher(retained){
    const diagram=mode==='map',total=badge(0);total.id='total';
    const bar=heading(diagram?t('Dependencies','Карта связей'):t('Containers','Контейнеры'),total,spacer());
    if(diagram){
      const filter=select(t('Network','Сеть'),[],network,v=>{network=v;paintDesk();});
      filter.id='network-filter';networkOptions(filter);
      const scale=n=>{zoom=Math.min(1.8,Math.max(.4,Math.round(n*10)/10));percent.textContent=Math.round(zoom*100)+'%';paintDesk();};
      const percent=action('',Math.round(zoom*100)+'%',()=>scale(1));
      bar.append(filter,
        el('div','bar tools',tool('minus',t('Zoom Out','Уменьшить'),()=>scale(zoom-.1)),percent,
          tool('plus',t('Zoom In','Увеличить'),()=>scale(zoom+.1))));
    }else{
      bar.append(search(t('Name, image or port','Имя, образ или порт'),query,v=>{query=v;paintDesk();}),
        select(t('Status','Статус'),[['',t('All','Все')],['live',t('Running','Работают')],['other',t('Inactive','Неактивные')]],statusFilter,v=>{statusFilter=v;paintDesk();}),
        action('plus',t('Create','Создать'),()=>resources.run(),'primary'));
    }
    const desk=el('div',diagram?'desk dotted':'desk');desk.id='desk';
    const bottom=retained||el('section','bottom');bottom.id='bottom';
    // Replace only the top of the split. Moving the PTY through a detached
    // DOM subtree resets focus and can interrupt composition while typing.
    if(!retained)view.append(bottom);
    else while(view.firstChild!==bottom)view.firstChild.remove();
    bottom.before(bar,desk);
    if(diagram)bottom.before(el('div','bar legend',el('span','mint','⟶  depends_on'),el('span','blue',t('Host port','Порт хоста')),
      el('span','bar violet',icon('volume'),t('Volume','Том')),spacer(),muted(t('Declared dependencies only','Только объявленные зависимости'))));
    paintDesk();
    if(!retained)renderPane();
  }
  function logs(root,c){
    const output=el('pre','logs');output.tabIndex=0;
    let follow=true,live=true,text='',filter='',timer,inFlight=false;
    const paint=()=>{
      const bottom=output.scrollTop+output.clientHeight>=output.scrollHeight-30;
      const rows=text.split('\n').filter(s=>s&&s.toLowerCase().includes(filter.toLowerCase()));
      const fragment=document.createDocumentFragment();
      for(const line of rows){
        const parts=/^\d{4}-\d\d-\d\dT(\d\d:\d\d:\d\d(?:\.\d{3})?)\S* (.*)$/.exec(line);
        const msg=parts?parts[2]:line;
        const cls=/\b(ERROR|FATAL|PANIC)\b/i.test(msg)?'red':/\bWARN(ING)?\b/i.test(msg)?'amber':'';
        fragment.append(el('div',cls,parts?el('time','dim',parts[1]+'   '):null,msg));
      }
      if(!rows.length)fragment.append(muted(filter?t('No matches','Совпадений нет'):t('No output yet','Вывода пока нет')));
      output.replaceChildren(fragment);if(bottom&&follow)output.scrollTop=output.scrollHeight;
    };
    async function load(initial){
      if(!live||inFlight)return;
      if(initial||follow&&!remote?.state&&!document.hidden&&!queued&&!busy){
        inFlight=true;
        try{
          const result=await call('logs',{id:c.id,tail:500});
          if(live&&(initial||result.output!==text)){text=result.output;paint();}
        }catch(e){if(live)output.textContent=explain(e);}
        finally{inFlight=false;}
      }
      if(live&&follow)timer=setTimeout(()=>load(false),1700);
    }
    const toggle=tool('pause',t('Pause','Пауза'),()=>{
      follow=!follow;clearTimeout(timer);
      toggle.replaceChildren(icon(follow?'pause':'play'));
      toggle.title=follow?t('Pause','Пауза'):t('Resume','Продолжить');toggle.setAttribute('aria-label',toggle.title);
      if(follow)load(true);
    });
    root.append(el('div','bar pane-controls',search(t('Filter logs','Поиск по логам'),filter,v=>{filter=v;paint();}),spacer(),
      muted(c.name),toggle),output);load(true);
    return ()=>{live=false;clearTimeout(timer);};
  }
  function details(root,c){
    const data=el('pre','logs');
    const show=async op=>{
      const next=++index;
      data.textContent='…';
      try{
        const item=await call(op,op==='inspect'?{id:c.id,kind:'container'}:{id:c.id});
        if(next===index)data.textContent=item.output??JSON.stringify(item,null,2);
      }catch(e){if(next===index)data.textContent=explain(e);}
    };
    let index=0;
    const controls=el('div','bar pane-controls',select(t('Inspect','Сведения'),
      [['inspect','JSON'],['processes',t('Processes','Процессы')],['changes',t('Filesystem Changes','Изменения файлов')]],'inspect',show),
      muted(c.networks.join(', ')),spacer(),ports(c));
    root.append(controls,data);show('inspect');
  }
  function renderPane(){
    dispose();dispose=()=>{};
    const c=current(),bottom=$('bottom');
    if(!bottom)return;
    bottom.hidden=!c;
    bottom.replaceChildren();
    if(!c)return;
    const bar=el('div','bar pane-tabs',glyph(c),el('b','truncate',name(c)));
    for(const [key,symbol,title] of [['logs','logs',t('Logs','Логи')],['terminal','terminal',t('Terminal','Терминал')],
      ['inspect','info',t('Inspect','Сведения')],['stats','chart',t('Statistics','Статистика')]]){
      const tab=button(symbol,el('span','caption',title),title,()=>{if(pane!==key){pane=key;renderPane();}},key===pane?'active':'');
      tab.disabled=key==='terminal'&&!running(c);bar.append(tab);
    }
    const target=el('div','pane');
    const expand=()=>{bottom.classList.toggle('full');};
    bar.append(spacer(),tool('expand',t('Toggle Panel Size','Размер панели'),expand),
      tool('chevron-down',t('Hide Panel','Скрыть панель'),()=>{selected='';navigator();renderPane();paintDesk();}));
    bottom.append(bar,target);
    if(pane==='terminal'&&running(c))dispose=window.BuranTerminal(B,target,c,state.engine);
    else if(pane==='stats'){
      const plots=el('section','metrics');plots.id='pane-stats';target.append(plots);metrics(plots,[c]);
    }else if(pane==='inspect')details(target,c);
    else if(pane==='logs')dispose=logs(target,c);
    else target.append(el('div','empty',t('Start this container to open a terminal.','Запустите контейнер для доступа к терминалу.')));
  }
  async function builds(){
    const renderId=generation;
    const root=el('section','builds');
    view.append(heading(t('Builds','Сборки'),spacer(),action('build',t('Build Image','Собрать образ'),()=>resources.build(),'primary')),root);
    root.textContent='…';
    try{
      const entries=await call('builds');
      if(generation!==renderId)return;
      root.replaceChildren();
      if(!entries.length)root.append(el('div','empty',icon('build'),t('No recent builds','Нет недавних сборок')));
      for(const b of entries){
        const id=b.Ref||b.ID||b.ref;
        const label=b.Name||b.name||id||'Buildx';
        const item=button('build',label,label,async()=>{
          const out=el('pre','report',JSON.stringify(b,null,2));
          const dlg=sheet(label,out,[],'wide');
          if(id){
            try{const logs=await call('build_logs',{id});if(dlg.open)out.textContent=logs.output||out.textContent;}
            catch(e){out.prepend(explain(e)+'\n');}
          }
        },'build');
        const raw=b.status||b.Status;
        const status=({Completed:t('Completed','Готово'),Failed:t('Failed','Ошибка'),Running:t('Running','Сборка'),Canceled:t('Canceled','Отменено')})[raw]||raw;
        const duration=Date.parse(b.completed_at)-Date.parse(b.created_at);
        item.append(spacer(),muted(status),el('code','',Number.isFinite(duration)?number(duration/1000,2)+t(' s',' с'):b.Duration||''));root.append(item);
      }
    }catch(e){root.textContent=explain(e);}
  }
  async function system(){
    const info=el('div','settings',muted('…'));
    sheet(state.engine,info,[],'wide');
    try{
      const {version,capacity,disk}=await call('system');
      info.replaceChildren(el('b','','Docker Engine '+version),muted([capacity.os,capacity.arch,capacity.cpu+' CPU',size(capacity.memory)].join(' · ')),
        el('h3','',t('Disk Usage','Занято на диске')));
      const names={'Images':t('Images','Образы'),'Containers':t('Containers','Контейнеры'),'Local Volumes':t('Local Volumes','Локальные тома'),'Build Cache':t('Build Cache','Кэш сборки')};
      for(const d of disk)info.append(el('div','bar',icon('volume'),names[d.Type]||d.Type,badge(d.TotalCount),spacer(),d.Size));
      if(managed())info.append(el('h3','',t('Use in Terminal','Подключение в терминале')),
        muted(t('Only this shell session will use Buran.','Подключение действует в текущем сеансе терминала.')),
        el('pre','report','unset DOCKER_CONTEXT\nexport DOCKER_HOST="unix://$HOME/.colima/jde-buran/docker.sock"\nexport DOCKER_CONFIG="$HOME/.colima/jde-buran/jde-docker"'));
    }catch(e){info.textContent=explain(e);}
  }
  function navigationBar(){
    const menu=()=>options('Buran',[
      ['server',state.engine,contexts],['info',t('System & Storage','Система и хранилище'),system],
      ['image',t('Images','Образы'),()=>go({mode:'images'})],['volume',t('Volumes','Тома'),()=>go({mode:'volumes'})],
      ['network',t('Networks','Сети'),()=>go({mode:'networks'})],['build',t('Builds','Сборки'),()=>go({mode:'builds'})],
      ['compose','Compose',()=>go({mode:'compose'})],['download',t('Pull Image','Скачать образ'),()=>resources.pull()],
      ['build',t('Build Image','Собрать образ'),()=>resources.build()]]);
    tabs.replaceChildren();
    if(connected){
      if(project)tabs.append(button('compose',el('span','truncate',project),t('All Projects','Все проекты'),()=>go({mode:'overview'}),'project'));
      for(const [key,symbol,title] of [['overview','overview',t('Overview','Обзор')],['containers','container',t('Containers','Контейнеры')],
        ['map','network',t('Dependencies','Связи')],['logs','logs',t('Logs','Логи')],['terminal','terminal',t('Terminal','Терминал')]]){
        const tab=button(symbol,el('span','caption',title),title,()=>{
          if(key==='logs'||key==='terminal'){
            const items=services().filter(c=>key==='logs'||running(c));
            if(!items.length){toast(t('No matching containers','Нет подходящих контейнеров'));return;}
            if(items.length===1)return selectContainer(items[0],key);
            options(title,items.map(c=>['cube',c.name,()=>selectContainer(c,key)]));
          }else if(mode!==key){
            const retained=key!=='overview'&&selected&&$('bottom');
            mode=key;network='';zoom=1;
            if(retained){navigator();navigationBar();dispatcher(retained);}
            else render();
          }
        },mode===key?'active':'');
        tabs.append(tab);
      }
    }else tabs.append(button('server',state.engine,state.engine,contexts));
    tabs.append(spacer(),tool('refresh',t('Refresh','Обновить'),()=>refresh(true)),tool('settings',t('Buran Settings','Настройки Buran'),settings));
    if(connected)tabs.append(tool('more',t('More Actions','Другие действия'),menu));
  }
  function render(){
    generation++;dispose();dispose=()=>{};
    updateMetrics=()=>{};updateEvents=()=>{};
    navigator();navigationBar();view.replaceChildren();
    view.setAttribute('aria-busy',String(busy));
    if(!connected)view.append(enginePage());
    else if(resourceModes.includes(mode))resources.render(mode,view);
    else if(mode==='overview')overview();
    else if(mode==='builds')builds();
    else dispatcher();
  }
  async function receiveLink({source,type,data}){
    if(source==='mission'&&type==='resource')return openLinkedContainer(data);
    if(source!=='pioneer')return;
    if(type==='docker'&&!remote.state&&(busy||document.querySelector('dialog[open],.pty'))){
      links.send('pioneer','dockerClosed',{session:data.session});
      toast(t('Finish the current operation or close the terminal, then share Docker again in Pioneer.',
        'Завершите действие или закройте терминал и снова откройте Docker из Pioneer.'));
      return;
    }
    if(type==='docker'&&remote.state&&remote.state.session!==data.session)
      document.querySelector('dialog[open]')?.close();
    remote.receive(type,data);
  }
  const unknownResult=()=>t('The remote command may have run. Check the server before repeating it.',
    'Команда могла выполниться. Перед повтором проверьте состояние контейнера на сервере.');
  async function leaveRemote(){
    const owner=remote.state;
    if(!owner)return;
    if(owner.session&&!await confirm(t('End Remote Access?','Завершить удалённый доступ?'),
      owner.name+'\n'+(remote.mutating||owner.unconfirmed?unknownResult()+'\n':'')+
      t('Containers and SSH stay connected. To manage them again, open Docker from Pioneer.',
        'Контейнеры и SSH продолжат работать. Для повторного доступа откройте Docker из Pioneer.'),
      t('End Access','Завершить доступ')))return;
    if(owner===remote.state)remote.close(null);
  }
  async function remoteAction(c,op){
    const owner=remote.state,label=verbs()[op];
    if(!owner?.containers.includes(c)||remote.busy)return;
    const accepted=await confirm(label+' '+c.name+'?',t('Remote Docker','Удалённый Docker')+' · '+owner.name+
      '\n'+c.image+' · '+c.id.slice(0,12),label,op==='stop'||op==='restart');
    if(accepted&&owner===remote.state)remote.request(op,c);
  }
  function paintRemote(){
    const owner=remote.state;
    let panel=$('remote');
    tabs.hidden=view.hidden=!!owner;
    if(!owner){
      // The local inventory may be old. Retire remote navigation immediately
      // and only re-enable actions once a new local snapshot has settled.
      panel?.remove();publishRows([],[],null);
      tabs.inert=view.inert=true;
      refresh(true).catch(fail).finally(()=>{tabs.inert=view.inert=false;navigator();});
      return;
    }
    if(!panel){
      panel=el('section','remote');panel.id='remote';view.after(panel);
    }
    if(owner.closed)document.querySelector('dialog[open]')?.close();
    const {name:server,containers}=owner,ssh='SSH · '+server;
    const rows=[{kind:'container',label:t('Remote Containers','Удалённые контейнеры'),level:0,count:containers.length,selected:!owner.selected}];
    const targets=[{}];
    for(const c of containers.slice(0,535)){
      rows.push({kind:'container',label:c.name.slice(0,160),level:1,live:running(c),selected:c.id===owner.selected});
      targets.push({id:c.id});
    }
    publishRows(rows,targets,ssh.slice(0,60));
    const exit=action('laptop',t('Local Docker','Локальный Docker'),leaveRemote,'outline');
    const title=el('span','bar mint',icon('server'),el('strong','truncate',ssh));
    const reload=tool('refresh',t('Refresh','Обновить'),()=>remote.request('list'));
    reload.disabled=remote.busy;
    const top=el('div','bar remote-bar',title,spacer(),owner.closed?null:reload,exit);
    const scroll=panel.querySelector('.desk')?.scrollTop||0;
    panel.replaceChildren(top);
    panel.setAttribute('aria-busy',String(remote.busy));
    if(owner.unconfirmed){
      const warning=el('p','copy amber remote-warning',unknownResult());
      warning.setAttribute('role','alert');panel.append(warning);
    }
    if(owner.closed){
      panel.append(el('div','empty',icon('lock'),el('h2','',owner.closed==='timeout'?
        t('Request Timed Out','Время ожидания истекло'):t('Remote Access Ended','Удалённый доступ завершён')),
        t('Reopen Docker in Pioneer to check the remote state.','Чтобы проверить состояние сервера, снова откройте Docker из Pioneer.')));
      return;
    }
    const list=el('div','desk remote-list');
    panel.append(heading(t('Remote Containers','Удалённые контейнеры'),badge(containers.length),spacer(),muted('Pioneer')),list);
    if(owner.error)list.append(el('p','copy red',explain(owner.error)));
    else if(!containers.length)list.append(el('div','empty',icon('cube'),remote.busy?
      t('Waiting for Pioneer…','Ожидание Pioneer…'):t('No containers on this server','На сервере нет контейнеров')));
    const labels=verbs();
    for(const c of containers){
      const tools=el('div','bar tools',tool('logs',t('Logs','Логи'),()=>remote.request('logs',c)));
      for(const op of BuranLinks.commands(c)){
        const key=({stop:'stop',restart:'refresh',pause:'pause'})[op]||'play';
        tools.append(tool(key,labels[op],()=>remoteAction(c,op)));
      }
      const link=button('',c.name,c.name,()=>remote.request('logs',c),'name');
      link.prepend(glyph(c));
      for(const button of [link,...tools.children])button.disabled=remote.busy;
      const state=status(c);state.title=c.status;
      const image=el('code','dim truncate',c.image);image.title=c.image;
      list.append(el('div','service'+(c.id===owner.selected?' active':''),link,state,image,tools));
    }
    list.scrollTop=scroll;
    if(owner.logs!=null){
      const c=containers.find(c=>c.id===owner.selected);
      const output=el('pre','logs',owner.logs||t('No output yet','Вывода пока нет'));output.tabIndex=0;
      panel.append(el('section','bottom',el('div','bar pane-tabs',icon('logs'),el('b','truncate',c.name),
        muted(t('Logs','Логи')),spacer(),tool('refresh',t('Refresh Logs','Обновить логи'),()=>remote.request('logs',c)),
        tool('x',t('Close','Закрыть'),()=>{owner.logs=null;owner.selected='';paintRemote();})),output));
      output.scrollTop=output.scrollHeight;
    }
  }
  async function run(){
    render();await refresh(true);
    while(ready){
      const start=performance.now();
      await sample();
      await new Promise(resolve=>setTimeout(resolve,Math.max(1000,prefs.refresh*1000-(performance.now()-start))));
      // A stopped engine may be restarted externally. Probe only the same
      // endpoint and never replay a mutation or start a VM during reconnect.
      await refresh();
    }
  }
  window.addEventListener('message',event=>{
    const msg=event.data;
    if(msg?.kind==='state'&&!ready){
      ru=msg.locale==='ru';native=msg.buranNavigator===1;
      document.documentElement.lang=ru?'ru':'en';
      prefs=msg.settings;state.engine=prefs.engine;ready=true;
      links?.bind(host,event=>receiveLink(event).catch(fail), 1);
      run().catch(fail);
    }else if(msg?.kind==='buran_navigation'&&native)Promise.resolve().then(()=>navigate(msg)).catch(fail);
    else if(msg?.kind==='response'){
      const item=pending.get(msg.id);
      if(item){pending.delete(msg.id);if(msg.ok)item.resolve(msg.result);else item.reject(Error(msg.error));}
    }
  });
  window.addEventListener('pagehide',()=>{ready=false;dispose();});
  document.addEventListener('visibilitychange',()=>{if(ready&&!document.hidden&&!busy)refresh().catch(fail);});
  host.postMessage({action:'ready'});
})();
