// Calendar days are local for scheduling. Date arithmetic uses whole UTC days
// so the progress graph does not gain or lose a tick across a DST boundary.
const MissionModel = (() => {
  'use strict';
  const phases=['todo','doing','review','done','canceled'];
  const open=x=>x.status!=='done' && x.status!=='canceled' && !x.archived;
  const day=date=>Math.floor(Date.parse(date+'T00:00:00Z')/86400000);
  const iso=n=>new Date(n*86400000).toISOString().slice(0,10);
  const encoder=new TextEncoder();
  const bytes=text=>encoder.encode(text).length;
  // Keep the existing primary branch and commit fields useful. Extra branches
  // are references, never replacements for the task's current branch.
  function withLink(task,link){
    const {source,type,id}=link, resources=task?.resources||[];
    if(resources.some(x=>x.source===source&&x.type===type&&x.id===id))return null;
    if(source==='apollo'&&type==='branch'){
      if(task?.branch===id)return null;
      if(!task?.branch)return {branch:id};
    }
    if(source==='apollo'&&type==='commit'){
      const commits=task?.commits||[];
      if(commits.some(x=>x.toLowerCase()===id.toLowerCase()))return null;
      return {commits:[...commits,id.toLowerCase()]};
    }
    return {resources:[...resources,link]};
  }
  function today(d=new Date()){
    return iso(Math.floor(Date.UTC(d.getFullYear(),d.getMonth(),d.getDate())/86400000));
  }
  function index(state,now=today()){
    const tasks=new Map(state.tasks.map(x=>[x.id,x]));
    const labels=new Map(state.labels.map(x=>[x.id,x]));
    const sprints=new Map(state.sprints.map(x=>[x.id,x]));
    const active=sprints.get(state.activeSprint);
    const live=state.tasks.filter(x=>!x.archived);
    const blocked=x=>x.blockedBy.some(id=>tasks.has(id)&&open(tasks.get(id)));
    const buckets=new Map();
    const add=(name,x)=>{
      if(!buckets.has(name)) buckets.set(name,[]);
      buckets.get(name).push(x);
    };
    const tomorrow=iso(day(now)+1);
    for (const x of state.tasks){
      if(x.archived){add('archive',x);continue;}
      add('all',x);
      add('s'+x.sprint,x);
      if(x.favorite) add('starred',x);
      if(!open(x)) add('completed',x);
      else if(x.due && x.due<=now || x.status==='doing' && !x.due) add('today',x);
      else if(x.due===tomorrow) add('tomorrow',x);
      if(blocked(x)) add('blocked',x);
      for(const l of x.labels) add('l'+l,x);
    }
    const get=k=>buckets.get(k)||[];
    // The host sends a fresh snapshot after each mutation, undo, reload and
    // import. Keep the lazy cache on that snapshot's index, never on a task or
    // in the board that gets serialized. Filter-only changes reuse it.
    const searchText=new Map();
    const prefix=state.prefix.toLowerCase()+'-';
    function searchable(x){
      let text=searchText.get(x);
      if(text!==undefined)return text;
      text=prefix+x.id+' '+x.title+' '+x.description+' '+x.branch;
      for(const path of x.files)text+=' '+path;
      for(const hash of x.commits)text+=' '+hash;
      if(x.resources)for(const r of x.resources)text+=' '+r.source+' '+r.label;
      for(const id of x.labels)text+=' '+(labels.get(id)?.name||'');
      for(const step of x.steps)text+=' '+step.text;
      for(const comment of x.comments)text+=' '+comment.text;
      text=text.toLowerCase();
      searchText.set(x,text);
      return text;
    }
    const rank=x=>(blocked(x)?100:0)+(x.status==='doing'?0:x.status==='review'?10:20)-x.priority;
    const queue=live.filter(open).sort((a,b)=>rank(a)-rank(b)||(a.due||'z').localeCompare(b.due||'z'));
    return {tasks,labels,sprints,active,now,live,blocked,get,queue,searchable,views:state.views||[]};
  }
  function filter(idx,state,scope,f){
    const terms=f.query.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const results=[],exact=[];
    const query=!f.sort&&terms.length?terms.join(' '):'';
    const prefix=state.prefix.toLowerCase()+'-';
    rows: for(const x of idx.get(scope)){
      if(f.status && f.status!==x.status || f.priority!=='' && Number(f.priority)!==x.priority ||
        f.label && !x.labels.includes(Number(f.label)) || f.blocked && !idx.blocked(x)) continue;
      if(terms.length){
        const text=idx.searchable(x);
        for(const term of terms)if(!text.includes(term))continue rows;
        if(query&&(x.title.toLowerCase()===query||prefix+x.id===query)){exact.push(x);continue;}
      }
      results.push(x);
    }
    if(f.sort==='priority') results.sort((a,b)=>b.priority-a.priority);
    if(f.sort==='due') results.sort((a,b)=>(a.due||'z').localeCompare(b.due||'z'));
    if(f.sort==='updated') results.sort((a,b)=>b.updated-a.updated);
    return exact.length?exact.concat(results):results;
  }
  function progress(tasks){
    const counts={todo:0,doing:0,review:0,done:0,canceled:0};
    let points=0,earned=0;
    for(const x of tasks){
      counts[x.status]++;
      if(x.status!=='canceled') points+=x.estimate;
      if(x.status==='done') earned+=x.estimate;
    }
    const total=tasks.length-counts.canceled;
    return {counts,total,points,earned,percent:total?Math.round(100*counts.done/total):0};
  }
  // Walk back the recorded changes to include work added or moved mid-sprint.
  // The chart stops at the retention boundary instead of inventing history.
  function remaining(state,sprint,now=today()){
    const first=day(sprint.start),last=day(sprint.end);
    const until=Math.min(day(now),last);
    const belongs=(s,status)=>Number(s)===sprint.id && !!status && !['done','canceled'].includes(status);
    let count=state.tasks.filter(x=>!x.archived&&belongs(x.sprint,x.status)).length;
    const events=state.activity.map(e=>({...e,day:day(today(new Date(e.at*1000)))})).sort((a,b)=>b.day-a.day);
    const start=events.length>=512?Math.max(first,events.at(-1).day):first;
    const stride=Math.max(1,Math.ceil((until-start)/120));
    let i=0;
    const data=[];
    const sample=d=>{
      while(i<events.length && events[i].day>d){
        const e=events[i++];
        if(e.task) count+=Number(!e.previousArchived&&belongs(e.previousSprint,e.previousStatus))-Number(!e.archived&&belongs(e.sprint,e.status));
      }
      data.push({day:d,count:Math.max(0,count)});
    };
    for(let d=until;d>start;d-=stride) sample(d);
    if(until>=start) sample(start);
    return {first,last,data:data.reverse()};
  }
  function navigation(idx,t,scope,selected,folded){
    const rows=[], routes=[];
    function add(kind,label,target,extra={},level=0){
      rows.push({kind,label,level,selected:target===selected,...extra});
      routes.push(target);
    }
    const counter=(kind,label,key)=>add(kind,label,key,{count:idx.get(key).length});
    add('overview',t('Overview','Обзор'),'overview');
    counter('today',t('Today','Сегодня'),'today');
    counter('alltasks',t('All tasks','Все задачи'),'all');
    counter('favorite',t('Favorites','Избранное'),'starred');
    if(selected.startsWith('task:')){
      const queue=[idx.tasks.get(Number(selected.slice(5))),...idx.get(scope)].filter(Boolean);
      const seen=new Set();
      add('group',t('Focus','Фокус'),'fold:focus',{expanded:!folded.has('focus')});
      if(!folded.has('focus')) for(const x of queue){
        if(seen.has(x.id)) continue;
        seen.add(x.id);
        add('task',x.title,'task:'+x.id,{status:x.status},1);
        if(seen.size>=12) break;
      }
    }
    if(idx.views.length){
      add('group',t('Saved views','Сохранённые виды'),'fold:views',{expanded:!folded.has('views')});
      if(!folded.has('views')) for(const v of idx.views) add('board',v.name,'view:'+v.id,{},1);
    }
    add('group',t('Sprints','Спринты'),'fold:sprints',{expanded:!folded.has('sprints')});
    if(!folded.has('sprints')){
      const openSprints=[...idx.sprints.values()].filter(s=>!s.closed).sort((a,b)=>Number(b===idx.active)-Number(a===idx.active));
      for(const s of openSprints.slice(0,120)){
        const key='s'+s.id;
        add('sprint',s.name,key,{live:s===idx.active,count:idx.get(key).length},1);
      }
      add('create',t('New sprint','Новый спринт'),'newSprint',{},1);
      counter('backlog',t('Backlog','Бэклог'),'s0');
      counter('completed',t('Completed','Завершённые'),'completed');
      add('more',t('All sprints','Все спринты'),'sprints',{},1);
    }
    add('group',t('Labels','Метки'),'fold:labels',{expanded:!folded.has('labels')});
    if(!folded.has('labels')){
      for(const l of idx.labels.values()){
        const key='l'+l.id;
        add('label',l.name,key,{color:l.color,count:idx.get(key).length},1);
      }
      add('create',t('Edit labels','Настроить метки'),'labels',{},1);
    }
    return {rows,routes};
  }
  return {index,filter,navigation,progress,remaining,withLink,open,day,today,iso,phases,bytes};
})();
if(typeof module==='object') module.exports=MissionModel;
