// The browser chrome is a trusted, offline module document. All remote content
// lives in separate native views. Nothing from those views becomes chrome HTML.
(() => {
  'use strict';
  const engines = {
    google: ['Google', 'https://www.google.com/search?q='],
    duckduckgo: ['DuckDuckGo', 'https://duckduckgo.com/?q='],
    bing: ['Bing', 'https://www.bing.com/search?q='],
    yandex: ['Яндекс', 'https://yandex.ru/search/?text='],
  };
  const encoder = new TextEncoder();
  const bytes = text => encoder.encode(text).length;
  function caption(value, max = 160) {
    let text = String(value ?? '').slice(0, max)
      .replace(/[\p{Cc}\p{Cs}\u202a-\u202e\u2066-\u2069]/gu, ' ').trim();
    if (bytes(text) > max) {
      let size = 0;
      text = Array.from(text).filter(c => (size += bytes(c)) <= max).join('');
    }
    return text;
  }
  function webURL(value) {
    if (typeof value !== 'string' || !value || /[\p{Cc}\\]/u.test(value)) return '';
    try {
      const url = new URL(value);
      if (!/^https?:$/.test(url.protocol) || url.username || url.password ||
          !/^(?:[a-z0-9._-]+|\[[a-f0-9:]+\])$/i.test(url.hostname) || bytes(url.href) > 4096) return '';
      return url.href;
    } catch { return ''; }
  }
  function local(host) {
    return /^(localhost|127\.\d+\.\d+\.\d+|\[::1\])$/i.test(host);
  }
  function destination(raw, engine) {
    const text = raw.trim();
    if (!text || /[\p{Cc}\p{Cs}\\]/u.test(text)) return '';
    if (/^https?:\/\//i.test(text)) return webURL(text);
    const address = text.split(/[/?#]/, 1)[0];
    if (/^[a-z][a-z\d+.-]*:/i.test(text) && !/:\d+$/.test(address)) return '';
    if (!/\s/.test(address) && (/[.:@]/.test(address) || /^localhost$/i.test(address))) {
      const url = webURL('https://' + text);
      return url && local(new URL(url).hostname) ? webURL('http://' + text) : url;
    }
    return Object.hasOwn(engines,engine) ? webURL(engines[engine][1] + encodeURIComponent(text)) : '';
  }
  function trimHistory(value) {
    // Keep an entire broker frame below the module's 170 KiB limit, including
    // UTF-8 and JSON escaping. Only the least-recent history is expendable.
    const budget = 153 * 1024;
    let total = bytes(JSON.stringify({...value, history: []}));
    if (total > budget) return false;
    const limit = Math.min(value.history.length,500);
    let i = 0;
    for (; i < limit; i++) {
      total += bytes(JSON.stringify(value.history[i])) + 1;
      if (total > budget) break;
    }
    value.history.length = i;
    return true;
  }
  function geometry(width, height, dual, phone, landscape, desktopWidth) {
    if (width < 1 || height < 1) return [];
    if (!dual && !phone) return [{w:width, h:height, scale:1}];
    const gap = Math.min(48, width * .04);
    const screens = landscape ? [[844,390]] : [[390,844]];
    if (dual) screens.unshift([desktopWidth,800]);
    const ratio = screens.reduce((sum,[w,h])=>sum+w/h,0);
    const fit = Math.floor(Math.min(height-54, (width - gap * (dual?3:2))/ratio, dual?800:screens[0][1]));
    if (fit < 12) return [];
    return screens.map(([w,h])=>({w:w*fit/h,h:fit,scale:fit/h}));
  }
  function shortcut(e) {
    if(!e.metaKey&&!e.ctrlKey)return;
    const key=e.key.toLowerCase();
    if(e.altKey)return e.metaKey&&key==='i'?'inspector':undefined;
    if(key==='tab')return e.ctrlKey?(e.shiftKey?'previous':'next'):undefined;
    if(e.shiftKey)return ({t:'restoreClosed','{':'previous','}':'next','+':'in'})[key];
    return ({l:'location',t:'new',w:'close',f:'find',r:'reload',d:'bookmark',
      '+':'in','=':'in','-':'out','0':'resetZoom','[':'back',']':'forward'})[key];
  }
  if (typeof document === 'undefined') {
    module.exports = {caption, webURL, local, destination, trimHistory, geometry, shortcut};
    return;
  }
  const api = acquireVsCodeApi();
  const post = data => api.postMessage(data);
  const $ = id => document.getElementById(id);
  const t = (en,ru) => russian ? ru : en;
  const esc = s => String(s ?? '').replaceAll('&','&amp;').replaceAll('<','&lt;')
    .replaceAll('>','&gt;').replaceAll('"','&quot;');
  const paths = {
    mission:'M8 3h8v4H8zM7 5H5v16h14V5h-2M8 14l3 3 5-6',
    back:'M20 12H4l7-7m-7 7 7 7', forward:'M4 12h16l-7-7m7 7-7 7',
    reload:'M20 11a8.25 8.25 0 1 0-1.3 6M20 4v7h-7',
    close:'M5 5l14 14M5 19 19 5', stop:'M6 6h12v12H6z',
    globe:'M21.5 12a9.5 9.5 0 1 1-19 0 9.5 9.5 0 1 1 19 0ZM2.5 12h19m-9.5-9.5c-5 4-5 15 0 19 5-4 5-15 0-19Z',
    lock:'M4 11q0-2 2-2h12q2 0 2 2v8q0 2-2 2H6q-2 0-2-2zM7 9V7a5 5 0 1 1 10 0v2m-5 5v2',
    star:'M12 2.5 15 9l7 1-5 5 1.2 7-6.2-3.5L5.8 22 7 15l-5-5 7-1Z',
    split:'M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM12 4v16',
    code:'M7 6l-5 6 5 6m10-12 5 6-5 6M14 3l-4 18',
    select:'M9.5 3.5h-4a2 2 0 0 0-2 2v4m11-6h4a2 2 0 0 1 2 2v4m-17 5v4a2 2 0 0 0 2 2h4M10 10l4 11 2.1-4.8L21 14Z',
    phone:'M8 2h8q2.5 0 2.5 2.5v15Q18.5 22 16 22H8q-2.5 0-2.5-2.5v-15Q5.5 2 8 2Zm3 17h2',
    desktop:'M4 3h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V5q0-2 2-2ZM12 17v4m-4 0h8',
    external:'M13 4h7v7M20 4l-9 9M9 5H6Q4 5 4 7v11q0 2 2 2h11q2 0 2-2v-3',
    more:'M4 12h.1m7.8 0h.1m7.9 0h.1', add:'M4 12h16M12 4v16', minus:'M4 12h16',
    search:'M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0ZM16 16l5 5',
    clock:'M21.5 12a9.5 9.5 0 1 1-19 0 9.5 9.5 0 1 1 19 0ZM12 6.5V12l4 2',
    shield:'M12 2l8 3v5c0 6-3.8 10-8 12-4.2-2-8-6-8-12V5ZM8 12l2.5 2.5L16 9',
    settings:'M3 7h4m5 0h9M3 17h9m5 0h4M12 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0ZM17 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0Z',
    server:'M3 4h18v6H3ZM3 14h18v6H3ZM6 7h.5M6 17h.5', down:'M6 9l6 6 6-6', up:'M6 15l6-6 6 6',
    warning:'M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0ZM12 7v6m0 4v-.3',
    download:'M12 3v12l-5-5m5 5 5-5M4 15v5h16v-5', home:'M3 10l9-7 9 7v11h-6v-7H9v7H3Z',
    tabs:'M4 15H3V3h13v2M8 9h13v12H8Z', trash:'M4 6h16M10 3h4M6 7l1 14h10l1-14M10 10v7m4-7v7',
  };
  function icon(k,size=19,solid=false) {
    return '<svg class="hz" aria-hidden="true" width="'+size+'" height="'+size+'" viewBox="0 0 24 24" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="'+(k==='more'?4.5:2)+'" fill="'+(solid?'currentColor':'none')+'"><path d="'+paths[k]+'"/></svg>';
  }
  const attrs = (cmd,index) => 'data-cmd="'+cmd+'"'+(index===undefined?'':' data-index="'+index+'"');
  const tool = (cmd,k,label,disabled=false,on=false,index) => '<button class="icon '+(on?'active ':'')+(k==='trash'?'remove':'')+'" '+attrs(cmd,index)+' title="'+esc(label)+'" aria-label="'+esc(label)+'"'+(disabled?' disabled':'')+'>'+icon(k,19,k==='star'&&on)+'</button>';
  const button = (cmd,k,label,cls='') => '<button class="'+cls+'" '+attrs(cmd)+'>'+(k?icon(k,17):'')+esc(label)+'</button>';
  const setHTML = (el,html) => { if(el._html!==html) {el.innerHTML=html;el._html=html;} };
  let russian=false, project='', state, revision=0, serial=0, saving='', dirty=false, blocked=false;
  let page='', inspector=null, phone=false, landscape=false, desktopWidth=1280, lastLayout='', scheduled=false;
  let navRevision=0, routes=[], lastTree='', nativeNavigator=false, detected=[], downloads=[], closed=[], toast;
  const runtime = new Map();
  let linking = null;
  const active = () => state.tabs.find(tab=>tab.id===state.active);
  const live = id => {
    if(!runtime.has(id))runtime.set(id,{zoom:state.settings.zoom});
    return runtime.get(id);
  };
  const native = (op,payload={},tab=state.active) => post({action:'horizon_browser',op,tab,...payload});
  const title = tab => tab.title || (tab.url ? new URL(tab.url).host : t('New tab','Новая вкладка'));
  const bookmarked = () => state.bookmarks.some(entry=>entry.url===active().url);
  const empty = () => ({id:'t'+crypto.getRandomValues(new Uint32Array(4)).join('-'),title:'',url:''});
  function notify(message,cmd,label) {
    clearTimeout(toast);
    const box=$('notice');
    box.innerHTML='<span class="message">'+esc(message)+'</span>'+(cmd?button(cmd,'',label,'primary'):'')+tool('dismiss','close',t('Dismiss','Закрыть'));
    box.hidden=false;
    if(!cmd)toast=setTimeout(()=>box.hidden=true,4200);
  }
  function save() {
    dirty=true;
    if(blocked || saving)return;
    if (!trimHistory(state)) {
      linking=null;
      notify(t('Library full. Remove bookmarks or tabs to save.','Библиотека заполнена. Удалите закладки или вкладки, чтобы сохранить изменения.'));
      return;
    }
    dirty=false;
    saving=String(++serial);
    post({action:'horizon',operation:'save',id:saving,revision,args:{value:state}});
  }
  // Only an opaque ID and site name leave the browser. Wait for the library
  // write to succeed before offering a reference to another module.
  function linkBookmark(bookmark) {
    if(!window.jdeLinks||!bookmark||blocked||linking)return;
    bookmark.ref ??= 'b'+crypto.getRandomValues(new Uint32Array(4)).join('-');
    linking=bookmark;
    save();
  }
  function receiveLink({source,type,data}) {
    if(source==='buran'&&type==='open') {
      const url=webURL(data?.url);
      if(!url||!local(new URL(url).hostname))return;
      const existing=state.tabs.find(tab=>tab.url===url);
      if(existing)return activate(existing.id);
      return newTab(url);
    }
    if(source!=='mission'||type!=='resource'||data?.type!=='page'||!data.id)return;
    const index=state.bookmarks.findIndex(entry=>entry.ref===data.id);
    if(index<0)return notify(t('Bookmark no longer available.','Закладка больше недоступна.'));
    // Let the user review the saved address before making a network request.
    show('bookmarks');
    const button=$('entries').querySelector('[data-cmd="visit"][data-index="'+index+'"]');
    button?.classList.add('active');
    button?.focus();
    button?.scrollIntoView({block:'nearest'});
  }
  function forgetInspector() {
    inspector?.destroy();
    inspector=null;
    $('dock').hidden=true;
    $('dock').replaceChildren();
  }
  function toggleInspector(pick=false) {
    if(!active().url)return;
    if(inspector&&!pick){forgetInspector();show('');return;}
    phone=false;
    if(!inspector) {
      $('dock').hidden=false;
      inspector=globalThis.createInspector({
        root:$('dock'),ru:russian,send:post,refreshNav:publish,
        close:()=>toggleInspector(),reload:()=>command('reload'),
        source:({url,line,column})=>{
          const source=webURL(url);
          if(!source)return notify(t('Source unavailable','Исходный файл недоступен'));
          const part=new URL(source);
          if(!local(part.hostname))return notify(t('Open a local project site first.','Откройте локальный сайт проекта.'));
          let path;
          try {path=decodeURIComponent(part.pathname).replace(/^\/+/,'')||'index.html';} catch {return;}
          if(!path||path.split('/').some(x=>x==='..'||x==='.')||/[\p{Cc}\\]/u.test(path))return;
          post({action:'horizon_open_file',path,line:Number.isSafeInteger(line)&&line>0?line:1,
            column:Number.isSafeInteger(column)&&column>0?column:1});
        }
      });
    }
    show('');
    if(pick)inspector.pick();
  }

  function fit() {
    if (!state) return;
    const workspace=$('workspace');
    const dual=!!inspector;
    const w=workspace.clientWidth, h=workspace.clientHeight;
    const measured=workspace.hidden?[]:geometry(w,h,dual,phone,landscape,desktopWidth);
    workspace.style.gap=Math.min(48,w*.04)+'px';
    const surfaces=measured.map(({w,h,scale},index)=>{
      const device=$(index?'mobile':'desktop');
      const mobile=phone||index===1;
      const caption=device.firstElementChild;
      device.style.width=w+'px';
      device.style.height=(h+(dual||phone?40:0))+'px';
      if (dual||phone) {
        caption.className='device-label '+(w<245?'compact ':'')+(w<154?'narrow':'');
        const cmd=mobile?'rotate':'resize';
        setHTML(caption,icon(mobile?'phone':'desktop',17)+
          '<b>'+(mobile?t('Phone','Телефон'):t('Desktop','Компьютер'))+'</b><span>'+
          Math.round(w/scale)+' × '+Math.round(h/scale)+'</span><button '+attrs(cmd)+' title="'+
          (mobile?t('Rotate','Повернуть'):t('Change width','Изменить ширину'))+'">'+Math.round(scale*100)+'%'+icon('down',12)+'</button>');
      }
      const surface=device.lastElementChild;
      surface.style.height=h+'px';
      return {surface,scale};
    });
    // Centered flex siblings move each other. Read only after both are sized.
    const rects=surfaces.map(({surface,scale})=>{
      const r=surface.getBoundingClientRect();
      return {x:r.x,y:r.y,w:r.width,h:r.height,scale};
    });
    const layout={width:innerWidth,height:innerHeight,rects};
    const key=state.active+JSON.stringify(layout);
    if(key!==lastLayout&&innerWidth&&innerHeight) {
      native('layout',layout);
      lastLayout=key;
    }
  }
  for (const id of ['desktop','mobile']) {
    $(id).innerHTML='<div class="device-label" hidden></div><div class="viewport"></div>';
  }
  function resize() {
    if(scheduled)return;
    scheduled=true;
    requestAnimationFrame(()=>{scheduled=false;fit();});
  }
  new ResizeObserver(resize).observe($('workspace'));
  window.addEventListener('resize',resize);

  function servers() {
    const all=[...state.servers];
    for(const server of detected)if(!all.some(s=>s.url===server.url))all.push(server);
    return all;
  }
  function publish() {
    if(!state||!nativeNavigator)return;
    const rows=[],run=[];
    function row(kind,label,fn,attrs={}) {
      const name=caption(label,480);
      if(!name||rows.length>=540)return;
      rows.push({kind,label:name,level:0,...attrs});
      run.push(fn);
    }
    if(inspector&&!page){
      for(const {kind,label,run:action,...meta} of inspector.rows()){
        row(kind,label,action,meta);
      }
    }else{
      row('group',t('Tabs','Вкладки'),()=>show('tabs'),{count:state.tabs.length});
      for(const tab of state.tabs){
        row('webtab',title(tab),menu=>menu?closeTab(state.tabs.indexOf(tab)):activate(tab.id),{selected:state.active===tab.id&&(!page||page==='start')});
      }
      row('group',t('Local servers','Локальные серверы'),()=>show('servers'));
      for(const s of servers()){
        row('server',s.name+'  ·  '+new URL(s.url).host,()=>navigate(s.url),{live:state.tabs.some(tab=>tab.url&&new URL(tab.url).origin===new URL(s.url).origin)});
      }
      row('create',t('Add server','Добавить сервер'),()=>show('servers'));
      row('group',t('Library','Библиотека'),()=>show('bookmarks'));
      row('bookmark',names().bookmarks,()=>show('bookmarks'),{selected:page==='bookmarks',count:state.bookmarks.length});
      row('history',names().history,()=>show('history'),{selected:page==='history'});
      row('download',names().downloads,()=>show('downloads'),{selected:page==='downloads',count:downloads.length});
      row('profile',t('Profile · ','Профиль · ')+project,()=>show('settings'));
      row('settings',names().settings,()=>show('settings'),{selected:page==='settings'});
    }
    routes=run;
    const tree=JSON.stringify(rows);
    if(lastTree===tree)return;
    lastTree=tree;
    post({action:'horizon_navigator',revision:++navRevision,rows});
  }
  const names=()=>({
    new:t('New tab','Новая вкладка'),close:t('Close Horizon tab','Закрыть вкладку Horizon'),
    tabs:t('Tabs','Вкладки'),options:t('Horizon menu','Меню Horizon'),
    servers:t('Local servers','Локальные серверы'),
    bookmarks:t('Bookmarks','Закладки'),history:t('History','История'),
    downloads:t('Downloads','Загрузки'),settings:t('Horizon settings','Настройки Horizon'),
    find:t('Find on page','Найти на странице'),split:t('Open beside editor','Открыть рядом с кодом'),
    select:t('Inspect element','Выбрать элемент'),inspector:t('Developer tools','Инструменты разработчика'),
    phone:t('Phone preview','Экран телефона'),external:t('Open in default browser','Открыть в системном браузере'),
    restoreClosed:t('Reopen closed tab','Вернуть закрытую вкладку'),zoom:t('Zoom','Масштаб'),
    home:t('Home','Домой'),forward:t('Forward','Вперёд'),back:t('Back','Назад'),
    location:t('Search or enter address','Поиск или адрес сайта'),
  });
  function toolbar() {
    const tab=active(), model=live(tab.id), n=names(), disabled=!tab.url;
    if(document.activeElement!==$('location'))$('location').value=tab.url;
    $('location').placeholder=n.location;
    $('location').setAttribute('aria-label',t('Tab address','Адрес вкладки'));
    $('location').setAttribute('aria-keyshortcuts','Meta+L');
    setHTML($('protocol'),icon(tab.url.startsWith('https:')?'lock':tab.url?'globe':'search',17));
    const canDismiss=page&&page!=='error'&&(page!=='start'||!!tab.url);
    setHTML($('historyButtons'),tool('back','back',n.back,!model.back&&!canDismiss)+
      tool('forward','forward',n.forward,!model.forward)+
      (model.loading ? tool('stop','close',t('Stop','Остановить')) : tool('reload','reload',t('Reload','Обновить'),disabled)));
    $('zoom').textContent=model.zoom+'%';
    $('zoom').disabled=disabled;
    $('zoom').title=n.zoom;
    const marked=bookmarked();
    setHTML($('save'),tool('bookmark','star',marked?t('Remove bookmark','Удалить закладку'):t('Bookmark page','Добавить закладку'),disabled,marked));
    setHTML($('actions'),tool('split','split',n.split)+tool('phone','phone',n.phone,disabled,phone)+
      tool('select','select',n.select,disabled,!!inspector)+tool('inspector','code',n.inspector,disabled,!!inspector)+
      '<span class="divider"></span>'+tool('external','external',n.external,disabled)+tool('options','more',n.options,false,page==='options'));
    $('progress').hidden=!model.loading;
    $('progress').style.transform='scaleX('+Math.min(1,Math.max(.04,model.progress||0))+')';
  }
  function show(next='') {
    const tab=active(), model=live(tab.id);
    page=next||(model.error?'error':tab.url?'':'start');
    if(!tab.url){forgetInspector();phone=false;}
    if(page)$('findBar').hidden=true;
    const workspace=$('workspace');
    workspace.hidden=!!page;
    workspace.classList.toggle('preview',!!inspector||phone);
    workspace.setAttribute('aria-busy','false');
    $('mobile').hidden=!inspector;
    $('desktop').firstElementChild.hidden=!(inspector||phone);
    $('mobile').firstElementChild.hidden=!inspector;
    $('dock').hidden=!!page||!inspector;
    $('sheet').hidden=!page;
    if(page)sheet();
    else $('sheet').replaceChildren();
    toolbar();
    fit();
    inspector?.update(tab.id);
    publish();
  }
  function navigate(url) {
    const tab=active(), model=live(tab.id);
    const valid=webURL(url);
    if(!valid)return notify(t('Enter an HTTP or HTTPS address without credentials.','Введите адрес HTTP или HTTPS без логина и пароля.'));
    $('location').blur();
    tab.url=valid;tab.title='';
    model.error='';model.loading=true;model.progress=0;model.loaded=true;
    show('');
    native('load',{url:valid});
    if(model.zoom!==100)native('zoom',{zoom:model.zoom/100});
    save();
  }
  function activate(id) {
    if(!state.tabs.some(tab=>tab.id===id))return;
    // Closing a tab has already removed it. The synchronous blur handler
    // restores the active URL, so it must see the replacement tab.
    state.active=id;
    $('location').blur();
    $('findBar').hidden=true;
    const tab=active();
    if(tab.url&&!live(id).loaded)return navigate(tab.url);
    show('');
    save();
    if(!tab.url)focusAddress();
  }
  function newTab(url='',saved) {
    if(state.tabs.length>=16)return notify(t('Close a tab to open another.','Закройте одну из 16 вкладок.'),'tabs',names().tabs);
    const tab=empty();
    tab.url=webURL(url);
    tab.title=saved?.title||'';
    state.tabs.push(tab);activate(tab.id);
  }
  function closeTab(index=state.tabs.indexOf(active())) {
    const tab=state.tabs[index];
    if(!tab)return;
    if(tab.url){closed.unshift(tab);closed.length=Math.min(closed.length,16);}
    native('close',{},tab.id);
    runtime.delete(tab.id);
    state.tabs.splice(index,1);
    const last=!state.tabs.length;
    if(last)state.tabs.push(empty());
    if(tab.id===state.active){
      activate(state.tabs[Math.min(index,state.tabs.length-1)].id);
      focusAddress();
      if(last)notify(t('Last browser tab closed. Use × on the JDE tab to close Horizon.',
        'Вкладки браузера закрыты. Чтобы закрыть Horizon, нажмите × на вкладке JDE.'));
    }else {show(page);save();}
  }
  function focusAddress() {
    $('location').focus();
    $('location').select();
  }
  function status(value) {
    return ({started:t('Downloading','Загружается'),finished:t('Saved','Сохранено'),
      cancelled:t('Canceled','Отменено'),failed:t('Failed','Ошибка')})[value]||'';
  }
  const heading=(label,extra='')=>'<div class="heading"><h2>'+esc(label)+'</h2>'+extra+'</div>';
  const top=(key,label)=>'<div class="head">'+icon(key,23)+'<h1>'+esc(label)+'</h1>'+tool('return','close',t('Close','Закрыть'))+'</div>';
  const input=(id,label,value='')=>'<input id="'+id+'" aria-label="'+esc(label)+'" placeholder="'+esc(label)+'" value="'+esc(value)+'" autocomplete="off" spellcheck="false" maxlength="4096">';
  const field=(id,label,value='')=>'<div class="field">'+input(id,label,value)+'</div>';
  function item(key,label,sub,cmd,index=0,extra='',selected=false) {
    const content=icon(key,18)+'<span class="text"><span dir="auto">'+esc(label)+'</span>'+(sub?'<small>'+esc(sub)+'</small>':'')+'</span>';
    return '<div class="item">'+(cmd?'<button class="main '+(selected?'active':'')+'" '+attrs(cmd,index)+' title="'+esc(sub||label)+'">'+content+'</button>':'<div class="main grow">'+content+'</div>')+extra+'</div>';
  }
  function start() {
    const n=names(), saved=state.bookmarks.slice(0,4);
    const quick=[['tabs','tabs'],['bookmarks','star'],['history','clock']];
    const links=servers().slice(0,3);
    return '<div class="brand">'+$('transit').innerHTML+'<h1>Horizon</h1></div>'+
      '<div class="field wide">'+icon('search',20)+input('search',t('Search on the start page','Поиск на стартовой странице'))+tool('go','forward',t('Go','Перейти'))+'</div>'+
      '<div class="grid">'+quick.map(([cmd,key])=>button(cmd,key,n[cmd],'card')).join('')+'</div>'+
      (links.length?heading(n.servers,tool('servers','add',t('Add server','Добавить сервер')))+links.map((s,i)=>item('server',s.name,s.url,'server',i)).join(''):'')+
      (saved.length?heading(n.bookmarks,button('bookmarks','',t('See all','Все')))+saved.map((s,i)=>item('star',title(s),s.url,'bookmarkOpen',i)).join(''):'')+
      '<div class="privacy">'+icon('shield',17)+'<span>'+esc(project)+' · '+t('Isolated project profile','Изолированный профиль проекта')+'</span></div>';
  }
  function options() {
    const n=names(), model=live(state.active);
    const actions=[
      ['new','add','⌘ T'],['close','close','⌘ W'],['restoreClosed','clock','⇧ ⌘ T',!closed.length],
      ['tabs','tabs'],['home','home'],['back','back','',!model.back],['forward','forward','',!model.forward],
      ['find','search','⌘ F',!active().url],['bookmarks','star'],['history','clock'],
      ['downloads','download'],['servers','server'],['split','split'],['phone','phone','',!active().url],
      ['select','select','',!active().url],['inspector','code','',!active().url],
      ['external','external','',!active().url],['settings','settings']
    ];
    return top('more',n.options)+
      '<div class="item"><div class="main grow">'+icon('search')+n.zoom+'</div><div class="zoomers">'+
      tool('out','minus',t('Zoom out','Уменьшить'),!active().url)+button('resetZoom','',model.zoom+'%')+
      tool('in','add',t('Zoom in','Увеличить'),!active().url)+'</div></div>'+
      '<div class="menu">'+actions.map(([cmd,key,hint,disabled])=>'<div class="item"><button class="main" '+attrs(cmd)+(disabled?' disabled':'')+'>'+icon(key)+n[cmd]+(hint?'<kbd class="tip">'+hint+'</kbd>':'')+'</button></div>').join('')+'</div>';
  }
  function library() {
    const n=names(), labels={bookmarks:'star',history:'clock',downloads:'download',tabs:'tabs',servers:'server'};
    let tools='';
    if(page==='tabs')tools=button('new','add',n.new,'primary');
    if(page==='servers')tools='<div class="grow">'+field('serverName',t('Name','Название'))+'</div><div class="grow">'+field('serverUrl','localhost:3000')+'</div>'+button('addServer','add',t('Add','Добавить'),'primary');
    if(page==='history'||page==='downloads')tools=button('clear','trash',t('Clear','Очистить'));
    const search=['bookmarks','history'].includes(page)?field('filter',t('Search','Найти')):'';
    return top(labels[page],n[page])+'<div class="toolbar">'+search+tools+'</div><div id="entries">'+entries('')+'</div>';
  }
  function entries(filter) {
    const list=page==='servers'?servers():page==='downloads'?downloads:state[page];
    const match=filter.trim().toLocaleLowerCase();
    const remove=i=>tool('remove','trash',t('Remove','Удалить'),false,false,i);
    return list.map((s,i)=>{
      if(match&&!(s.title+' '+s.url).toLocaleLowerCase().includes(match))return '';
      if(page==='downloads')return item('download',s.name,status(s.status),'',i);
      if(page==='servers')return item('server',s.name,s.url,'server',i,i<state.servers.length?remove(i):'');
      if(page==='tabs')return item('globe',title(s),s.url,'activate',i,tool('closeAt','close',names().close,false,false,i),s.id===state.active);
      const when=page==='history'?'<time>'+esc(new Date(s.at).toLocaleString(russian?'ru-RU':'en-US',{dateStyle:'short',timeStyle:'short'}))+'</time>':'';
      const link=page==='bookmarks'&&window.jdeLinks
        ? tool('mission','mission',t('Link bookmark to Mission','Связать закладку с задачей Mission'),blocked,false,i) : '';
      return item(page==='history'?'clock':'star',title(s),s.url,'visit',i,when+link+tool('openInTab','add',names().new,false,false,i)+remove(i));
    }).join('')||'<div class="empty">'+(match?t('No matches','Ничего не найдено'):t('Nothing here yet','Пока пусто'))+'</div>';
  }

  function settings() {
    const s=state.settings;
    return top('settings',names().settings)+'<div class="settings">'+
      '<label>'+t('Search engine','Поисковая система')+'<select id="engine">'+Object.entries(engines).map(([id,[name]])=>'<option value="'+id+'" '+(s.search===id?'selected':'')+'>'+name+'</option>').join('')+'</select></label>'+
      '<label for="homeUrl">'+t('Home page','Домашняя страница')+'</label>'+field('homeUrl','https://',s.home)+
      '<label>'+t('Default zoom','Масштаб по умолчанию')+'<select id="defaultZoom">'+
      Array.from(new Set([50,75,90,100,110,125,150,175,200,s.zoom])).sort((a,b)=>a-b).map(z=>'<option value="'+z+'" '+(z===s.zoom?'selected':'')+'>'+z+'%</option>').join('')+'</select></label>'+
      '<label>'+t('Reopen previous tabs','Восстанавливать вкладки')+'<input type="checkbox" id="restore" '+(s.restore?'checked':'')+'></label>'+
      '<label>'+t('Keep browsing history','Сохранять историю')+'<input type="checkbox" id="record" '+(s.history?'checked':'')+'></label>'+
      '<p class="hint">'+t('Turning off history deletes existing entries.','При отключении истории сохранённые записи будут удалены.')+'</p>'+
      '<div>'+button('saveSettings','',t('Save','Сохранить'),'primary')+'</div></div>'+
      '<div class="section">'+heading(t('Project profile','Профиль проекта'))+'<p>'+esc(project)+'</p>'+
      '<div class="toolbar">'+button('clearData','trash',t('Clear site data','Очистить данные сайтов'),'danger')+'</div></div>';
  }
  function errorSheet() {
    return '<div class="error">'+icon('warning',46)+'<h1>'+t('Unable to open page','Не удалось открыть страницу')+'</h1><p>'+esc(live(state.active).error)+'</p>'+
      button('reload','reload',t('Try again','Повторить'),'primary')+'</div>';
  }
  function sheet() {
    const element=$('sheet');
    element.dataset.page=page;
    const content=page==='start'?start():page==='error'?errorSheet():page==='options'?options():page==='settings'?settings():library();
    element.innerHTML='<div class="content">'+content+'</div>';
    element.scrollTop=0;
  }
  function toggleFind() {
    if(!active().url)return;
    if(page)show('');
    const bar=$('findBar');
    if(bar.hidden){
      bar.innerHTML=input('findText',names().find)+'<span id="findResult" role="status"></span>'+
        tool('findPrev','up',t('Previous match','Предыдущее совпадение'))+
        tool('findNext','down',t('Next match','Следующее совпадение'))+
        tool('findClose','close',t('Close','Закрыть'));
      bar.hidden=false;
    }
    $('findText').select();$('findText').focus();
  }
  function changeZoom(next) {
    const model=live(state.active);
    model.zoom=Math.min(500,Math.max(25,next));
    native('zoom',{zoom:model.zoom/100});
    toolbar();
    if(page==='options')sheet();
  }
  function changeSettings() {
    const text=$('homeUrl').value.trim(), home=destination(text,null);
    if(text&&!home)return notify(t('Check the home page address','Проверьте адрес домашней страницы'));
    state.settings={search:$('engine').value,restore:$('restore').checked,history:$('record').checked,zoom:+$('defaultZoom').value,home};
    if(!state.settings.history){closed=[];state.history=[];}
    changeZoom(state.settings.zoom);
    save();show('');
  }
  function addServer() {
    const url=destination($('serverUrl').value,null), address=url&&new URL(url);
    if(!address||!local(address.hostname))return notify(t('Enter a loopback address, such as localhost:3000.','Укажите локальный адрес, например localhost:3000.'));
    if(state.servers.length>=32)return notify(t('Server limit reached','Достигнут лимит серверов'));
    if(!state.servers.some(s=>s.url===url)){
      const name=caption($('serverName').value,64)||address.host;
      state.servers.unshift({name,url});
      save();
    }
    show('servers');
  }
  function toggleBookmark() {
    const {url,title}=active();
    if(!url)return;
    if(bookmarked())state.bookmarks=state.bookmarks.filter(s=>s.url!==url);
    else {
      if(state.bookmarks.length>=300)return notify(t('Bookmark limit reached','Достигнут лимит закладок'));
      state.bookmarks.unshift({url,title});
    }
    save();show(page);
  }
  function command(cmd,i) {
    if(cmd==='dismiss'){$('notice').hidden=true;return;}
    if(cmd==='reopen'){
      post({action:'horizon',operation:'reload',id:'restore'});return;
    }
    if(!state)return;
    const tab=active(), model=live(tab.id), n=names();
    switch(cmd){
      case 'location':return focusAddress();
      case 'go':return navigate(destination($('search').value,state.settings.search));
      case 'new':return newTab();
      case 'close':return closeTab();
      case 'closeAt':return closeTab(i);
      case 'activate':return activate(state.tabs[i]?.id);
      case 'restoreClosed':if(closed.length&&state.tabs.length<16){const saved=closed.shift();newTab(saved.url,saved);}return;
      case 'next':case 'previous':{
        const count=state.tabs.length;
        return activate(state.tabs[(state.tabs.indexOf(tab)+(cmd==='next'?1:-1)+count)%count].id);
      }
      case 'home':return state.settings.home?navigate(state.settings.home):show('start');
      case 'split':if(page!=='start')show('');post({action:'horizon_split'});return;
      case 'phone':if(tab.url){forgetInspector();phone=!phone;show('');}return;
      case 'rotate':landscape=!landscape;return fit();
      case 'resize':desktopWidth=desktopWidth===1280?1440:desktopWidth===1440?1024:1280;return fit();
      case 'external':if(tab.url){show('');post({action:'horizon_open_external',url:tab.url});}return;
      case 'inspector':case 'select':return toggleInspector(cmd==='select');
      case 'find':return toggleFind();
      case 'findClose':$('findBar').hidden=true;return native('focus');
      case 'findNext':case 'findPrev':{
        const text=$('findText').value.slice(0,400);
        if(text)native('find',{text,backwards:cmd==='findPrev'});
        return;
      }
      case 'back':if(page&&page!=='error'&&page!=='options'){show('');return;}
        if(!model.back)return;
        model.error='';show('');return native('back');
      case 'forward':case 'reload':case 'stop':
        if(!tab.url)return;
        if(cmd==='reload'&&model.error)return navigate(tab.url);
        model.error='';show('');return native(cmd);
      case 'zoom':case 'resetZoom':return changeZoom(100);
      case 'in':return changeZoom(model.zoom+10);
      case 'out':return changeZoom(model.zoom-10);
      case 'return':return show('');
      case 'bookmark':return toggleBookmark();
      case 'mission':if(page==='bookmarks')linkBookmark(state.bookmarks[i]);return;
      case 'bookmarkOpen':return navigate(state.bookmarks[i].url);
      case 'tabs':case 'servers':case 'bookmarks':case 'history':case 'downloads':case 'settings':case 'options':
        return show(page===cmd?'':cmd);
      case 'server':return navigate(servers()[i].url);
      case 'addServer':return addServer();
      case 'saveSettings':return changeSettings();
      case 'visit':return navigate(state[page][i].url);
      case 'openInTab':return newTab(state[page][i].url);
      case 'remove':{
        if(!['servers','bookmarks','history'].includes(page))return;
        state[page].splice(i,1);
        save();publish();$('entries').innerHTML=entries($('filter')?.value||'');return;
      }
      case 'clear':
        if(page==='downloads'){downloads=[];show(page);return;}
        return notify(t('Delete this project’s browsing history?','Удалить историю просмотров проекта?'),'confirmHistory',t('Delete','Удалить'));
      case 'confirmHistory':
        $('notice').hidden=true;state.history=[];closed=[];save();return show(page);
      case 'clearData':
        return notify(t('Clearing site data signs you out of sites in this project.','После очистки потребуется снова войти на сайты этого проекта.'),'confirmData',t('Clear','Очистить'));
      case 'confirmData':$('notice').hidden=true;return native('clearData');
    }
  }
  function browser(event) {
    const {tab:id}=event;
    if(event.event==='download'){
      const name=caption(event.name);
      const item=downloads.find(entry=>entry.name===name&&entry.status==='started');
      if(item&&event.status!=='started')item.status=event.status;
      else downloads.unshift({name,status:event.status});
      downloads.length=Math.min(100,downloads.length);
      if(page==='downloads')sheet();
      else notify(name+' · '+status(event.status));
      publish();return;
    }
    if(event.event==='cleared')return notify(t('Site data cleared','Данные сайтов очищены'));
    if(event.event==='shortcut'){
      if(!id||state.active===id)command(event.key);
      return;
    }
    const tab=state.tabs.find(s=>s.id===id);
    if(!tab)return;
    const current=id===state.active;
    if(event.event==='probe'){if(current)inspector?.receive(event);return;}
    const model=live(id);
    if(event.event==='newTab'){
      const url=webURL(event.url);
      if(current&&url)newTab(url);
      return;
    }
    if(event.event==='find'){
      if(current&&$('findResult'))$('findResult').textContent=event.found?'':t('Not found','Не найдено');
      return;
    }
    if(event.event==='error'){
      model.loading=false;
      model.error=caption(event.message,440)||t('Check the address and try again.','Проверьте адрес и попробуйте ещё раз.');
      if(current){if(!page)show('error');else toolbar();}
      return;
    }
    if(event.event!=='navigation')return;
    const url=webURL(event.url);
    // A redirected URL must never leave the old origin visible over a new site.
    if(!url)return browser({tab:id,event:'error',message:t('Unsupported or too long address.','Адрес не поддерживается или слишком длинный.')});
    const old=tab.url, previous=tab.title;
    model.loading=!!event.loading;model.back=!!event.back;model.forward=!!event.forward;
    model.progress=event.progress;
    tab.url=url;
    tab.title=caption(event.title)||(url===old?previous:'');
    let changed=old!==tab.url||previous!==tab.title;
    if(!model.loading&&!model.error&&state.settings.history){
      if(model.visited!==url){
        model.visited=url;
        state.history.unshift({url,title:tab.title,at:Date.now()});
        changed=true;
      }else if(state.history[0]?.url===url)state.history[0].title=tab.title;
    }
    if(changed){save();publish();}
    if(current)toolbar();
  }
  function receive(m){
    if(!m||typeof m!=='object')return;
    if(m.kind==='notice')return notify(caption(m.body,500));
    if(state&&m.kind==='browser')return browser(m);
    if(state&&m.kind==='horizon_navigation'){
      if(m.revision!==navRevision)return;
      if(m.tool==='new'||m.tool==='options')command(m.tool);
      else if(Number.isInteger(m.row))routes[m.row]?.(!!m.menu);
      return;
    }
    if(m.kind==='response'&&m.error){
      if(m.locale)russian=m.locale==='ru';
      saving='';blocked=true;linking=null;
      const conflict=m.error==='conflict';
      return notify(conflict?t('Saved data changed in another window. Reload to discard local changes.','Данные изменились в другом окне. Перезагрузка отменит локальные изменения.'):
        t('Project storage unavailable. Changes are not saved.','Хранилище проекта недоступно. Изменения не сохранены.'),'reopen',t('Reload','Перечитать'));
    }
    if(m.kind!=='state')return;
    if(saving&&saving===m.id){
      revision=m.revision;
      saving='';
      if(dirty)save();
      else if(linking) {
        const bookmark=linking;
        linking=null;
        if(state.bookmarks.includes(bookmark))window.jdeLinks.send('mission','attach',{
          type:'page',id:bookmark.ref,label:caption(new URL(bookmark.url).hostname,160)
        });
      }
      return;
    }
    if(state&&m.id!=='restore')return;
    if(state){
      for(const id of runtime.keys())native('close',{},id);
      forgetInspector();
      runtime.clear();lastLayout='';lastTree='';
    }
    const first=!state;
    revision=m.revision;state=m.value;linking=null;
    dirty=blocked=false;saving='';
    project=m.project;
    russian=m.locale==='ru';
    detected=m.servers.filter(s=>webURL(s.url)&&local(new URL(s.url).hostname));
    nativeNavigator=m.horizonNavigator===1;
    document.documentElement.lang=russian?'ru':'en';
    $('controls').hidden=false;$('notice').hidden=true;
    const url=active().url;
    if(url)navigate(url);
    else show('start');
    if(first)window.jdeLinks?.bind(api,receiveLink, 1);
  }
  document.addEventListener('click',e=>{
    const target=e.target.closest('button[data-cmd]');
    if(target&&!target.disabled)command(target.dataset.cmd,Number(target.dataset.index));
  });
  $('location').addEventListener('focus',e=>e.target.select());
  $('location').addEventListener('blur',e=>{if(state)e.target.value=active().url;});
  document.addEventListener('input',e=>{
    if(e.target.id==='filter')$('entries').innerHTML=entries(e.target.value);
    if(e.target.id==='findText')$('findResult').textContent='';
  });
  window.addEventListener('keydown',e=>{
    if(!state||e.isComposing||e.defaultPrevented)return;
    const key=e.key.toLowerCase();
    let cmd='';
    if(e.metaKey||e.ctrlKey){
      cmd=shortcut(e);
    } else if(key==='escape'){
      if(e.target.id==='location'){
        e.preventDefault();
        $('location').blur();
        if(page==='start')$('search')?.focus();
        else if(!page)native('focus');
        return;
      }
      if(!$('findBar').hidden)cmd='findClose';
      else if(page&&page!=='start')cmd='return';
      else if(inspector)cmd='inspector';
    } else if(key==='enter'){
      if(e.target.id==='location'){
        e.preventDefault();
        return navigate(destination(e.target.value,state.settings.search));
      }
      if(e.target.id==='search')cmd='go';
      if(e.target.id==='findText')cmd=e.shiftKey?'findPrev':'findNext';
      if(e.target.id==='serverUrl')cmd='addServer';
    }
    if(cmd){e.preventDefault();e.stopPropagation();command(cmd);}
  },true);
  window.addEventListener('message',event=>receive(event.data));
  post({action:'ready'});
})();
