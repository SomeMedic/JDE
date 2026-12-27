// Pure projections shared by the workbench navigator, dispatcher and graph.
const BuranModel = (() => {
  'use strict';
  function bytes(s) {
    const m = /^([\d.]+)\s*([kmgtp]?)(i?)b$/i.exec(String(s).trim());
    return !m ? 0 : Number(m[1]) * (m[3] ? 1024 : 1000) ** ' kmgtp'.indexOf(m[2].toLowerCase());
  }
  function series(prev, data, now) {
    const next = new Map();
    for (const item of data) {
      const id=item.ID || item.Container;
      if (!id) continue;
      const last=prev.get(id), elapsed=(now - last?.time)/1000;
      const net=String(item.NetIO).split('/').reduce((n,s)=>n+bytes(s),0);
      const rate=elapsed>0 && net>=last.net ? (net-last.net)/elapsed : null;
      const sample={cpu:parseFloat(item.CPUPerc)||0,ram:bytes(String(item.MemUsage).split('/')[0]),rate};
      next.set(id,{...sample,net,time:now,points:[...(last?.points||[]).slice(-35),sample]});
    }
    return next;
  }
  function totals(containers,stats) {
    const points=[];
    for(const container of containers) {
      const row=stats.get(container.id);
      if(!row || container.state!=='running')continue;
      row.points.slice().reverse().forEach((p,i)=>{
        const total=points[i] ||= {cpu:0,ram:0,rate:null};
        total.cpu+=p.cpu;
        total.ram+=p.ram;
        if(p.rate!==null)total.rate+=p.rate;
      });
    }
    return points.reverse();
  }
  function group(containers) {
    const result=new Map();
    for(const c of containers){
      if(!result.has(c.project))result.set(c.project,[]);
      result.get(c.project).push(c);
    }
    return result;
  }
  function navigation(state,mode,project,selected,folded,t) {
    const rows=[], destinations=[];
    const add=(kind,label,go,flags={})=>{
      rows.push({kind,label:String(label).replace(/[\u0000-\u001f\u007f-\u009f]/g,' ').slice(0,220),level:0,...flags});
      destinations.push(go);
    };
    const nav=[
      ['overview','overview',t('Overview','Обзор')],
      ['containers','container',t('Containers','Контейнеры')],
      ['images','image',t('Images','Образы')],
      ['volumes','volume',t('Volumes','Тома')],
      ['networks','network',t('Networks','Сети')],
      ['builds','build',t('Builds','Сборки')],
      ['compose','compose','Compose']
    ];
    for(const [view,kind,title] of nav) {
      const count=state[view==='compose'?'projects':view]?.length;
      add(kind,title,{mode:view},{selected:mode===view && !project,...(count!=null?{count}:{})});
    }
    add('group',t('Compose Projects','Проекты Compose'),{mode:'compose'});
    const groups=group(state.containers);
    groups.delete('');
    for (const item of state.projects) if(item.Name && !groups.has(item.Name)) groups.set(item.Name,[]);
    for (const [name,items] of groups) {
      if(rows.length>=540)break;
      const expanded=!folded.has(name);
      add('project',name,{project:name},{expanded,live:items.some(c=>c.state==='running'),selected:project===name});
      if (expanded) for(const c of items) {
        if(rows.length>=540)break;
        add('container',c.service||c.name,{id:c.id},{level:1,live:c.state==='running',selected:c.id===selected});
      }
    }
    if(rows.length>=540)add('more',t('All Containers','Все контейнеры'),{mode:'containers'});
    return {rows,destinations};
  }

  // A shared bridge is membership, not evidence of traffic. A directed edge
  // requires an explicit Compose dependency inside the very same project.
  function graph(items) {
    const keys=new Map(),links=[],nodes=items.map((c,i)=>({c,i,layer:0,incoming:0,to:[]}));
    for(const node of nodes){
      const {project,service}=node.c;
      if(!project||!service)continue;
      const key=project+'\0'+service;
      if(!keys.has(key))keys.set(key,[]);
      keys.get(key).push(node);
    }
    for(const from of nodes) for(const dep of new Set(from.c.depends)){
      for(const to of keys.get(from.c.project+'\0'+dep)||[]){
        if(from===to)continue;
        links.push({from,to});
        from.to.push(to);
        to.incoming++;
      }
    }
    const queue=nodes.filter(n=>!n.incoming);
    for(let i=0;i<queue.length;i++)for(const next of queue[i].to){
      next.layer=Math.max(next.layer,queue[i].layer+1);
      if(!--next.incoming)queue.push(next);
    }
    if(!links.length)nodes.forEach((n,i)=>{n.layer=i%Math.max(1,Math.min(3,nodes.length));});
    const layers=[];
    for(const n of nodes)(layers[n.layer]??=[]).push(n);
    const height=Math.max(1,...layers.map(a=>a.length))*144+44;
    for(const column of layers)column.forEach((n,row)=>{
      n.x=n.layer*284+20;
      n.y=(height-column.length*144)/2+row*144;
    });
    return {nodes,links,width:layers.length*284,height};
  }
  return {bytes,series,totals,group,navigation,graph};
})();
if(typeof module==='object' && module.exports)module.exports=BuranModel;
