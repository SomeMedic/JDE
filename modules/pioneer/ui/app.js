// Pioneer owns its interactive tab. The workbench owns the one shared navigator.
const P = (() => {
  'use strict';
  const api = acquireVsCodeApi();
  const $ = id => document.getElementById(id);
  const dlg = $('dialog'), canvas = $('view'), nav = $('views');
  const t = (en,ru) => russian ? ru : en;
  const uid = () => Array.from(crypto.getRandomValues(new Uint32Array(4)), n=>n.toString(16).padStart(8,'0')).join('');
  const pending = new Map(), expanded = new Map();
  const links = window.jdeLinks;
  let sharing = null;
  let russian=false, native=false, servers=[], selected='', session='', mode='overview', revision=0, rows=[];
  let opening=false, stats={}, samples={}, noticeTimer, timer, pollPending=false, lost=false;
  const host = () => servers.find(s=>s.id===selected);
  function el(tag, className, ...children) {
    const node=document.createElement(tag);
    if(className)node.className=className;
    node.append(...children.filter(child=>child!=null && child!==false));
    return node;
  }
  function svg(tag, attrs={}) {
    const s=document.createElementNS('http://www.w3.org/2000/svg',tag);
    for (const [k,v] of Object.entries(attrs))s.setAttribute(k,v);
    return s;
  }
  function icon(name) {
    const s=svg('svg',{class:'icon',width:18,height:18,'aria-hidden':'true'});
    if(name==='buran')s.append($('shuttle').content.cloneNode(true));
    else s.append(svg('use',{href:'#pi-'+name}));
    return s;
  }
  function button(name,label,title,fn,kind='') {
    const b=el('button',kind,name?icon(name):null,label||null);
    b.type='button';
    if(title){b.title=title;b.setAttribute('aria-label',title)}
    b.addEventListener('click',e=>Promise.resolve().then(()=>fn(e)).catch(error));
    return b;
  }
  function toast(text){
    const n=$('notice'); n.textContent=text; n.hidden=false;
    clearTimeout(noticeTimer);noticeTimer=setTimeout(()=>n.hidden=true,4600);
  }
  function explain(err) {
    const codes={
      invalid_connection:['Check the host, user, port and host key.','Проверьте адрес, пользователя, порт и ключ сервера.'],
      ssh_connection_failed:['Could not reach the SSH server.','Не удалось подключиться к SSH-серверу.'],
      ssh_connection_timeout:['The SSH server did not respond in time.','SSH-сервер не ответил вовремя.'],
      ssh_authentication_failed:['Check the username and credentials.','Проверьте имя пользователя и данные для входа.'],
      ssh_host_key_changed:['The host key changed. Verify it with the administrator before reconnecting.','Ключ сервера изменился. Сверьте отпечаток с администратором перед подключением.'],
      invalid_ssh_host_key:['Verify the SHA256 fingerprint.','Сверьте отпечаток SHA256.'],
      invalid_ssh_private_key:['Check the SSH key and passphrase.','Проверьте закрытый ключ и парольную фразу.'],
      credentials_required:['Enter your credentials again.','Введите данные для входа заново.'],
      secure_store_unavailable:['Keychain is unavailable.','Связка ключей недоступна.'],
      ssh_disconnected:['SSH connection lost. Reconnect to continue.','Связь по SSH прервана. Подключитесь снова.'],
      docker_expired:['Share the SSH connection again in Pioneer.','Заново откройте доступ к SSH-подключению в Pioneer.'],
      docker_missing:['Install the Docker CLI on this server.','На сервере нужен Docker CLI.'],
      docker_failed:['Check Docker on the remote server and access to its socket.','Проверьте Docker на сервере и права на его сокет.'],
      docker_timeout:['The server did not respond in time. Refresh the list before trying again.','Сервер не ответил вовремя. Обновите список перед повтором.'],
      disconnect_first:['Disconnect before changing the server.','Сначала отключитесь от сервера.'],
      permission_denied:['Access denied. Check permissions.','Доступ запрещён. Проверьте права.'],
      forward_failed:['Could not start forwarding. Check the local port.','Не удалось настроить проброс. Проверьте локальный порт.'],
      forward_missing:['This tunnel has already stopped.','Этот туннель уже закрыт.'],
      shell_failed:['Could not open the shell. Check the remote directory.','Не удалось открыть терминал. Проверьте путь на сервере.'],
      shell_missing:['This terminal has closed.','Терминал закрыт.'],
      sftp_unsupported:['SFTP is unavailable on this server.','На сервере недоступна подсистема SFTP.'],
      sftp_failed:['SFTP failed. Check the path and permissions.','Ошибка SFTP. Проверьте путь и права доступа.'],
      sftp_timeout:['The file server did not respond.','Файловый сервер не ответил вовремя.'],
      conflict:['The destination exists or the file has changed. Nothing was overwritten.','Файл уже существует или изменился. Перезаписи не было.'],
      invalid_path:['Choose another path in the allowed folder.','Выберите другой путь в разрешённой папке.'],
      invalid_offset:['Transfer interrupted. Restart the transfer.','Передача прервана. Повторите её с начала.'],
      not_found:['File or folder not found.','Файл или папка не найдены.'],
      not_a_file:['Choose a regular file.','Выберите обычный файл.'],
      not_text:['Only UTF-8 text can be edited here.','Здесь можно редактировать текст в UTF-8.'],
      limit_exceeded:['Too much data. Choose a smaller file or directory.','Слишком много данных. Выберите файл или папку поменьше.'],
      transfer_busy:['A file is already being transferred.','Передача файла уже идёт.'],
      session_busy:['Please wait for the current operation.','Дождитесь завершения текущей операции.'],
      rate_limited:['Too many requests. Try again in a second.','Слишком много запросов. Повторите через секунду.'],
      invalid_request:['Check the entered values.','Проверьте введённые значения.'],
      unavailable:['The operation is unavailable. Check access.','Операция недоступна. Проверьте права.'],
      cancelled:['Canceled.','Отменено.'],
    };
    return t(...(codes[err?.message||err]||['The operation failed. Please try again.','Операция не выполнена. Повторите попытку.']));
  }
  function error(err) {
    const message=explain(err);
    const warn=dlg.querySelector('.form-warning');
    if(dlg.open&&warn){warn.textContent=message;warn.hidden=false}
    else toast(message);
  }
  function call(operation,args={}) {
    const id=uid(), token=session;
    const globalOp=['login','probe','save_server','remove_server','forget','logout','local_cancel'].includes(operation);
    if(!globalOp&&!token)return Promise.reject(Error('ssh_disconnected'));
    const payload={action:'pioneer',id,operation,args:{...args,session:token}};
    if(new TextEncoder().encode(JSON.stringify(payload)).length>512*1024)return Promise.reject(Error('limit_exceeded'));
    return new Promise((resolve,reject)=>{
      pending.set(id,{resolve,reject,token:globalOp?'':token});
      api.postMessage(payload);
    });
  }
  function input(labelText,value='',type='text') {
    const field=el('input');field.type=type;field.value=value;
    field.spellcheck=false;field.autocomplete='off';
    const label=el('label','field',el('span','',labelText),field);
    return {field,label};
  }
  function modal(title,children,ok,submit,danger=false,focus){
    if(dlg.open)dlg.close();
    return new Promise(resolve=>{
      const form=el('form','popup'),warn=el('div','form-warning');
      const end=value=>{dlg.oncancel=null;dlg.close();dlg.replaceChildren();resolve(value)};
      const cancel=button('',t('Cancel','Отмена'),'',()=>end(null));
      const action=el('button',danger?'destructive':'primary',ok);action.type='submit';
      const close=button('x','',t('Close','Закрыть'),()=>end(null),'tool');
      warn.hidden=true;
      form.append(el('div','row heading',el('h2','grow',title),close),...children,warn,
        el('footer','row',cancel,action));
      form.onsubmit=async event=>{
        event.preventDefault();if(action.disabled)return;
        action.disabled=close.disabled=cancel.disabled=true;
        warn.hidden=true;
        try {
          const result=await submit();
          if(result!==undefined)end(result);
        }catch(err){error(err)}
        finally{action.disabled=close.disabled=cancel.disabled=false}
      };
      dlg.oncancel=e=>{e.preventDefault();if(!action.disabled)end(null)};
      dlg.replaceChildren(form);dlg.showModal();
      (focus||cancel).focus();
    });
  }
  function confirm(title,detail,ok,danger=false){
    return modal(title,[el('p','detail',detail)],ok,()=>true,danger);
  }
  function ask(title,label,initial=''){
    const i=input(label,initial);i.field.required=true;
    return modal(title,[i.label],t('Continue','Продолжить'),()=>i.field.value,false,i.field);
  }
  function chooser(title,items){
    if(dlg.open)return;
    const search=input(t('Find a server','Найти сервер'),'','search');
    const list=el('div','options');
    function draw(){
      const q=search.field.value.trim().toLowerCase();
      const filtered=items.filter(s=>(s.name+' '+s.host+' '+s.group).toLowerCase().includes(q));
      list.replaceChildren(...filtered.map(s=>button(s.saved?'key':'server',s.name+' · '+s.user+'@'+s.host,'',()=>{
        dlg.close();return manage(s);
      })));
      if(!filtered.length)list.append(el('p','muted',t('No matches','Нет совпадений')));
    }
    search.field.oninput=draw;draw();
    dlg.oncancel=null;
    dlg.replaceChildren(el('div','popup',el('div','row',el('h2','grow',title),button('x','',t('Close','Закрыть'),()=>dlg.close(),'tool')),
      search.label,list,button('plus',t('Add server','Добавить сервер'),'',()=>{dlg.close();return configure()} ,'primary')));
    dlg.showModal();search.field.focus();
  }
  async function save(patch){
    const current=host();
    if(!current)throw Error('unknown_server');
    servers=await call('save_server',{id:current.id,config:{...current,...patch}});
    tree();
  }
  async function configure(original){
    if(original && original.id===selected && !session && browserFiles.busy()){
      toast(t('Reconnect and save the draft before editing this server.','Сначала подключитесь заново и сохраните черновик.'));
      return;
    }
    const s=original||{id:uid(),name:'',group:'',host:'',user:'',port:22,pin:'',platform:'server'};
    const name=input(t('Name','Название'),s.name);
    const group=input(t('Group','Группа'),s.group);
    const address=input(t('Host or IP','Адрес или IP'),s.host);
    const port=input(t('Port','Порт'),s.port,'number');
    port.field.min=1;port.field.max=65535;
    const user=input(t('User','Пользователь'),s.user);
    const platform=el('select');
    for (const [value,label] of [['server',t('Server','Сервер')],['linux','Linux'],['ubuntu','Ubuntu'],['mac','macOS'],['docker','Docker']]){
      const o=el('option','',label);o.value=value;platform.append(o);
    }
    platform.value=s.platform||'server';
    const protect=input(t('Confirm before connecting','Подтверждать подключение'),'','checkbox');
    protect.field.checked=!!s.protected;
    for(const i of [name,address,port,user])i.field.required=true;
    const pin=input(t('Server fingerprint','Отпечаток сервера'),s.pin);
    pin.field.placeholder='SHA256:…';pin.field.required=true;
    const verified=input(t('I verified this fingerprint with the server owner','Я сверил этот отпечаток с владельцем сервера'),'','checkbox');
    verified.field.checked=!!s.pin;
    const invalidate=()=>{verified.field.checked=false};
    pin.field.oninput=invalidate;
    address.field.oninput=port.field.oninput=()=>{pin.field.value='';invalidate()};
    const scan=button('refresh',t('Get fingerprint','Получить отпечаток'),'',async()=>{
      if(!address.field.reportValidity()||!port.field.reportValidity())return;
      scan.disabled=true;
      try{
        const host=address.field.value.trim(),p=+port.field.value;
        const value=await call('probe',{host,port:p});
        if(address.field.value.trim()===host&&p===+port.field.value){
          pin.field.value=value;invalidate();
          if(s.pin&&s.pin!==value)error(Error('ssh_host_key_changed'));
        }
      }finally{scan.disabled=false}
    },'link');
    const saved=await modal(original?t('Server settings','Параметры сервера'):t('New SSH connection','Новое SSH-подключение'),[
      el('div','pair',name.label,group.label),el('div','pair endpoint',address.label,port.label),
      el('div','pair',user.label,el('label','field',t('Platform','Платформа'),platform)),
      el('div','row pin-title',el('strong','grow',t('Host key','Ключ сервера')),scan),
      pin.label,verified.label,protect.label
    ],t('Save','Сохранить'),async()=>{
      if(!verified.field.checked){verified.field.focus();throw Error('invalid_ssh_host_key')}
      const config={...s,name:name.field.value.trim(),host:address.field.value.trim(),port:+port.field.value,
        user:user.field.value.trim(),pin:pin.field.value.trim(),group:group.field.value.trim(),platform:platform.value,protected:protect.field.checked};
      servers=await call('save_server',{id:s.id,config});
      return true;
    },false,name.field);
    if(saved){
      if(!session && !browserFiles.busy())selected=s.id;
      tree();if(mode==='overview')view('overview');
    }
  }
  async function credentials(s){
    const type=el('select');
    for(const label of [t('Password','Пароль'),t('SSH key','Ключ SSH')])type.append(el('option','',label));
    const password=input(t('Password','Пароль'),'','password');
    const key=el('textarea');key.rows=5;key.spellcheck=false;key.autocomplete='off';
    const keyField=el('label','field',t('Private key (OpenSSH or PEM)','Закрытый ключ (OpenSSH или PEM)'),key);
    type.onchange=()=>{
      keyField.hidden=type.selectedIndex!==1;
      password.label.firstChild.textContent=type.selectedIndex?t('Passphrase (if needed)','Парольная фраза, если есть'):t('Password','Пароль');
    };
    type.onchange();
    const keep=input(t('Save in macOS Keychain','Сохранить в Связке ключей macOS'),'','checkbox');
    return modal(t('Connect to ','Подключиться к ')+s.name,[
      el('p','mono',s.user+'@'+s.host+' · '+s.port),el('p','fingerprint',s.pin),
      el('label','field',t('Authentication','Способ входа'),type),keyField,password.label,keep.label
    ],t('Connect','Подключиться'),()=>{
      const k=type.selectedIndex?key.value.trim():'',p=password.field.value;
      if(type.selectedIndex?!k:!p)throw Error('credentials_required');
      return {credentials:{password:p,key:k},keep:keep.field.checked};
    },false,password.field);
  }
  async function manage(s){
    if(dlg.open || opening)return;
    const choose=(icon,text,action,cls='')=>button(icon,text,'',()=>{dlg.close();return action()},cls);
    const items=[choose('power',s.id===selected&&session?t('Disconnect','Отключиться'):t('Connect','Подключиться'),
      ()=>s.id===selected&&session?disconnect():select(s))];
    items.push(choose('settings',t('Server settings','Параметры сервера'),()=>configure(s)));
    if(links)items.push(choose('link',t('Link to Mission task','Связать с задачей Mission'),()=>attachServer(s)));
    if(s.saved)items.push(choose('key',t('Forget credentials','Забыть данные для входа'),async()=>{
      if(!await confirm(t('Remove from Keychain?','Удалить из Связки ключей?'),s.user+'@'+s.host,t('Remove','Удалить'),true))return;
      servers=await call('forget',{id:s.id});tree();
    }));
    items.push(choose('trash',t('Remove server','Удалить сервер'),async()=>{
      if(s.id===selected&&(session||browserFiles.busy()))throw Error('disconnect_first');
      if(!await confirm(t('Remove server?','Удалить сервер?'),s.name,t('Remove','Удалить'),true))return;
      servers=await call('remove_server',{id:s.id});
      if(s.id===selected)selected=servers[0]?.id||'';
      tree();if(mode==='overview')view('overview');
    },'danger'));
    dlg.oncancel=null;
    dlg.replaceChildren(el('div','popup',el('div','row',el('h2','grow',s.name),button('x','',t('Close','Закрыть'),()=>dlg.close(),'tool')),
      el('p','mono',s.user+'@'+s.host),el('div','options',...items)));
    dlg.showModal();
  }
  async function disconnect(){
    if(!session)return true;
    if(!await confirm(t('Disconnect from ','Отключиться от ')+host().name+'?',
      browserFiles.busy()?t('Transfers will stop and unsaved changes will be lost.','Передачи остановятся, несохранённые изменения будут потеряны.'):
      t('Terminals and tunnels for this connection will close.','Терминалы и туннели этого подключения закроются.'),t('Disconnect','Отключиться'),true))return false;
    stopSharing(true);
    await call('logout');offline(false);return true;
  }
  function offline(unexpected){
    stopSharing(true,false);
    for(const [id,req] of pending)if(req.token){pending.delete(id);req.reject(Error('ssh_disconnected'))}
    session='';lost=unexpected;stats={};samples={};remoteTerm.reset();
    if(unexpected)browserFiles.lost();else browserFiles.reset();
    tree();view('overview');
  }
  function attachServer(s){
    links.send('mission','attach',{type:'server',id:s.id,label:s.name});
  }
  function stopSharing(notify,revoke=true){
    const share=sharing;
    if(!share)return;
    sharing=null;
    clearTimeout(share.timer);
    if(revoke&&session===share.owner)call('docker_revoke',{grant:share.grant}).catch(error);
    if(notify)links.send('buran','dockerClosed',{session:share.grant});
    if(mode==='overview'&&revoke)view('overview');
  }
  async function shareDocker(){
    if(!session||opening||dlg.open)return;
    if(sharing){stopSharing(true);return}
    const owner=session, server=host();
    const detail=t(
      'Buran can list containers, read logs and control containers on this server through the current SSH connection. Logs may contain secrets. Disconnect or stop sharing in Pioneer to end access.',
      'Buran сможет просматривать контейнеры, читать журналы и управлять контейнерами на сервере через текущее SSH-подключение. Журналы могут содержать секреты. Чтобы закрыть доступ, отключитесь или остановите обмен в Pioneer.');
    if(!await confirm(t('Open Docker in Buran?','Открыть Docker в Buran?'),
      server.user+'@'+server.host+' · '+server.port+'\n'+detail,t('Allow for this session','Разрешить на этот сеанс')))return;
    if(owner!==session||sharing)return;
    // The SSH session ID is local to Pioneer. A separate random capability is
    // revoked on either tab closing, on disconnect, or on explicit withdrawal.
    const share={owner,grant:uid(),last:0};
    sharing=share;
    try {
      await call('docker_share',{grant:share.grant});
      if(sharing!==share||session!==owner)return;
      share.timer=setTimeout(()=>{
        if(sharing===share&&share.last===0){
          stopSharing(true);
          toast(t('Buran did not connect. Share again when it is ready.','Buran не подключился. Повторите после запуска модуля.'));
        }
      },30000);
      links.send('buran','docker',{session:share.grant,name:server.name});
      if(mode==='overview')view('overview');
    }catch(err){
      if(sharing===share)stopSharing(false);
      throw err;
    }
  }
  async function linked({source,type,data}){
    if(source==='mission'&&type==='resource'&&data.type==='server'){
      const target=servers.find(s=>s.id===data.id);
      if(!target){toast(t('Server no longer saved in this profile.','В этом профиле нет такого сервера.'));return}
      if(dlg.open||opening){error('session_busy');return}
      // Reopening a task never logs in or displaces another server's draft.
      if(target.id!==selected&&(session||browserFiles.busy()))return manage(target);
      if(target.id!==selected)lost=false;
      selected=target.id;
      view('overview');
      return;
    }
    if(source!=='buran')return;
    const share=sharing;
    if(!share||data.session!==share.grant||session!==share.owner)return;
    if(type==='dockerClosed'){stopSharing(false);return}
    if(type!=='dockerRequest'||share.pending||!Number.isSafeInteger(data.id)||data.id<=share.last)return;
    const {id,op,container}=data;
    share.last=id;
    share.pending=true;
    clearTimeout(share.timer);
    let response;
    try {
      const result=await call('docker',{grant:share.grant,id,op,container});
      response={ok:true,...result};
    }catch(err){response={ok:false,error:explain(err)}}
    share.pending=false;
    if(sharing===share&&session===share.owner)
      links.send('buran','dockerResult',{...response,session:share.grant,id});
  }
  async function select(s){
    if(!s||opening||dlg.open)return;
    if(session&&s.id===selected){view('overview');return}
    if(session&&!await disconnect())return;
    const switching=s.id!==selected;
    if(switching&&browserFiles.busy()&&
      !await confirm(t('Discard the unsaved draft?','Отменить несохранённые изменения?'),host()?.name||'',t('Discard','Сбросить'),true))return;
    if(s.protected&&!await confirm(t('Connect to a protected host?','Подключиться к защищённому серверу?'),s.user+'@'+s.host,t('Connect','Подключиться')))return;
    if(switching){browserFiles.reset();lost=false}
    selected=s.id;opening=true;tree();view('overview');
    try{
      let auth=null;
      if(!s.saved && !(auth=await credentials(s)))return;
      let result;
      try{result=await call('login',{id:s.id,credentials:auth?.credentials})}
      catch(e){
        if(!s.saved||!['credentials_required','ssh_authentication_failed','secure_store_unavailable','invalid_ssh_private_key'].includes(e.message))throw e;
        if(!(auth=await credentials(s)))return;
        result=await call('login',{id:s.id,credentials:auth.credentials});
      }
      session=result.session;lost=false;
      clearTimeout(noticeTimer);$('notice').hidden=true;
      if(auth?.keep){
        try{servers=await call('save_server',{id:s.id,config:s,credentials:auth.credentials})}catch(e){error(e)}
      }
    }finally{
      opening=false;tree();view(session&&browserFiles.dirty()?'files':'overview');
    }
  }
  function tree(){
    const actions={
      redraw:tree,select,manage,live:!!session,open:openProject,
      forget:async path=>{
        if(!await confirm(t('Remove bookmark?','Убрать закладку?'),path,t('Remove','Убрать')))return;
        await save({projects:host().projects.filter(p=>p.path!==path)});
        if(mode==='overview')view('overview');
      },
      favorite:item=>remoteTerm.favorite(item)
    };
    rows=PioneerModel.tree(servers,host(),expanded,t,actions,mode);
    revision++;
    $('sidebar').hidden=native;
    if(native){
      api.postMessage({action:'pioneer_navigator',revision,liveHost:session?host()?.name:null,rows:rows.map(({run,menu,...data})=>data)});
      return;
    }
    const add=button('plus','',t('Add server','Добавить сервер'),()=>configure(),'tool');
    const search=input(t('Search','Поиск'),'','search').field;
    search.placeholder=t('Find a server','Найти сервер');
    const list=el('div','list');
    search.oninput=()=>list.replaceChildren(...rows
      .filter(r=>r.label.toLowerCase().includes(search.value.toLowerCase()))
      .map(r=>el('div','row tree-row '+(r.selected?'picked':''),button(
        r.kind==='group'?(r.expanded?'chevron-down':'chevron-right'):r.kind==='bookmark'?'bookmark':'server',
        r.label,r.label,r.run,'grow'),r.live?el('i','light'):null,
        r.menu?button('more','',t('Settings','Параметры'),r.menu,'tool'):null)));
    search.oninput();
    $('sidebar').replaceChildren(el('div','row',el('h2','grow',t('Connections','Подключения')),add),search,list,
      button('key',t('SSH keys','Ключи SSH'),'',()=>chooser(t('SSH keys','Ключи SSH'),servers),'keys'));
  }
  function navigation(message){
    if(revision!==message.revision||opening||document.querySelector("dialog[open]"))return;
    switch(message.tool){
      case 'add':return configure();
      case 'settings':return host()?manage(host()):configure();
      case 'keys':return chooser(t('SSH keys','Ключи SSH'),servers);
      case 'search':return chooser(t('Connections','Подключения'),servers);
      case 'refresh':if(session&&mode==='overview')return poll();tree();return;
      default:return PioneerModel.resolve(rows,revision,message)?.();
    }
  }
  async function bookmark(path){
    if(!path.startsWith('/'))throw Error('invalid_path');
    await save({projects:PioneerModel.projectList(host().projects,path,Date.now())});
  }
  async function openProject(path){
    if(!session)return;
    const next=path||await ask(t('Open remote project','Открыть удалённый проект'),
      host().user+'@'+host().host,tDefault());
    if(!next)return;
    if(!next.startsWith('/'))throw Error('invalid_path');
    view('files');
    await browserFiles.open(next);
    if(browserFiles.cwd() && browserFiles.cwd()===next)await bookmark(next);
  }
  function tDefault(){return browserFiles.cwd()||host()?.projects[0]?.path||'/'}
  async function shell(path){
    view('terminal');await remoteTerm.open(path||'');
  }
  // Focus moves independently of activation: an arrow key must never open a shell.
  const keyHint=el('span','key-hint');
  keyHint.setAttribute('aria-hidden','true');
  nav.addEventListener('keydown',e=>{
    if(e.key==='Escape')keyHint.hidden=true;
    if(e.altKey||e.ctrlKey||e.metaKey||e.shiftKey||!e.target.matches('.nav-tabs button'))return;
    const buttons=[...nav.querySelectorAll('.nav-tabs button:enabled')];
    const index=PioneerModel.tabTarget(e.key,buttons.indexOf(e.target),buttons.length);
    if(index===undefined)return;
    e.preventDefault();
    buttons[index].focus();
  });
  nav.addEventListener('focusin',e=>{
    if(!e.target.matches('button[title]:focus-visible'))return;
    keyHint.textContent=e.target.title;
    keyHint.classList.toggle('right',e.target.classList.contains('tool'));
    keyHint.hidden=false;
  });
  nav.addEventListener('focusout',()=>keyHint.hidden=true);
  document.addEventListener('focusin',e=>{
    const label=e.target.closest('dialog label');
    if(label)label.scrollIntoView({block:'nearest',inline:'nearest'});
  });
  function header(){
    const restore=nav.querySelector('.nav-tabs button:focus-visible');
    keyHint.hidden=true;
    const modes=[
      ['overview','grid',t('Overview','Обзор')],['terminal','terminal',t('Terminal','Терминал')],
      ['files','folder',t('Files','Файлы')],['ports','ports',t('Ports','Порты')]
    ];
    const tabs=modes.map(([key,glyph,title])=>{
      const b=button(glyph,title,title,()=>{
        if(mode===key)return;
        if(key==='terminal'&&!remoteTerm.count())return shell(browserFiles.cwd());
        view(key);
      },mode===key?'picked':'');
      b.disabled=key!=='overview'&&!session;
      b.setAttribute('aria-pressed',mode===key?'true':'false');return b;
    });
    const badge=el('div','row badge');
    if(session){
      badge.append(el('i','light'),el('span','host-label',host().name),el('span','muted',''));
      badge.title=host().user+'@'+host().host;
    }
    const options=button('settings','',t('Connection settings','Настройки подключения'),()=>host()?manage(host()):configure(),'tool');
    nav.replaceChildren(el('div','row nav-tabs',...tabs),el('div','grow'),badge,options,
      session?button('power','',t('Disconnect','Отключиться'),disconnect,'tool danger'):
        button('plus','',t('New connection','Новое подключение'),()=>configure(),'tool'),keyHint);
    if(restore)nav.querySelector('.nav-tabs .picked').focus();
    updateMetrics();
  }
  function metric(id,glyph,title){
    const trace=svg('svg',{viewBox:'0 0 300 60',preserveAspectRatio:'none','aria-hidden':'true'});
    const gradient=svg('linearGradient',{id:'fade-'+id,x2:0,y2:1});
    for(const [offset,opacity] of [[0,.34],[1,.015]])gradient.append(svg('stop',{offset,'stop-color':'currentColor','stop-opacity':opacity}));
    const fill=svg('path',{fill:'url(#fade-'+id+')'});
    const stroke=svg('path',{fill:'none',stroke:'currentColor','stroke-width':'2','stroke-linecap':'round','stroke-linejoin':'round'});
    const point=svg('circle',{r:2.5,fill:'currentColor'});
    trace.append(gradient,fill,stroke,point);
    const wrap=el('div','metric '+id,el('div','row',icon(glyph),el('span','',title),el('strong','','—')),trace);
    wrap.id='metric-'+id;
    return wrap;
  }
  const number=v=>Number.isFinite(v)?new Intl.NumberFormat(russian?'ru':'en',{maximumFractionDigits:1}).format(v):'—';
  function updateMetrics(){
    const ms=Number.isFinite(stats.latency)?number(stats.latency)+t(' ms',' мс'):'';
    const latency=nav.querySelector('.badge .muted');if(latency)latency.textContent=ms;
    if(!session||!$('system'))return;
    $('system').textContent=[stats.os,stats.uptime].filter(Boolean).join('   ·   ');
    $('latency').textContent=ms;
    const gib=1024**3;
    const values={
      cpu:Number.isFinite(stats.cpu)?number(stats.cpu)+'%':'—',
      memory:stats.memoryTotal?number(stats.memoryUsed/gib)+' / '+number(stats.memoryTotal/gib)+t(' GB',' ГБ'):'—',
      network:Number.isFinite(stats.network)?number(stats.network/1024**2)+t(' MB/s',' МБ/с'):'—'
    };
    for(const [id,value] of Object.entries(values)){
      const block=$('metric-'+id);if(!block)continue;
      block.querySelector('strong').textContent=value;
      const trace=block.querySelector('svg:not(.icon)');
      const [area,line]=trace.querySelectorAll('path');
      const samplesHere=samples[id]||[];
      const path=PioneerModel.chart(samplesHere,id==='network'?null:100);
      line.setAttribute('d',path);
      area.setAttribute('d',path?path+' L300 60 L'+(30-samplesHere.length)*300/29+' 60Z':'');
      const dot=trace.querySelector('circle');
      dot.setAttribute('opacity',path?'1':'0');dot.setAttribute('cx',298);
      dot.setAttribute('cy',path.split(' ').pop()||0);
    }
  }
  async function poll(){
    clearTimeout(timer);
    if(!session||document.hidden||mode!=='overview'||pollPending)return;
    const old=session;pollPending=true;
    try{
      const data=await call('remote_stats');if(old!==session)return;
      stats=data;
      for(const k of ['cpu','memory','network']){
        if(Number.isFinite(data[k]))samples[k]=[...(samples[k]||[]).slice(-29),data[k]];
      }
      updateMetrics();
    }catch{
      if(old===session&&$('system'))$('system').textContent=t('Server metrics unavailable','Метрики сервера недоступны');
    }finally{pollPending=false;if(session&&mode==='overview'&&!document.hidden)timer=setTimeout(poll,3500)}
  }
  function overview(){
    const s=host(), live=!!session;
    const sky=$('space').content.cloneNode(true);
    const mark=$('beacon').content.querySelector('svg').cloneNode(true);
    mark.setAttribute('width',24);mark.setAttribute('height',24);
    sky.querySelector('#ship-mark').append(mark);
    const hero=el('div','hero',el('div','space',sky));
    const info=el('div','hero-info'),actions=el('div','row hero-actions');
    const latency=el('span','muted');latency.id='latency';
    const system=el('span','muted');system.id='system';
    const status=opening?t('Connecting…','Подключение…'):live?t('Connected','Подключено'):lost?t('Connection lost','Связь прервана'):
      s?t('Offline','Нет подключения'):t('Remote development','Удалённая разработка');
    info.append(el('div','row state',el('i',live?'light':'idle'),status,latency),
      el('h1','',s?s.name:'Pioneer'),
      el('div','row summary',s?s.user+'@'+s.host+(s.port===22?'':':'+s.port):t('SSH terminals, SFTP and secure tunnels','Терминалы SSH, файлы SFTP и защищённые туннели'),system));
    if(live)actions.append(
      button('folder',t('Open project','Открыть проект'),'',()=>openProject(),'primary'),
      button('terminal',t('Open terminal','Открыть терминал'),'',()=>shell(browserFiles.cwd()),'outline'));
    else{
      const primary=button(s?'power':'plus',s?(lost?t('Reconnect','Подключиться снова'):t('Connect','Подключиться')):t('New connection','Новое подключение'),'',()=>s?select(s):configure(),'primary');
      primary.disabled=opening;actions.append(primary);
      if(s)actions.append(button('settings',t('Settings','Параметры'),'',()=>manage(s),'outline'));
    }
    if(links&&s&&!opening){
      if(live)actions.append(button('buran',sharing?t('Stop sharing with Buran','Отключить Buran'):t('Docker in Buran','Docker в Buran'),
        '',shareDocker,sharing?'active':'outline'));
      actions.append(button('link','',t('Link to Mission task','Связать с задачей Mission'),()=>attachServer(s),'tool'));
    }
    info.append(actions);hero.append(info);
    const content=el('div','dashboard',hero);
    if(live){
      content.append(el('div','metrics',metric('cpu','cpu',t('CPU','Процессор')),
        metric('memory','ram',t('Memory','Память')),metric('network','wifi',t('Network','Сеть'))));
      const projectRows=el('div','projects',el('h2','',t('Server projects','Проекты на сервере')));
      if(!s.projects.length)projectRows.append(el('p','muted',t('Open a folder on the server to add it here.','Откройте папку на сервере, и она появится здесь.')));
      for(const project of s.projects){
        const file=button('folder',project.path,project.path,()=>openProject(project.path),'grow');
        const when=new Date(project.at).toLocaleString(russian?'ru':'en',{dateStyle:'medium',timeStyle:'short'});
        projectRows.append(el('div','row project-item',file,
          el('span','muted',when),button('terminal','',t('Open terminal here','Открыть терминал здесь'),()=>shell(project.path),'tool'),
          button('chevron-right','',t('Open','Открыть'),()=>openProject(project.path),'tool')));
      }
      content.append(projectRows);
    }else if(servers.length){
      const list=el('div','projects',el('h2','',t('Connections','Подключения')));
      for(const c of servers){
        const b=button(c.protected?'lock':'server',c.name,'',()=>select(c),'grow');b.disabled=opening;
        list.append(el('div','row project-item',b,el('span','muted mono',c.user+'@'+c.host),
          button('more','',t('Settings','Параметры'),()=>manage(c),'tool')));
      }
      content.append(list);
    }else{
      content.append(el('div','empty-help',icon('key'),el('div','',el('h2','',t('Before connecting','Перед подключением')),
        el('p','muted',t('Have your username and the server’s SSH fingerprint ready. Passwords and private keys can be saved in macOS Keychain.','Подготовьте имя пользователя и отпечаток SSH-сервера. Пароли и закрытые ключи можно сохранить в Связке ключей macOS.')))));
    }
    canvas.append(content);updateMetrics();poll();
  }
  function view(next){
    clearTimeout(timer);
    mode=session?next:'overview';header();tree();
    canvas.replaceChildren();canvas.className='view-'+mode;
    if(mode==='overview'){overview();return}
    const root=el('div','mount');canvas.append(root);
    if(mode==='files')browserFiles.render(root);
    if(mode==='terminal')remoteTerm.render(root);
    if(mode==='ports')remoteTerm.ports(root);
  }
  function receive(data){
    if(!data||typeof data!=='object')return;
    switch(data.kind){
      case 'state':
        $('halo').textContent=data.fontCss||'';
        russian=data.locale==='ru';document.documentElement.lang=russian?'ru':'en';
        native=data.pioneerNavigator===1;servers=data.servers;selected=servers[0]?.id||'';view('overview');
        links?.bind(api,event=>linked(event).catch(error), 1);
        break;
      case 'pioneer_navigation':return navigation(data);
      case 'response':{
        const item=pending.get(data.id);if(!item)return;
        pending.delete(data.id);
        if(item.token&&item.token!==session)item.reject(Error('ssh_disconnected'));
        else if(data.ok)item.resolve(data.result);
        else item.reject(Error(data.error));
        break;
      }
      case 'output':case 'exit':if(data.session===session)remoteTerm.event(data);break;
      case 'offline':if(data.session===session)offline(true);break;
    }
  }
  document.addEventListener('visibilitychange',poll);
  window.addEventListener('message', e=>Promise.resolve().then(()=>receive(e.data)).catch(error));
  window.addEventListener('DOMContentLoaded',()=>api.postMessage({action:'ready'}),{once:true});
  return {el,button,t,icon,call,host,stats:()=>stats,token:()=>session,view,save,shell,bookmark,ask,confirm,toast,error,id:uid,
    copy:text=>api.postMessage({action:'copy',body:text})};
})();
