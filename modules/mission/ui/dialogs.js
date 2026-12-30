const MissionDialogs = (() => {
  'use strict';
  const {esc,option,btn}=MissionViews, M=MissionModel;
  const button=(action,icon,text,style='')=>btn(action,icon,text,style,text);
  const field=(title,content)=>'<label class="field"><span>'+esc(title)+'</span>'+content+'</label>';
  const input=(key,value,extra='')=>'<input name="'+key+'" value="'+esc(value)+'" '+extra+'>';
  function dialog(api,title,body,save='',submit=null,actions={}){
    const {t}=api;
    const box=document.createElement('dialog');
    box.className='sheet';
    box.setAttribute('aria-label',title);
    box.innerHTML='<form><header><h2>'+esc(title)+'</h2>'+btn('dismiss','close',t('Close','Закрыть'))+'</header><section>'+body+'</section>'+
      '<p role="alert" hidden></p>'+(save?'<footer>'+button('dismiss','',t('Cancel','Отмена'))+'<button class="primary" type="submit">'+esc(save)+'</button></footer>':'')+'</form>';
    const form=box.querySelector('form'),error=box.querySelector('[role=alert]');
    const fail=message=>{error.textContent=message;error.hidden=false;};
    // Rust bounds fields by UTF-8 bytes. Native maxlength would truncate
    // pasted text by UTF-16 code units before the user could correct it.
    const bounded=Array.from(form.querySelectorAll('[data-bytes]'));
    function checkLength(node){
      const limit=Number(node.dataset.bytes);
      const size=node.disabled?0:M.bytes(node.value);
      const warning=node.nextElementSibling;
      warning.hidden=size<=limit;
      warning.textContent=warning.hidden?'':t('UTF-8 byte limit exceeded','Превышен лимит байтов UTF-8')+' · '+size+' / '+limit;
      node.setAttribute('aria-invalid',String(!warning.hidden));
      return warning.hidden;
    }
    for(const node of bounded){
      const warning=document.createElement('small');
      warning.id='mission-limit-'+node.name;
      warning.className='field-error';
      warning.setAttribute('role','alert');
      node.setAttribute('aria-describedby',warning.id);
      node.after(warning);
      node.addEventListener('input',()=>checkLength(node));
      checkLength(node);
    }
    form.onclick=ev=>{
      const target=ev.target.closest('[data-do]');
      if(!target||form.inert) return;
      const [command,arg]=target.dataset.do.split(':');
      if(command==='dismiss') return box.close();
      if(Object.hasOwn(actions,command)) actions[command](box,arg);
    };
    box.oncancel=e=>{if(form.inert)e.preventDefault();};
    form.onsubmit=async e=>{
      e.preventDefault();
      if(!submit||form.inert)return;
      const invalid=bounded.find(node=>!checkLength(node));
      if(invalid){invalid.focus();return;}
      const data=Object.fromEntries(new FormData(form));
      form.inert=true;
      try{
        const result=await submit(data,box);
        if(result===true) box.close('ok');
        else fail(result||api.error());
      } catch {fail(t('Check the fields and try again.','Проверьте поля и повторите попытку.'));}
      finally {form.inert=false;}
    };
    box.addEventListener('close',()=>box.remove());
    document.body.append(box);
    box.showModal();
    (box.querySelector('[autofocus]')||box.querySelector('input,textarea'))?.focus();
    return box;
  }
  function confirm(api,message){
    return new Promise(resolve=>{
      const box=dialog(api,api.t('Confirm action','Подтверждение'),'<p>'+esc(message)+'</p>',api.t('Confirm','Подтвердить'),()=>true);
      box.onclose=()=>resolve(box.returnValue==='ok');
    });
  }
  function sprintOptions(api,except){
    return option(0,api.t('Backlog','Бэклог'))+api.state.sprints.filter(x=>!x.closed&&x.id!==except).map(x=>option(x.id,x.name)).join('');
  }
  function finish(api,s){
    const {state,t}=api;
    const remaining=state.tasks.filter(x=>x.sprint===s.id&&!['done','canceled'].includes(x.status)).length;
    return dialog(api,t('Close sprint','Завершить спринт'),'<h3>'+esc(s.name)+'</h3><p>'+t('Open tasks to carry over','Незакрытых задач')+' · '+remaining+'</p>'+
      field(t('Move unfinished tasks to','Куда перенести незавершённые задачи'),'<select name="carryTo">'+sprintOptions(api,s.id)+'</select>'),
      t('Close sprint','Завершить спринт'),data=>api.mutate('close',{id:s.id,carryTo:Number(data.carryTo)}));
  }
  function sprint(api,s){
    const {state,t}=api;
    const now=M.today();
    const dates='<div class="field-row">'+field(t('Start','Начало'),input('start',s?.start||now,'type="date" required'))+
      field(t('End','Окончание'),input('end',s?.end||M.iso(M.day(now)+13),'type="date" required'))+'</div>';
    if(s?.closed) return dialog(api,s.name,'<p>'+esc(s.start+' — '+s.end)+'</p><p>'+esc(s.goal)+'</p>'+button('board','board',t('View tasks','Посмотреть задачи')),'',null,{board:b=>{b.close();api.show('s'+s.id);}});
    const start=t('Make active','Сделать активным'),end=t('Close sprint','Завершить спринт');
    return dialog(api,s?t('Sprint settings','Параметры спринта'):t('New sprint','Новый спринт'),
      field(t('Name','Название'),input('name',s?.name||'','required data-bytes="128" autofocus'))+
      field(t('Goal','Цель'),'<textarea name="goal" rows="3" data-bytes="4096">'+esc(s?.goal)+'</textarea>')+dates+
      (s?'<div class="sheet-actions">'+(state.activeSprint===s.id?'':button('activate','play',start))+button('finish','check',end)+'</div>':''),
      t('Save','Сохранить'),data=>data.start>data.end?t('Check sprint dates.','Проверьте даты спринта.'):api.mutate('sprint',s?{...data,id:s.id}:data),{
        activate:async b=>{if(await api.mutate('activate',{id:s.id}))b.close();},
        finish:b=>{b.close();finish(api,s);}
      });
  }
  function sprints(api){
    const {state,t}=api;
    const list=[...state.sprints].sort((a,b)=>Number(a.closed)-Number(b.closed)||b.start.localeCompare(a.start));
    return dialog(api,t('Sprints','Спринты'),button('newSprint','plus',t('New sprint','Новый спринт'),'active')+
      list.map(s=>'<div class="record">'+button('open:'+s.id,s.closed?'check':s.id===state.activeSprint?'play':'flag',s.name)+
      '<code>'+esc(s.start)+' — '+esc(s.end)+'</code>'+btn('edit:'+s.id,s.closed?'more':'edit',t('Details','Подробнее'))+'</div>').join(''),'',null,{
        open:(box,key)=>{box.close();api.show('s'+key);},newSprint:box=>{box.close();sprint(api);},
        edit:(box,key)=>{box.close();sprint(api,state.sprints.find(x=>x.id===Number(key)));}
      });
  }
  function labels(api,selected){
    const {state,t}=api;
    const palette=['#86c9ff','#ff99ad','#c1a7fb','#7ee3d9','#ffcd81','#adca7d'];
    const color=selected?.color||palette[state.labels.length%palette.length];
    const list=state.labels.map(l=>'<div class="record"><button type="button" data-do="edit:'+l.id+'"><i style="background:'+l.color+'" class="dot"></i>'+esc(l.name)+'</button>'+
      btn('remove:'+l.id,'trash',t('Remove label','Удалить метку'))+'</div>').join('');
    return dialog(api,t('Labels','Метки'),'<div class="field-row">'+field(t('Label name','Название метки'),input('name',selected?.name,'required data-bytes="96" autofocus'))+
      field(t('Color','Цвет'),input('color',color,'type="color"'))+'</div><div class="sheet-actions">'+palette.map(c=>'<button type="button" data-do="color:'+c+'" title="'+c+'"><i class="swatch" style="background:'+c+'"></i></button>').join('')+'</div>'+list,
      selected?t('Save','Сохранить'):t('Add label','Добавить метку'),data=>api.mutate('label',selected?{...data,id:selected.id}:data),{
        edit:(b,key)=>{b.close();labels(api,state.labels.find(x=>x.id===Number(key)));},
        color:(b,c)=>{b.querySelector('[name=color]').value=c;},
        remove:async(b,key)=>{
          if(await confirm(api,t('Remove this label from every task?','Удалить метку со всех задач?')) && await api.mutate('deleteLabel',{id:Number(key)})) b.close();
        }
      });
  }
  function bulk(api,ids,views,archive){
    const {t}=api;
    const skip=option('',t('Keep unchanged','Без изменений'));
    const select=(key,title,content)=>field(title,'<select name="'+key+'">'+skip+content+'</select>');
    return dialog(api,t('Edit tasks','Изменить задачи')+' · '+ids.length,
      select('status',t('Status','Статус'),Object.entries(views.stage).map(([k,v])=>option(k,v)).join(''))+
      select('priority',t('Priority','Приоритет'),views.priority.map((v,k)=>option(k,v)).join(''))+
      select('sprint',t('Sprint','Спринт'),sprintOptions(api))+
      select('favorite',t('Favorites','Избранное'),option('yes',t('Add','Добавить'))+option('no',t('Remove','Убрать')))+
      field(t('New due date','Новый срок'),input('due','','type="date"'))+
      '<label><input type="checkbox" name="archived"> '+(archive?t('Restore','Восстановить'):t('Archive','Архивировать'))+'</label>',t('Apply','Применить'),data=>{
        const patch={};
        if(data.status)patch.status=data.status;
        if(data.priority)patch.priority=Number(data.priority);
        if(data.sprint)patch.sprint=Number(data.sprint);
        if(data.due)patch.due=data.due;
        if(data.favorite)patch.favorite=data.favorite==='yes';
        if(data.archived)patch.archived=!archive;
        return Object.keys(patch).length?api.mutate('bulk',{ids,patch}):t('Choose a change.','Выберите изменение.');
      });
  }
  function branch(api,task){
    const {t}=api;
    return dialog(api,t('Create Git branch','Создать ветку Git'),
      field(t('Branch name','Имя ветки'),input('branch','task/'+api.id(task).toLowerCase(),'required data-bytes="255" autofocus'))+
      '<p>'+t('Create a local branch at HEAD without switching. Undo only removes the link.','Ветка будет создана локально от HEAD без переключения. Отмена снимет только привязку к задаче.')+'</p>',
      t('Create and link','Создать и привязать'),data=>api.mutate('branch',{id:task.id,branch:data.branch.trim()}));
  }
  function attach(api,link,active){
    const {state,t}=api;
    const live=state.tasks.filter(x=>!x.archived);
    const selected=live.find(x=>x.id===active);
    const name=link.source[0].toUpperCase()+link.source.slice(1);
    const box=dialog(api,t('Link to a task','Связать с задачей'),
      '<p class="resource-caption"><strong>'+esc(name)+'</strong> · '+esc(link.label)+'</p>'+
      (live.length?field(t('Find a task','Найти задачу'),input('query','','type="search" autofocus autocomplete="off"')):'')+
      field(t('Task','Задача'),'<select name="task" required></select>')+
      field(t('New task title','Название новой задачи'),input('title',link.label,'data-bytes="512"')),
      t('Link','Связать'),async data=>{
        const create=data.task==='new';
        const task=state.tasks.find(x=>x.id===Number(data.task));
        if(state!==api.state||(!create&&(!task||task.archived)))return t('Reopen the link after reloading the project.','Перечитайте проект и снова откройте ссылку.');
        const patch=M.withLink(task,link);
        const id=create?state.nextId:task.id;
        if(patch&&!await api.mutate(create?'create':'update',create?{title:data.title.trim(),...patch}:{id,...patch}))return false;
        api.linked(link);
        api.open(id);
        if(!patch)api.notify(t('Already linked','Эта связь уже есть'));
        return true;
      });
    const {task,query,title}=box.querySelector('form').elements;
    function select(){
      title.required=task.value==='new';
      title.disabled=!title.required;
      title.parentElement.hidden=title.disabled;
      if(title.required){title.focus();title.select();}
    }
    function search(){
      const q=query?.value.toLowerCase().trim()||'';
      const rows=[];
      if(!q&&selected)rows.push(selected);
      for(const row of live){
        if(!q&&selected===row)continue;
        if(!q||(api.id(row)+' '+row.title).toLowerCase().includes(q))rows.push(row);
        if(rows.length>=100)break;
      }
      task.replaceChildren(...rows.map(x=>new Option(api.id(x)+' · '+x.title,String(x.id))));
      if(live.length&&!rows.length)task.add(new Option(t('No matches','Совпадений нет'),''));
      task.add(new Option(t('+ New task','+ Новая задача'),'new'));
      select();
    }
    if(query)query.oninput=search;
    task.onchange=select;
    search();
  }
  function transfer(api,restore){
    const {t,state}=api;
    const json=restore?'':JSON.stringify(state);
    const body=(restore?t('Paste a Mission JSON backup. This replaces the current project board.','Вставьте резервную копию Mission в формате JSON. Она заменит текущую доску проекта.'):
      t('Includes task text, comments and project-relative links. No file contents.','Включены задачи, комментарии и ссылки внутри проекта. Содержимое файлов не копируется.'));
    return dialog(api,restore?t('Restore backup','Восстановление'):t('Backup','Резервная копия'),
      '<p>'+body+'</p><textarea name="json" rows="10" spellcheck="false" class="json" aria-label="JSON" '+(restore?'required':'readonly')+'>'+esc(json)+'</textarea>',
      restore?t('Restore','Восстановить'):t('Select all','Выделить всё'),async(data,box)=>{
        if(!restore){box.querySelector('textarea').select();return ' ';}
        let next;
        try {next=JSON.parse(data.json);} catch{return t('Invalid JSON','Ошибка в JSON');}
        if(!next||next.schema!==1||!Array.isArray(next.tasks)) return t('Invalid backup','Неверная резервная копия');
        if(!await confirm(api,t('Replace all project tasks?','Заменить все задачи проекта?')))return t('Canceled','Отменено');
        return api.restore(JSON.stringify(next));
      });
  }
  function library(api,u,kind,task){
    const {state,t}=api, views=kind==='view';
    const items=(views?state.views:state.templates)||[];
    const title=views?t('Saved views','Сохранённые виды'):t('Task templates','Шаблоны задач');
    const canSave=views?['board','list'].includes(u.mode):!!task;
    const hint=views?(canSave?t('Save this layout, scope, filters and sorting.','Сохранятся режим, раздел, фильтры и сортировка.'):
      t('Save a view from the board or list.','Сохранить вид можно на доске или в списке.')):
      (task?t('Reuse the description, priority, points, labels and checklist.','Сохранятся описание, приоритет, баллы, метки и пункты чек-листа.'):
        t('Save any task as a template in Focus.','Шаблон можно создать из задачи в режиме «Фокус».'));
    const list=items.map(x=>'<div class="record">'+button('use:'+x.id,views?x.mode:'copy',x.name)+
      btn('remove:'+x.id,'trash',t('Remove','Удалить'))+'</div>').join('');
    const form=canSave?field(t('Name','Название'),input('name','','required data-bytes="128" autofocus')):'';
    return dialog(api,title,'<p>'+hint+'</p>'+form+list,canSave?t('Save','Сохранить'):'',async data=>{
      if(!canSave)return false;
      const name=data.name.trim();
      if(views) return api.mutate(kind,{name,scope:u.scope,mode:u.mode,filters:{...u.filters}});
      const {title,description,priority,estimate,labels,steps}=task;
      return api.mutate(kind,{name,fields:{title,description,priority,estimate,labels,steps:steps.map(({text})=>({text,done:false}))}});
    },{
      use:(b,key)=>{
        b.close();
        if(views)api.action('view:'+key);
        else api.create(items.find(x=>x.id===Number(key)).fields);
      },
      remove:async(b,key)=>{
        const item=items.find(x=>x.id===Number(key));
        if(await confirm(api,t('Remove “','Удалить «')+item.name+t('”?','»?'))&&
           await api.mutate(views?'deleteView':'deleteTemplate',{id:item.id}))b.close();
      }
    });
  }
  function settings(api){
    const {state,t}=api;
    const links=[['sprints','flag',t('Sprints','Спринты')],['labels','tag',t('Labels','Метки')],['archive','archive',t('Archive','Архив')],['history','clock',t('History','История')],['export','download',t('Export JSON','Экспорт JSON')],['import','upload',t('Restore','Восстановить')],['reload','refresh',t('Reload','Перечитать')]];
    links.splice(2,0,['views','bookmark',t('Saved views','Сохранённые виды')],['templates','copy',t('Task templates','Шаблоны задач')]);
    links.splice(-1,0,['linear','upload',t('Import Linear CSV','Импорт CSV из Linear')]);
    return dialog(api,t('Mission settings','Настройки Mission'),'<div class="field-row">'+field(t('Project','Проект'),input('name',state.name,'required data-bytes="128"'))+
      field(t('Prefix','Префикс'),input('prefix',state.prefix,'required maxlength="12" pattern="[A-Za-z][A-Za-z0-9]{0,11}"'))+'</div>'+
      '<p>'+t('Stored locally in this JDE profile for the current project. Changing the prefix renames all task IDs.','Данные хранятся локально в профиле JDE для этого проекта. Изменение префикса затронет номера всех задач.')+'</p>'+
      '<div class="sheet-actions">'+links.map(l=>button(...l)).join('')+'</div><p class="keys">'+t('N · new task     / · search     ⌘ Z · undo','N · новая задача     / · поиск     ⌘ Z · отмена')+'</p>',
      t('Save','Сохранить'),data=>api.mutate('settings',data),Object.fromEntries(links.map(([key])=>[key,b=>{b.close();api.action(key);} ])));
  }
  function history(api,views){
    return dialog(api,api.t('Activity','История'),api.state.activity.map(views.activity).join('')||api.t('No activity yet','Изменений пока нет'),'',null,{open:(b,key)=>{b.close();api.open(Number(key));}});
  }
  return {confirm,sprint,sprints,labels,bulk,branch,attach,settings,transfer,history,library};
})();
