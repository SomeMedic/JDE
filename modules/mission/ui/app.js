(() => {
  'use strict';
  const host=acquireVsCodeApi(), M=MissionModel, V=MissionViews, D=MissionDialogs;
  const $=id=>document.getElementById(id), view=$('view'), toolbar=$('toolbar');
  const fresh=()=>({query:'',priority:'',label:'',status:'',blocked:false,sort:''});
  const u={mode:'overview',scope:'all',last:0,origin:'overview',filters:fresh(),filterOpen:false,
    checked:new Set(),folded:new Set(),limit:80,undo:false,redo:false};
  let state,idx,views,ru=false,revision=0,serial=0,busy=false,hasTree=false,navRevision=0,lastTree='',routes=[];
  let toast,error='',filtered=[],drag=0,requestFrame;
  const pending=new Map(),chunks=new Map();
  const unlinked=new Map();
  let bound=false,proposal;
  const t=(en,rus)=>ru?rus:en;
  function explain(code){
    const messages={
      conflict:t('Another tab saved changes. Reload before editing.','В другой вкладке есть изменения. Перечитайте проект перед правкой.'),
      branch_unlinked:t('Branch created. Reload before linking it.','Ветка создана. Перед привязкой перечитайте проект.'),
      invalid_data:t('Could not read the saved data. Nothing was overwritten.','Не удалось прочитать данные. Они остались без изменений.'),
      invalid_state:t('Invalid project data. Nothing was overwritten.','Некорректные данные проекта. Изменения не записаны.'),
      invalid_prefix:t('Use 1–12 Latin letters and digits, starting with a letter.','Укажите 1–12 латинских букв или цифр, начиная с буквы.'),
      invalid_name:t('Check the name and its length.','Проверьте название и его длину.'),
      invalid_branch:t('Check the Git branch name.','Проверьте имя ветки Git.'),
      invalid_commit:t('Check the commit hash.','Проверьте хеш коммита.'),
      invalid_reference:t('Check the linked resource.','Проверьте ссылку на ресурс.'),
      invalid_path:t('Use a file path inside this project.','Укажите путь к файлу внутри этого проекта.'),
      invalid_date:t('Check the dates.','Проверьте даты.'),
      dependency_cycle:t('Tasks cannot block one another in a loop.','Задачи не могут блокировать друг друга по кругу.'),
      duplicate:t('This name is already in use.','Это имя уже занято.'),
      sprint_closed:t('This sprint is closed. Choose another one.','Спринт закрыт. Выберите другой.'),
      busy:t('The project is busy. Try again shortly.','Проект занят. Повторите через несколько секунд.'),
      limit_exceeded:t('Size limit reached. Export a backup before reducing data.','Достигнут лимит. Перед очисткой сохраните резервную копию.'),
      unavailable:t('Project storage is unavailable. Check project trust.','Хранилище недоступно. Проверьте доверие к проекту.'),
      timeout:t('No reply. Reload to verify the saved state.','Нет ответа. Перечитайте проект и проверьте изменения.'),
      not_found:t('Item no longer exists.','Элемент больше не существует.'),
      cancelled:t('Canceled','Действие отменено'),
    };
    return Object.hasOwn(messages,code)?messages[code]:t('Could not complete the action','Не удалось выполнить действие')+' · '+String(code).slice(0,160);
  }
  function notify(message,offerReload=false){
    const alert=$('notice');
    const modal=document.querySelector('dialog[open]:last-of-type');
    (modal||document.body).append(alert);
    if(modal)modal.addEventListener('close',()=>document.body.append(alert),{once:true});
    clearTimeout(toast);alert.textContent=message;alert.hidden=false;
    if(offerReload){
      const b=document.createElement('button');
      b.textContent=t('Reload','Перечитать');
      b.onclick=async()=>{
        if(modal?.open){
          if(!await D.confirm(api(),t('Discard this form and reload the latest changes?','Закрыть форму без сохранения и загрузить последние изменения?')))return;
          modal.close();
        }
        alert.hidden=true;action('reload');
      };
      alert.append(b);
    }
    toast=setTimeout(()=>alert.hidden=true,offerReload?15000:4200);
  }
  function request(operation,args={}){
    const id=String(++serial);
    return new Promise((resolve,reject)=>{
      const timer=setTimeout(()=>{pending.delete(id);chunks.delete(id);reject('timeout');},30000);
      pending.set(id,{resolve,reject,timer});
      host.postMessage({action:'mission',operation,id,args,revision});
    });
  }
  async function write(work){
    if(busy){error=explain('busy');notify(error);return false;}
    busy=true;
    try {await work();error='';return true;}
    catch(e){error=explain(e);notify(error,['timeout','conflict','branch_unlinked'].includes(e));return false;}
    finally {busy=false;}
  }
  function mutate(operation,args={}){
    return write(async()=>{
      const created=state?.nextId;
      try{await request(operation,args);}
      catch(code){
        if(operation!=='branch'||code!=='branch_unlinked')throw code;
        // Git succeeded. Close the creation form so a retry only writes the
        // board, even if the original local operation lost its save race.
        recoverBranch(args.id,args.branch);
        notify(explain(code),true);
        return;
      }
      if(operation==='create') u.last=created;
      if(operation==='bulk')u.checked.clear();
      if(operation==='reload'||operation==='import'){
        MissionDetail.reset();
        u.last=0;u.mode='overview';reset('all');
      }
      if(operation==='sprint'&&!args.id) notify(t('Sprint saved','Спринт сохранён'));
      if(operation==='deleteLabel')u.filters.label='';
      render(true);
    });
  }
  function restore(json){
    return write(async()=>{
      if(new TextEncoder().encode(json).length>8388608)throw 'limit_exceeded';
      for(let i=0;i<json.length;){
        let end=Math.min(i+88000,json.length);
        if(end<json.length&&/[\uD800-\uDBFF]/.test(json[end-1]))end--;
        await request(end===json.length?'import':'importPart',{first:i===0,part:json.slice(i,end)});
        i=end;
      }
      MissionDetail.reset();
      u.last=0;u.mode='overview';reset('all');render();
    });
  }
  function failLoad(code){
    view.setAttribute('aria-busy','false');
    view.innerHTML='<div class="no-match"><h2>Mission</h2><p>'+V.esc(explain(code))+'</p>'+V.btn('retry','refresh',t('Retry','Повторить'),'primary',t('Retry','Повторить'))+'</div>';
  }
  function refreshRecovery(){
    const root=$('branch-recovery');
    root.replaceChildren();
    for(const [name,id] of unlinked){
      const task=idx.tasks.get(id);
      const link={source:'apollo',type:'branch',id:name,label:name};
      if(task&&!M.withLink(task,link)){unlinked.delete(name);continue;}
      const row=document.createElement('div');
      const text=document.createElement('span'),code=document.createElement('code');
      code.textContent=name;
      text.append(t('Branch created but not linked · ','Ветка создана без привязки · '),code);
      row.append(text);
      const add=(label,run)=>{
        const button=document.createElement('button');
        button.type='button';button.textContent=label;button.onclick=run;
        row.append(button);
      };
      if(window.jdeLinks)add(t('Open in Apollo','Открыть в Apollo'),()=>
        window.jdeLinks.send('apollo','resource',{type:'branch',id:name,label:name}));
      add(t('Link existing branch','Привязать готовую ветку'),()=>{
        if(busy)return notify(explain('busy'));
        D.attach(api(),link,id);
      });
      add(t('Dismiss','Скрыть'),()=>{unlinked.delete(name);refreshRecovery();});
      root.append(row);
    }
    root.hidden=!unlinked.size;
    for(const button of view.querySelectorAll('[data-create-branch]'))
      button.hidden=Array.from(unlinked.values()).includes(Number(button.dataset.createBranch));
  }
  function recoverBranch(id,name){
    unlinked.set(name,id);
    refreshRecovery();
  }
  function linked(link){
    if(link.source==='apollo'&&link.type==='branch'&&unlinked.delete(link.id))refreshRecovery();
  }
  function propose(task){
    const key=api().id(task);
    proposal={key,id:task.id,revision};
    window.jdeLinks.send('apollo','branch',{task:key,branch:'task/'+key.toLowerCase()});
  }
  async function incoming({source,type,data}){
    if(type==='branchCreated'&&source==='apollo'){
      const current=proposal;
      if(current?.key!==data.task)return;
      proposal=null;
      const task=idx.tasks.get(current.id);
      const recover=()=>recoverBranch(current.id,data.branch);
      if(busy||document.querySelector('dialog[open]')||revision!==current.revision||!task||task.branch||task.archived)
        return recover();
      const label=t('Link the new branch to ','Связать новую ветку с задачей ');
      if(!await D.confirm(api(),label+current.key+' · '+task.title+'? '+data.branch))return recover();
      if(revision!==current.revision||!await mutate('update',{id:task.id,branch:data.branch}))return recover();
      open(task.id);
    }else if(type==='attach'){
      if(busy||document.querySelector('dialog[open]'))return notify(t('Finish your edit and send the link again.','Завершите редактирование и отправьте ссылку снова.'));
      D.attach(api(),{source,type:data.type,id:data.id,label:data.label},u.mode==='focus'?u.last:0);
    }
  }
  window.addEventListener('message',event=>{
    const m=event.data;
    if(!m||typeof m!=='object')return;
    if(m.kind==='mission_navigation'){
      if(m.revision!==navRevision || !state || document.querySelector('dialog[open]'))return;
      const target=m.tool==='add'?'new':m.tool||routes[m.row];
      if(!target)return;
      if(target.startsWith('fold:')||target.startsWith('view:'))return action(target);
      if(target.startsWith('task:'))return open(Number(target.slice(5)));
      if(/^s[1-9]\d*$/.test(target)&&m.menu)return action('sprint:'+target.slice(1));
      if(/^l\d+$/.test(target)&&m.menu)return D.labels(api(),idx.labels.get(Number(target.slice(1))));
      if(['new','settings','search','overview','sprints','newSprint','labels'].includes(target))return action(target);
      return show(target);
    }
    if(m.kind==='notice')return notify(String(m.body));
    if(!['state','response','chunk'].includes(m.kind))return;
    const key=m.id||'',p=pending.get(key);
    if(!p&&key)return;
    if(m.kind==='chunk'){
      if(m.index===0)chunks.set(key,[]);
      const list=chunks.get(key);
      if(list&&list.length===m.index&&list.length<64)list.push(m.text);
      return;
    }
    if(p){pending.delete(key);clearTimeout(p.timer);}
    if(m.locale){ru=m.locale==='ru';document.documentElement.lang=m.locale;}
    if(m.error){chunks.delete(key);return p?p.reject(m.error):failLoad(m.error);}
    if(m.kind==='state'){
      let value=m.value;
      try{
        if(m.chunks){
          const parts=chunks.get(key);
          if(!parts||parts.length!==m.chunks)throw Error();
          value=JSON.parse(parts.join(''));
        }
        if(value.schema!==1)throw Error();
        idx=M.index(value);
      }catch{return p?p.reject('invalid_data'):failLoad('invalid_data');}
      finally{chunks.delete(key);}
      state=value;revision=m.revision;hasTree=!!m.missionNavigator;
      u.undo=m.undo;u.redo=m.redo;
      view.setAttribute('aria-busy','false');
      if(!p){
        u.scope=idx.active?'s'+state.activeSprint:'all';render();
        if(!bound&&window.jdeLinks){bound=true;window.jdeLinks.bind(host,incoming, 1);}
      }
    }
    p?.resolve(m.result);
  });
  function publish(){
    if(!hasTree)return;
    const saved=idx.views.find(v=>v.mode===u.mode&&v.scope===u.scope&&Object.keys(u.filters).every(k=>v.filters[k]===u.filters[k]));
    const active=u.mode==='overview'?'overview':u.mode==='focus'?'task:'+u.last:saved?'view:'+saved.id:u.scope;
    const nav=M.navigation(idx,t,u.scope,active,u.folded);
    const tree=JSON.stringify(nav);
    if(tree===lastTree)return;
    routes=nav.routes;lastTree=tree;
    host.postMessage({action:'mission_navigator',revision:++navRevision,rows:nav.rows});
  }
  function api(){
    return {get state(){return state;},hasTree,t,id:x=>state.prefix+'-'+x.id,icon:MissionIcons,notify,mutate,error:()=>error,restore,action,open,show,create,
      back:()=>action(u.origin),next:()=>{
        let list=filtered.filter(x=>idx.tasks.has(x.id)&&!idx.tasks.get(x.id).archived);
        if(list.length<2||!list.some(x=>x.id===u.last))list=idx.live;
        if(list.length)open(list[(list.findIndex(x=>x.id===u.last)+1)%list.length].id);
      },
      branch:x=>D.branch(api(),x),propose,linked,confirm:message=>D.confirm(api(),message),
      gitInfo:()=>request('gitInfo'),readFile:path=>request('read',{path}),
      openFile:path=>host.postMessage({action:'mission_open_file',path})};
  }
  function results(){
    const root=$('results');
    if(!root)return;
    filtered=M.filter(idx,state,u.scope,u.filters);
    root.innerHTML=views.results(filtered);
  }
  function render(preserve=false){
    if(!state)return;
    cancelAnimationFrame(requestFrame);
    const scroll=preserve?Array.from(view.querySelectorAll('.pile,.board,.dashboard,.list-area,.md-scroll'),x=>[x.scrollLeft,x.scrollTop]):[];
    if(u.mode==='focus'&&!idx.tasks.has(u.last))u.mode=u.origin;
    if((/^s\d+$/.test(u.scope)&&u.scope!=='s0'&&!idx.sprints.has(Number(u.scope.slice(1))))||
        (/^l\d+$/.test(u.scope)&&!idx.labels.has(Number(u.scope.slice(1)))))reset('all');
    views=V.build(api(),idx,u);
    toolbar.innerHTML=views.toolbar();
    view.dataset.mode=u.mode;
    if(u.mode==='focus')MissionDetail.focus(api(),view,idx.tasks.get(u.last));
    else if(u.mode==='overview'){view.innerHTML=views.home();filtered=idx.queue;}
    else{view.innerHTML=views.tools();results();}
    if(unlinked.size)refreshRecovery();
    if(scroll.length)view.querySelectorAll('.pile,.board,.dashboard,.list-area,.md-scroll').forEach((x,i)=>{if(scroll[i])x.scrollTo(...scroll[i]);});
    publish();
  }
  function reset(scope){
    u.scope=scope;u.checked.clear();u.filters=fresh();u.limit=80;u.filterOpen=false;
  }
  function show(scope,mode){
    reset(scope);
    u.mode=mode||(['today','tomorrow','archive','completed','starred','blocked'].includes(scope)?'list':'board');
    render();
  }
  function open(key){
    if(!idx.tasks.has(key))return;
    if(u.mode!=='focus')u.origin=u.mode;
    u.mode='focus';u.last=key;render();
  }
  function create(overrides={}){
    const defaults={};
    if(u.mode!=='overview'&&u.mode!=='focus'){
      if(/^s\d+$/.test(u.scope)&&!idx.sprints.get(Number(u.scope.slice(1)))?.closed)defaults.sprint=Number(u.scope.slice(1));
      if(/^l\d+$/.test(u.scope))defaults.labels=[Number(u.scope.slice(1))];
      if(u.scope==='today')defaults.due=idx.now;
      if(u.scope==='tomorrow')defaults.due=M.iso(M.day(idx.now)+1);
      if(u.scope==='starred')defaults.favorite=true;
      if(u.filters.label)defaults.labels=[...new Set([...(defaults.labels||[]),Number(u.filters.label)])];
      if(u.filters.status)defaults.status=u.filters.status;
      if(u.filters.priority!=='')defaults.priority=Number(u.filters.priority);
    }
    MissionDetail.edit(api(),null,{...defaults,...overrides});
  }
  function action(target){
    const [cmd,key]=target.split(':'),num=Number(key);
    if(cmd==='retry')return host.postMessage({action:'ready'});
    if(!state)return;
    switch(cmd){
      case 'focus':{
        const first=idx.tasks.get(u.last)||filtered[0]||idx.queue[0]||idx.live[0];
        if(first)open(first.id);else create();
        break;
      }
      case 'overview':case 'board':case 'list':
        if(u.mode==='overview'&&cmd!=='overview')reset(idx.active?'s'+idx.active.id:'all');
        u.mode=cmd;u.checked.clear();render();break;
      case 'search': show('all','list');$('find').focus();break;
      case 'open':open(num);break;
      case 'edit':MissionDetail.edit(api(),idx.tasks.get(num));break;
      case 'add':create({status:key});break;
      case 'new':create();break;
      case 'plan':create({due:key==='today'?idx.now:M.iso(M.day(idx.now)+1)});break;
      case 'show':show(key);break;
      case 'archive':case 'all':show(cmd,'list');break;
      case 'newSprint':D.sprint(api());break;
      case 'sprint':D.sprint(api(),idx.sprints.get(num));break;
      case 'sprints':D.sprints(api());break;
      case 'labels':D.labels(api());break;
      case 'activity':case 'history':D.history(api(),views);break;
      case 'settings':D.settings(api());break;
      case 'views':D.library(api(),u,'view');break;
      case 'view':{
        const saved=idx.views.find(x=>x.id===num);
        if(!saved)break;
        reset(saved.scope);
        u.filters={...saved.filters};u.mode=saved.mode;
        u.filterOpen=!!(u.filters.label||u.filters.status||u.filters.priority||u.filters.blocked||u.filters.sort);
        render();break;
      }
      case 'templates':case 'template':D.library(api(),u,'template',idx.tasks.get(num));break;
      case 'linear':MissionLinear.show(api());break;
      case 'import':D.transfer(api(),true);break;
      case 'export':{
        const body=JSON.stringify(state);
        if(new TextEncoder().encode(JSON.stringify(body)).length>800000)D.transfer(api(),false);
        else host.postMessage({action:'export',name:'Mission-'+state.prefix+'.json',body});
        break;
      }
      case 'reload':case 'undo':case 'redo':if(cmd==='reload'||u[cmd])mutate(cmd);break;
      case 'reset':reset(u.scope);render();break;
      case 'filter':u.filterOpen=!u.filterOpen;render(true);break;
      case 'fold':u.folded.has(key)?u.folded.delete(key):u.folded.add(key);publish();break;
      case 'more':u.limit+=80;render(true);break;
      case 'bulk':D.bulk(api(),[...u.checked],views,u.scope==='archive');break;
      case 'clear':u.checked.clear();render(true);break;
      case 'toggleAll':{
        const ids=filtered.slice(0,Math.min(u.limit,1000)).map(x=>x.id);
        u.checked=ids.every(k=>u.checked.has(k))?new Set():new Set(ids);
        render(true);break;
      }
    }
  }
  function click(e){
    const el=e.target.closest('[data-do]');
    if(el)action(el.dataset.do);
    else if(e.target.closest('.ticket')&&!drag)open(Number(e.target.closest('.ticket').dataset.ticket));
  }
  toolbar.onclick=click;
  view.onclick=click;
  view.oninput=e=>{
    if(e.target.id!=='find')return;
    u.filters.query=e.target.value;u.limit=80;u.checked.clear();
    cancelAnimationFrame(requestFrame);requestFrame=requestAnimationFrame(()=>{results();publish();});
  };
  view.onchange=e=>{
    const el=e.target;
    if(el.id==='scope')return show(el.value,u.mode);
    if(el.dataset.filter){
      u.filters[el.dataset.filter]=el.type==='checkbox'?el.checked:el.value;
      u.checked.clear();u.limit=80;render();
      view.querySelector('[data-filter="'+el.dataset.filter+'"]')?.focus();
    }
    if(el.dataset.select){
      const key=Number(el.dataset.select);
      if(el.checked&&u.checked.size>=1000){el.checked=false;return notify(t('Select up to 1,000 tasks','Можно выбрать до 1000 задач'));}
      if(el.checked)u.checked.add(key);else u.checked.delete(key);
      render(true);
      view.querySelector('[data-select="'+key+'"]')?.focus({preventScroll:true});
    }
  };
  function endDrag(){
    drag=0;
    view.querySelectorAll('.dragging,.target,.before').forEach(x=>x.classList.remove('dragging','target','before'));
  }
  view.ondragstart=e=>{
    const el=e.target.closest('[data-ticket]');
    if(!el||!el.draggable)return;
    drag=Number(el.dataset.ticket);
    e.dataTransfer.setData('text/plain',api().id(idx.tasks.get(drag)));
    e.dataTransfer.effectAllowed='move';el.classList.add('dragging');
  };
  view.ondragend=endDrag;
  view.ondragover=e=>{
    const lane=e.target.closest('.lane');
    if(!drag||!lane)return;
    e.preventDefault();
    view.querySelectorAll('.target,.before').forEach(x=>x.classList.remove('target','before'));
    lane.classList.add('target');
    if(!u.filters.sort){
      const before=Array.from(lane.querySelectorAll('.ticket:not(.dragging)')).find(el=>{
        const b=el.getBoundingClientRect();return e.clientY<b.top+b.height/2;
      });
      before?.classList.add('before');
    }
  };
  view.ondrop=e=>{
    const lane=e.target.closest('.lane');
    if(!drag||!lane)return;
    e.preventDefault();
    const status=lane.dataset.stage,key=drag,before=Number(lane.querySelector('.before')?.dataset.ticket||0);
    endDrag();
    if(u.filters.sort&&idx.tasks.get(key).status===status)return notify(t('Choose manual order first.','Выберите ручную сортировку.'));
    mutate('move',{id:key,status,before});
  };
  window.addEventListener('keydown',e=>{
    if(!state||e.isComposing||document.querySelector('dialog[open]'))return;
    if(e.target.closest('input,textarea,select,[contenteditable]')){
      if(e.key==='Escape'&&e.target.id==='find'){u.filters.query='';u.checked.clear();e.target.value='';results();publish();e.target.blur();}
      return;
    }
    if((e.metaKey||e.ctrlKey)&&e.code==='KeyZ'){e.preventDefault();return action(e.shiftKey?'redo':'undo');}
    if(e.altKey||e.metaKey||e.ctrlKey)return;
    if(e.code==='KeyN'){e.preventDefault();create();}
    if(e.code==='Slash'){e.preventDefault();if($('find'))$('find').focus();else action('search');}
    if(e.key==='Escape'&&u.mode==='focus')action(u.origin);
    if(e.key==='Escape'&&u.checked.size)action('clear');
  });
  window.addEventListener('focus',()=>{
    if(state&&idx.now!==M.today()&&!document.querySelector('dialog[open]')){idx=M.index(state);render(true);}
  });
  host.postMessage({action:'ready'});
})();
