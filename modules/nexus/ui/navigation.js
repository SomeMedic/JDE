// The native sidebar and the standalone webview use the same tree. Only display
// metadata crosses the bridge. Callbacks and database handles stay in this page.
(() => {
  'use strict';
  const pageSize=120;
  function containerDraft(data){
    const {host,port,engine,name}=data||{};
    if(!['mongodb','redis'].includes(engine)||host!=='127.0.0.1'||!Number.isInteger(port)||port<1||port>65535)return null;
    const title=typeof name==='string'&&/^[\w.-]{1,192}$/.test(name)?name:'Buran · '+port;
    return {engine:engine==='redis'?'redis':'mongo',host,port,name:title,database:engine==='redis'?'0':'',readOnly:true};
  }
  function displayLabel(product,name){
    return typeof name==='string'&&/^[\p{L}\p{N} ._·-]{1,54}$/u.test(name)?product+' · '+name:product;
  }
  function connectionLink(cfg){
    if(typeof cfg?.id!=='string'||!/^[\w.-]{1,56}$/.test(cfg.id))return null;
    return {type:'connection',id:cfg.id,label:displayLabel(cfg.engine==='mongo'?'MongoDB':'Redis',cfg.name)};
  }
  // Only saved queries have links. History names may contain the query text.
  function queryLink(entry){
    if(!Number.isSafeInteger(entry?.at)||entry.at<=0)return null;
    return {type:'query',id:String(entry.at),label:displayLabel('MongoDB',entry.name)};
  }
  // Resolve selection changes on navigation, never on ordinary redraws. A
  // user paging through another branch must be free to leave the selection.
  function reveal(state,collapsed,pages){
    collapsed.delete('server');collapsed.delete('database');
    function locate(branch,name){
      const index=state[branch].indexOf(name);
      if(index<0)return false;
      pages[branch]=Math.floor(index/pageSize)*pageSize;
      collapsed.delete(branch);
      return true;
    }
    locate('databases',state.database);
    if(state.collection&&!locate('collections',state.collection))locate('views',state.collection);
  }
  function build(state,collapsed,pages,actions,t){
    const rows=[];
    const add=(kind,label,level,run,options={})=>rows.push({kind,label,level,run,...options});
    const toggle=key=>()=>{
      if(collapsed.has(key))collapsed.delete(key);else collapsed.add(key);
      actions.redraw();
    };
    function group(kind,items,title){
      const views=kind==='views',expanded=!collapsed.has(kind);
      add(views?'views':'collections',title,2,toggle(kind),{expanded,count:items.length});
      if(expanded)page(kind,items,3,name=>{
        add(views?'view':'collection',name,3,()=>actions.select(name),{selected:state.collection===name});
      });
    }
    // Page whole branches, including database lists. No unbounded HTML or IPC
    // frames even on servers with thousands of collections.
    function page(key,items,level,append){
      const start=pages[key]<items.length?pages[key]:0;
      const step=offset=>()=>{pages[key]=offset;actions.redraw()};
      if(start)add('previous',t('Show previous','Показать предыдущие'),level,step(start-pageSize));
      items.slice(start,start+pageSize).forEach(append);
      if(start+pageSize<items.length)add('more',t('Show more','Показать ещё'),level,step(start+pageSize));
    }
    const active=state.config;
    for(const cfg of state.connections){
      const live=active?.id===cfg.id,expanded=live&&!collapsed.has('server');
      add(cfg.engine,cfg.name,0,live?toggle('server'):()=>actions.connect(cfg),
        {expanded,live,menu:()=>actions.manage(cfg)});
      if(!expanded)continue;
      if(cfg.engine==='redis'){
        add('database','DB '+cfg.database,1,()=>actions.mode('keys'),{selected:true});
        continue;
      }
      page('databases',state.databases,1,db=>{
        const current=db===state.database,open=current&&!collapsed.has('database');
        add('database',db,1,current?toggle('database'):()=>{
          collapsed.delete('database');return actions.database(db);
        },{expanded:open});
        if(open){
          group('collections',state.collections,t('Collections','Коллекции'));
          if(state.views.length)group('views',state.views,t('Views','Представления'));
        }
      });
      if(!cfg.readOnly)add('create',t('New Collection','Новая коллекция'),1,actions.create);
    }
    if(active?.engine!=='redis'){
      const expanded=!collapsed.has('saved');
      add('saved',t('Saved Queries','Мои запросы'),0,toggle('saved'),{expanded,count:state.saved.length,menu:actions.saved});
      if(expanded)page('saved',state.saved,1,v=>add('bookmark',v.name,1,actions.query(v)));
    }
    return rows;
  }
  function snapshot(rows,state,revision){
    const active=state.config;
    const line=text=>text.replace(/[\u0000-\u001f\u007f-\u009f\u2028\u2029]/g,' ');
    return {action:'nexus_navigator',revision,
      rows:rows.map(({run,menu,label,...display})=>({...display,label:line(label)})),
      engine:active?.engine||null,version:active?line(String(state.version)):'',readOnly:!!active?.readOnly};
  }
  const api={build,snapshot,reveal,containerDraft,connectionLink,queryLink};
  if(typeof module==='object'&&module.exports)module.exports=api;
  else window.NexusNavigation=api;
})();
