// Render the editor area only. JDE owns the activity bar, task tree and tab.
const MissionViews = (() => {
  'use strict';
  const M=MissionModel,icon=MissionIcons;
  const esc=s=>String(s??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
  const join=(items,fn)=>items.map(fn).join('');
  const option=(value,title,current)=>'<option value="'+esc(value)+'"'+(String(value)===String(current)?' selected':'')+'>'+esc(title)+'</option>';
  const btn=(action,glyph,label,cls='',text='',attrs='')=>'<button type="button" data-do="'+action+'" title="'+esc(label)+'" aria-label="'+esc(label)+'" class="'+cls+'" '+attrs+'>'+(glyph?icon(glyph):'')+(text?'<span>'+esc(text)+'</span>':'')+'</button>';
  const count=n=>'<small class="count">'+n+'</small>';
  const circle=s=>'<i class="phase '+s+'">'+(s==='done'?icon('check'):s==='canceled'?icon('close'):'')+'</i>';
  const dot=s=>'<i class="dot '+s+'"></i>';
  const menu=(key,title,items,selected)=>'<select data-filter="'+key+'" aria-label="'+esc(title)+'">'+join(items,([key,text])=>option(key,text,selected))+'</select>';
  const stages=t=>({todo:t('To do','К выполнению'),doing:t('In progress','В работе'),review:t('In review','На проверке'),done:t('Done','Готово'),canceled:t('Canceled','Отменено')});
  const priorities=t=>[t('No priority','Без приоритета'),t('Low','Низкий'),t('Medium','Средний'),t('High','Высокий'),t('Urgent','Срочный')];
  function build(api,idx,u){
    const {state,t,id}=api, stage=stages(t),priority=priorities(t);
    const rules=new Intl.PluralRules(t('en','ru'));
    const quantity=(n,one,few,many)=>n+' '+({one,few,many}[rules.select(n)]||many);
    const format=(d,opt)=>new Intl.DateTimeFormat(t('en-GB','ru-RU'),opt).format(d);
    const date=(s,opt={day:'numeric',month:'short'})=>format(new Date(s+'T12:00:00'),opt);
    const shortDate=s=>s===idx.now?t('Today','Сегодня'):M.day(s)===M.day(idx.now)+1?t('Tomorrow','Завтра'):date(s);
    const current=idx.sprints.get(Number(u.scope.slice(1)));
    const sprint=u.scope.startsWith('s')&&current;
    const filters=u.filters;
    const scopeNames={all:t('All tasks','Все задачи'),today:t('Today','Сегодня'),tomorrow:t('Tomorrow','Завтра'),starred:t('Favorites','Избранное'),s0:t('Backlog','Бэклог'),archive:t('Archive','Архив'),completed:t('Completed','Завершённые'),blocked:t('Blocked','Заблокированы')};
    const names={...scopeNames};
    state.sprints.forEach(x=>names['s'+x.id]=x.name+(x.closed?t(' · closed',' · завершён'):''));
    state.labels.forEach(x=>names['l'+x.id]=x.name);
    const pick=()=>'<select id="scope" aria-label="'+t('View','Представление')+'">'+join(Object.entries(names),([key,name])=>option(key,name,u.scope))+'</select>';
    const glyph=(a,g,title,cls='')=>btn(a,g,title,cls,title);
    const overview=u.mode==='overview';
    const nextTask=overview&&idx.queue.find(x=>!idx.blocked(x)&&(!idx.active||x.sprint===idx.active.id));
    function toolbar(){
      const tabs=[['overview','grid',t('Overview','Обзор')],['board','board',t('Board','Доска')],['list','list',t('List','Список')],['focus','focus',t('Focus','Фокус')]];
      const nav=join(tabs,([key,g,label])=>{
        if(key==='overview'&&overview&&api.hasTree)return '';
        if(key==='focus'&&!idx.live.length&&u.mode!=='focus')return '';
        return btn(key,g,label,'mode '+(u.mode===key?'active':''),label,u.mode===key?'aria-current="page"':'');
      });
      const undo=btn('undo','undo',t('Undo','Отменить'),'undo','',u.undo?'':'disabled')+btn('redo','redo',t('Redo','Повторить'),'undo','',u.redo?'':'disabled');
      return nav+'<i class="grow"></i>'+undo+btn('search','search',t('Search tasks (/)','Найти задачу (/)'))+btn('settings','settings',t('Mission settings','Настройки Mission'))+
        (state.templates?.length?btn('templates','copy',t('New from template','Создать по шаблону')):'')+
        (overview&&!nextTask?'':glyph('new','plus',t('New task','Новая задача'),overview?'new':'primary new'));
    }
    function badge(l){
      return l?'<span class="chip" style="--label:'+l.color+'">'+esc(l.name)+'</span>':'';
    }
    function signal(x){
      return '<span title="'+priority[x.priority]+'" aria-label="'+priority[x.priority]+'" class="priority p'+x.priority+'"><i></i><i></i><i></i></span>';
    }
    function due(x){
      return !x.due?'':'<span class="deadline '+(M.open(x)&&x.due<=idx.now?(x.due===idx.now?'now':'late'):'')+'">'+icon('calendar')+esc(shortDate(x.due))+'</span>';
    }
    function labels(x,n=1){
      return join(x.labels.slice(0,n),l=>badge(idx.labels.get(l)))+(x.labels.length>n?'<small>+'+(x.labels.length-n)+'</small>':'');
    }
    function line(x,detail=false){
      const selected=u.checked.has(x.id);
      const check=detail?'<input class="rowcheck" type="checkbox" data-select="'+x.id+'" aria-label="'+t('Select ','Выбрать ')+id(x)+'" '+(selected?'checked':'')+'>':'';
      const end=detail?'<span class="row-status">'+stage[x.status]+'</span>'+due(x):'';
      return '<div class="task-row '+(selected?'chosen':'')+'">'+check+'<button class="line" data-do="open:'+x.id+'">'+circle(x.status)+'<code>'+id(x)+'</code><span class="task-name">'+esc(x.title)+'</span>'+
        (idx.blocked(x)?icon('lock'):'')+(x.favorite?'<i class="gold">'+icon('star-full')+'</i>':'')+labels(x)+end+signal(x)+'</button>'+
        (detail?btn('edit:'+x.id,'edit',t('Edit','Изменить'),'rowedit'):'')+'</div>';
    }
    function activity(e){
      const labels={create:t('Created','Создана'),update:t('Updated','Изменена'),move:t('Moved','Перемещена'),archive:t('Archive changed','Изменён архив'),delete:t('Deleted','Удалена'),bulk:t('Updated','Изменена'),comment:t('Comment','Комментарий'),removeComment:t('Comment removed','Удалён комментарий'),sprint:t('Sprint saved','Спринт сохранён'),activate:t('Sprint started','Начат спринт'),close:t('Sprint closed','Спринт завершён'),settings:t('Project settings','Параметры проекта'),label:t('Label saved','Метка сохранена'),deleteLabel:t('Label removed','Метка удалена')};
      Object.assign(labels,{view:t('View saved','Вид сохранён'),deleteView:t('View removed','Вид удалён'),
        template:t('Template saved','Шаблон сохранён'),deleteTemplate:t('Template removed','Шаблон удалён')});
      const completed=e.status==='done' && e.previousStatus!=='done';
      const task=idx.tasks.get(e.task),d=new Date(e.at*1000);
      return '<button class="event" '+(task?'data-do="open:'+task.id+'"':'disabled')+'><i>'+icon(completed?'check':e.kind==='comment'?'comment':e.task?'checklist':'flag')+'</i><span>'+
        esc(completed?t('Completed','Завершена'):labels[e.kind]||t('Updated','Изменено'))+(e.task?' <code>'+id({id:e.task})+'</code>':'')+'</span><time>'+esc(M.today(d)===idx.now?format(d,{hour:'2-digit',minute:'2-digit'}):date(M.today(d)))+'</time></button>';
    }
    function chart(s){
      const {first,last,data}=M.remaining(state,s,idx.now);
      if(!data.length) return '<p class="hint">'+t('The chart starts on ','Начало графика ')+esc(date(s.start))+'</p>';
      const max=Math.max(1,...data.map(p=>p.count));
      const high=Math.ceil(max/3)*3;
      const x=d=>36+342*(d-first)/Math.max(1,last-first),y=n=>116-96*n/high;
      const points=data.map(p=>x(p.day)+','+y(p.count)).join(' '),end=data.at(-1);
      const grid=join([0,1,2,3],n=>'<path class="grid" d="M36 '+y(n*high/3)+'H378"/><text x="24" text-anchor="end" y="'+(y(n*high/3)+4)+'">'+n*high/3+'</text>');
      const ticks=join(Array.from(new Set([first,Math.round((first+last)/2),last])),n=>'<text x="'+x(n)+'" y="137" text-anchor="middle">'+esc(date(M.iso(n)))+'</text>');
      return '<svg class="chart" viewBox="0 0 416 147" role="img" aria-label="'+t('Tasks remaining','Осталось задач')+' '+end.count+'"><defs><linearGradient id="shade" x1="0" x2="0" y1="0" y2="1"><stop stop-color="currentColor" stop-opacity=".22"/><stop offset="1" stop-color="currentColor" stop-opacity="0"/></linearGradient></defs>'+
        grid+ticks+'<path d="M'+x(data[0].day)+' '+y(data[0].count)+'L378 116" class="plan"/><polygon fill="url(#shade)" points="'+x(data[0].day)+',116 '+points+' '+x(end.day)+',116"/><polyline points="'+points+'" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linejoin="round"/>'+
        '<circle cx="'+x(end.day)+'" cy="'+y(end.count)+'" r="4" fill="currentColor"/><text class="value" x="'+(x(end.day)+9)+'" y="'+(y(end.count)+4)+'">'+end.count+'</text></svg>'+
        '<div class="legend"><span>'+t('Actual','Факт')+'</span><span>'+t('Plan','План')+'</span></div>';
    }
    function summary(s,tasks){
      const p=M.progress(tasks);
      const left=s?M.day(s.end)-M.day(idx.now):0;
      const when=!s?'':left<0?t('Ended ','Завершился ')+date(s.end):left===0?t('Last day','Последний день'):
        t(left===1?'1 day left':left+' days left',(rules.select(left)==='one'?'Остался ':'Осталось ')+quantity(left,'день','дня','дней'));
      if(!s&&!tasks.length)return '<section class="summary sheet-actions">'+
        glyph('linear','upload',t('Import from Linear','Импорт из Linear'),'accent')+
        glyph('import','refresh',t('Restore a backup','Восстановить из копии'))+'</section>';
      const keys=['done','review','doing','todo'];
      const bar=join(keys,k=>p.counts[k]?'<b class="'+k+'" style="flex:'+p.counts[k]+'"></b>':'');
      return '<section class="summary"><div class="section-head"><h2>'+(s?t('Sprint progress','Прогресс спринта'):t('Project progress','Прогресс проекта'))+'</h2><span>'+p.counts.done+t(' of ',' из ')+p.total+(p.points?' · '+p.earned+'/'+p.points+t(' points',' баллов'):'')+'</span><i class="grow"></i>'+
        (when?'<span class="time">'+icon('clock')+esc(when)+'</span>':'')+'<strong>'+p.percent+'%</strong></div><div class="progress">'+bar+'</div><div class="key">'+join(keys,k=>'<span>'+dot(k)+stage[k]+' <b>'+p.counts[k]+'</b></span>')+'</div></section>';
    }
    function home(){
      const s=idx.active,scope=s?'s'+s.id:'all',tasks=idx.get(scope);
      const next=nextTask;
      const lead=s?s.name+'   ·   '+date(s.start)+' – '+date(s.end):state.name;
      const title=s?s.goal.split('\n')[0]||s.name:t('Mission control','Центр полёта');
      const subtitle=s?s.goal.split('\n').slice(1).join(' '):t('Keep your tasks, branches and files together in this project.','Задачи, ветки и файлы проекта в одном месте.');
      const hero='<section class="hero"><div class="space-art"></div><div class="flight"><div class="lead">'+dot('done')+esc(lead)+'</div><h1 title="'+esc(title)+'">'+esc(title)+'</h1>'+
        (subtitle?'<p>'+esc(subtitle)+'</p>':'')+'<div class="cta">'+(next?glyph('open:'+next.id,'play',t('Continue ','Продолжить ')+id(next),'primary'):glyph('new','plus',t('Add a task','Добавить задачу'),'primary'))+
        (s?glyph('show:'+scope,'board',t('View board','К доске'),'outline'):glyph('newSprint','flag',t('Create sprint','Создать спринт'),'outline'))+
        (s?btn('sprint:'+s.id,'more',t('Manage sprint','Управление спринтом')):'')+'</div></div></section>';
      const agenda=key=>idx.get(key).length?join(idx.get(key).slice(0,6),x=>line(x))+(idx.get(key).length>6?glyph('show:'+key,'chevron-right',t('Show all','Показать все')):''):
        '<div class="empty-row">'+icon('calendar')+t('No tasks scheduled','На этот день задач нет')+btn('plan:'+key,'plus',key==='today'?t('Schedule for today','Запланировать на сегодня'):t('Schedule for tomorrow','Запланировать на завтра'))+'</div>';
      const right=s?'<h2>'+t('Remaining tasks','Осталось задач')+'</h2>'+chart(s):'<h2>'+t('Sprints','Спринты')+'</h2><p class="hint">'+t('Set a goal and dates to start tracking progress.','Выберите цель и даты, чтобы следить за прогрессом.')+'</p>'+glyph('sprints','flag',t('Plan sprint','Планирование спринта'),'outline');
      return '<div class="dashboard">'+hero+'<div class="dashboard-body">'+summary(s,tasks)+'<div class="overview-grid"><section class="agenda"><div class="section-head"><h2>'+t('Today','Сегодня')+'</h2>'+count(idx.get('today').length)+'<i class="grow"></i>'+date(idx.now,{weekday:'long',month:'long',day:'numeric'})+'</div>'+
        agenda('today')+'<div class="section-head next"><h3>'+t('Tomorrow','Завтра')+'</h3><i class="grow"></i>'+glyph('all','chevron-right',t('All tasks','Все задачи'),'accent')+'</div>'+agenda('tomorrow')+'</section><aside>'+right+
        '<div class="activity"><h3>'+t('Recent activity','Недавние события')+'</h3>'+(state.activity.length?join(state.activity.slice(0,6),activity):'<p class="hint">'+t('Your first change will appear here.','Здесь появится первое изменение.')+'</p>')+
        (state.activity.length>6?glyph('activity','clock',t('History','История'),'accent'):'')+'</div></aside></div></div></div>';
    }
    function card(x){
      const key=id(x),done=x.steps.filter(s=>s.done).length;
      const detail=x.steps.length?'<span>'+icon('checklist')+done+'/'+x.steps.length+'</span>':'';
      const footer=x.branch?icon('branch')+'<code>'+esc(x.branch)+'</code>':x.commits.length?icon('commit')+esc(x.commits[0].slice(0,8)):
        x.files.length?icon('file')+'<span>'+esc(x.files[0])+'</span>':'';
      const blocked=idx.blocked(x);
      return '<article class="ticket '+x.status+(x.id===u.last?' picked':'')+'" data-ticket="'+x.id+'" draggable="'+!x.archived+'">'+
        '<div class="ticket-head"><code>'+key+'</code>'+(x.favorite?'<i class="gold">'+icon('star-full')+'</i>':'')+'<i class="grow"></i>'+
        (blocked?'<i class="late" title="'+scopeNames.blocked+'">'+icon('lock')+'</i>':'')+(x.estimate?'<small>'+x.estimate+t(' pts',' б.')+'</small>':'')+
        (x.status==='done'?icon('check'):signal(x))+btn('edit:'+x.id,'more',t('Edit task','Изменить задачу'),'quick')+'</div>'+
        '<button class="ticket-title" data-do="open:'+x.id+'">'+esc(x.title)+'</button>'+
        '<div class="meta">'+labels(x,2)+'<i class="grow"></i>'+detail+due(x)+'</div>'+
        (footer?'<div class="links">'+footer+icon('chevron-right')+'</div>':'')+'</article>';
    }
    function tools(){
      const label=t('Find a task','Найти задачу');
      const extra=filters.priority!==''||filters.status||filters.label||filters.blocked||filters.sort;
      const selects=menu('status',t('Status','Статус'),[['',t('All statuses','Все статусы')],...Object.entries(stage)],filters.status)+
        menu('priority',t('Priority','Приоритет'),[['',t('All priorities','Все приоритеты')],...priority.map((x,i)=>[i,x])],filters.priority)+
        menu('label',t('Label','Метка'),[['',t('All labels','Все метки')],...state.labels.map(l=>[l.id,l.name])],filters.label)+
        menu('sort',t('Sort','Сортировка'),[['',t('Manual order','Вручную')],['priority',t('By priority','По приоритету')],['due',t('Due date','По сроку')],['updated',t('Updated','По обновлению')]],filters.sort)+
        '<label><input type="checkbox" data-filter="blocked" '+(filters.blocked?'checked':'')+'>'+scopeNames.blocked+'</label>'+btn('reset','close',t('Clear','Сбросить'));
      const p=M.progress(idx.get(u.scope));
      return '<div class="tools">'+pick()+(sprint?'<span class="range">'+icon('calendar')+esc(date(sprint.start)+' – '+date(sprint.end))+'</span><span class="tiny-progress"><i style="width:'+p.percent+'%"></i></span><span>'+p.counts.done+'/'+p.total+'</span>'+btn('sprint:'+sprint.id,'more',t('Manage sprint','Управление спринтом')):'')+
        '<i class="grow"></i><label class="search">'+icon('search')+'<input type="search" id="find" aria-label="'+label+'" placeholder="'+label+'" value="'+esc(filters.query)+'"></label>'+
        glyph('filter','filter',t('Filter','Фильтр'),extra||u.filterOpen?'active':'')+btn('views','bookmark',t('Saved views','Сохранённые виды'))+btn('sprints','flag',t('Sprints','Спринты'))+btn('labels','tag',t('Labels','Метки'))+'</div>'+
        (u.filterOpen?'<div class="filters">'+selects+'</div>':'')+'<section id="results"></section>';
    }
    function results(data){
      const add=t('Add task','Добавить задачу');
      const allow=!sprint?.closed && u.scope!=='archive';
      const qty=idx.get(u.scope).length;
      if(!data.length && qty) return '<div class="no-match">'+icon('search')+'<h2>'+t('No matches','Задачи не найдены')+'</h2>'+glyph('reset','refresh',t('Clear filters','Сбросить фильтры'),'outline')+'</div>';
      if(u.mode==='list'){
        const all=data.length>0&&data.slice(0,Math.min(u.limit,1000)).every(x=>u.checked.has(x.id));
        const bulk=btn('toggleAll',all?'close':'checklist',t('Select visible tasks','Выбрать видимые задачи'))+
          '<span>'+t(data.length+(data.length===1?' task':' tasks'),quantity(data.length,'задача','задачи','задач'))+'</span><i class="grow"></i>'+
          (u.checked.size?glyph('bulk','edit',t('Edit selected','Изменить выбранные')+' ('+u.checked.size+')','active')+btn('clear','close',t('Deselect','Снять выделение')):'');
        return '<div class="list-area"><header class="bulk">'+bulk+'</header>'+join(data.slice(0,u.limit),x=>line(x,true))+
         (data.length>u.limit?glyph('more','chevron-down',t('Show more','Показать ещё'),'accent'):'')+
         (!data.length?'<p class="hint">'+t('No tasks in this view','Здесь пока нет задач')+'</p>':'')+'</div>';
      }
      const visible=M.phases.filter(s=>s!=='canceled'||data.some(x=>x.status===s));
      return '<div class="board" style="--columns:'+visible.length+'">'+join(visible,s=>{
        const items=data.filter(x=>x.status===s);
        return '<section class="lane" data-stage="'+s+'"><header>'+circle(s)+'<strong>'+stage[s]+'</strong>'+count(items.length)+'<i class="grow"></i>'+
          (allow?btn('add:'+s,'plus',add+' · '+stage[s]):'')+'</header><div class="pile">'+join(items.slice(0,u.limit),card)+
          (items.length>u.limit?glyph('more','chevron-down',t('Show more','Показать ещё'),'accent'):'')+'</div></section>';
      })+'</div>';
    }
    return {toolbar,home,tools,results,activity,stage,priority,scopeNames};
  }
  return {build,option,esc,btn};
})();
