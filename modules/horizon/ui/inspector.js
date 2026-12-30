// This runs in the signed offline module, never in the inspected website.
// Treat every probe field as untrusted. Use text nodes, bounded records and a
// fixed operation set. Opening a local source always needs a separate click.
globalThis.createInspector = function createInspector(options) {
  'use strict';
  const {root, ru, send, refreshNav, source, close, reload} = options;
  const t = (en, rs) => ru ? rs : en;
  const clean = (s, limit = 100) => typeof s === 'string'
    ? s.slice(0, limit).replace(/[\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069\ud800-\udfff]/gu, ' ').trim() : '';
  const num = (n, cap = 1e9) => Number.isFinite(n) ? Math.max(0, Math.min(cap, Math.round(n))) : 0;
  const validPath = p => typeof p === 'string' && p.length <= 200 && /^0(?:\.\d{1,6}){0,48}$/.test(p);
  const local = s => {
    try {
      const u = new URL(s);
      return /^(localhost|127\.0\.0\.1|\[::1\])$/i.test(u.hostname);
    } catch { return false; }
  };
  function url(value) {
    try {
      const u = new URL(clean(value, 500));
      if (u.username || u.password || !/^https?:$/.test(u.protocol)) return '';
      return u.origin + u.pathname;
    } catch { return ''; }
  }
  function file(value) {
    const u = url(value);
    if (!u) return '';
    const parsed = new URL(u);
    return clean(parsed.pathname.split('/').pop() || parsed.hostname, 100);
  }
  const sourceRef = v => ({url:url(v?.url),line:num(v?.line,1e7),column:num(v?.column,1e7)});
  function el(tag, cls = '', text) {
    const e = document.createElement(tag);
    if (cls) e.className = 'hi-' + cls;
    if (text !== undefined) e.textContent = text;
    return e;
  }
  const span = (s,cls) => el('span',cls,s);
  const paths = {
    network:'M3 6h8M8 12h9m-4 6h8',
    console:'M3 5l7 7-7 7m10 0h8',
    storage:'M4 6a8 3 0 0 1 16 0 8 3 0 0 1-16 0v12a8 3 0 0 0 16 0V6M4 12a8 3 0 0 0 16 0',
    pause:'M8 5v14M16 5v14', play:'M6 4l13 8-13 8z',
    refresh:'M20 11a8 8 0 1 0-2 7m2-14v7h-7',
    clear:'M5 6h14m-12 0 1 14h8l1-14m-7 0V3h4v3',
    filter:'M3 6h18M6 12h12m-8 6h4', close:'M6 6l12 12M6 18 18 6',
    desktop:'M3 4h18v13H3zM12 17v4m-4 0h8', mobile:'M6 2h12v20H6zM11 19h2',
    source:'M9 7 4 12l5 5m6-10 5 5-5 5',
    mark:'M4 12l5 5L20 6'
  };
  function icon(key) {
    const ns='http://www.w3.org/2000/svg';
    const svg=document.createElementNS(ns,'svg'),path=document.createElementNS(ns,'path');
    svg.setAttribute('viewBox','0 0 24 24');
    svg.setAttribute('aria-hidden','true');
    path.setAttribute('d',paths[key]);
    svg.append(path);
    return svg;
  }
  function button(key, label, run, caption = '') {
    const b = el('button', caption ? 'caption' : 'tool');
    b.type = 'button'; b.title = label; b.setAttribute('aria-label',label);
    if (key) b.append(icon(key));
    if (caption) b.append(span(caption));
    b.onclick = run;
    return b;
  }
  const tabs = {network:t('Network','Сеть'),console:t('Console','Консоль'),storage:t('Storage','Хранилище')};
  const methods = ['GET','POST','PUT','PATCH','DELETE','HEAD','OPTIONS'];
  const css = {
    'font-family':t('Font','Шрифт'),'font-size':t('Size','Размер'),
    'font-weight':t('Weight','Насыщенность'),'letter-spacing':t('Spacing','Интервал'),
    'color':t('Color','Цвет'),'background-color':t('Background','Фон'),
    'line-height':t('Line height','Интерлиньяж'),'padding':t('Padding','Внутренний отступ'),
    'margin':t('Margin','Внешний отступ'),'border-radius':t('Radius','Скругление')
  };
  const newState = (id='') => ({id, network:[],console:[],tree:[],stores:null,selected:null,latest:{network:0,console:0}});
  let table = {desktop:newState(), mobile:newState()};
  let tab='', device='desktop', panel='network', paused=false, picking=false, filter='', showFilter=false;
  let head, body, stats, timer, navTimer, rowDetails, styleField;
  const active = () => table[device];
  const folded = new Set();
  const command = (command, target='all') => {
    if (tab) send({action:'horizon_browser',op:'probe',tab,command,target});
  };
  function nav() {
    if (navTimer) return;
    navTimer = setTimeout(() => { navTimer = 0; if (tab) refreshNav(); }, 80);
  }
  function updateTable() {
    if (timer) return;
    timer = setTimeout(() => {timer = 0; if (tab && !styleField && !rowDetails) renderData();}, 110);
  }
  function changePanel(value) {
    styleField = rowDetails = null;
    panel = value;
    filter = ''; showFilter = false;
    if (value === 'storage') command({op:'storage'},device);
    draw();
  }
  function pick() {
    picking = !picking;
    command({op:'pick',enabled:picking});
    nav();
    return picking;
  }
  function select(path) {
    if (!validPath(path)) return;
    if (picking) pick();
    styleField = null;
    command({op:'select',path});
  }
  function rows() {
    const state = active(), selected = state.selected;
    const out = [{kind:'group',label:t('Elements','Элементы'),level:0,run:pick},
      {kind:'search',label:picking?t('Cancel selection','Отменить выбор'):t('Pick an element','Выбрать элемент'),selected:picking,level:0,run:pick}];
    let hidden='';
    let found=false;
    for (const item of state.tree) {
      const {label,path,branch} = item;
      if (hidden && path.startsWith(hidden+'.')) continue;
      hidden = folded.has(path) ? path : '';
      if (path === selected?.path) found = true;
      const row = {kind:'dom',label,level:Math.min(path.split('.').length-1,3),selected:path===selected?.path,run(menu){
        if (branch && menu) {
          if (folded.has(path)) folded.delete(path); else folded.add(path);
          nav();
        } else select(path);
      }};
      if (branch) row.expanded = !hidden;
      out.push(row);
    }
    if (!selected) return out;
    if (!found) out.push({kind:'dom',label:selected.label,level:0,selected:true,run:()=>select(selected.path)});
    out.push({kind:'group',label:t('Styles','Стили')+' · '+selected.width+' × '+selected.height,level:0,run:()=>select(selected.path)});
    if (local(selected.styleSource)) out.push({kind:'code',label:file(selected.styleSource),level:0,run:()=>source({url:selected.styleSource,line:1,column:1})});
    for (const [key,name] of Object.entries(css)) {
      const v = selected.styles[key];
      if (v) out.push({kind:'style',label:name+'   '+v,level:0,run:()=>{
        if (key==='font-family') return;
        styleField = key;
        rowDetails = null;
        draw();
      }});
    }
    if (local(selected.source.url)) out.push({kind:'code',label:t('Open in Code','Открыть в коде'),level:0,run:()=>source(selected.source)});
    return out;
  }
  function receive(msg) {
    if (!tab || msg?.tab!==tab || msg.event!=='probe' || !['desktop','mobile'].includes(msg.device)) return;
    const data = msg.data;
    if (!data || typeof data !== 'object') return;
    const id = clean(data.documentId, 48);
    if (!id || !/^[\d.]+$/.test(id)) return;
    const from = msg.device;
    if (table[from].id !== id) {
      table[from] = newState(id);
      // The phone can finish loading after the user has armed the picker.
      if (picking) command({op:'pick',enabled:true},from);
      if (from===device) {
        folded.clear();
        rowDetails = styleField = null;
        nav();
        draw();
      }
    }
    const state = table[from];
    if (data.type === 'tree' && Array.isArray(data.tree)) {
      state.tree = data.tree.slice(0,116).filter(n=>validPath(n?.path)&&clean(n.label)).map(n=>({
        path:n.path,label:clean(n.label,64),branch:n.branch===true
      }));
      if (from===device) nav();
    } else if (data.type === 'selected' && validPath(data.path)) {
      const styles={};
      for (const key of Object.keys(css)) styles[key]=clean(data.styles?.[key],80);
      state.selected = {path:data.path,label:clean(data.label,64),source:sourceRef(data.source),
        width:num(data.width),height:num(data.height),styleSource:url(data.styleSource),styles};
      if (data.reason==='pick' && picking) {
        picking=false;
        command({op:'pick',enabled:false});
        device=from;
        folded.clear();
        command({op:'select',path:data.path},from==='mobile'?'desktop':'mobile');
        changePanel(panel);
      }
      if (from===device) nav();
    } else if (data.type === 'deselected') {
      state.selected = null;
      if (from===device) { styleField=null; nav(); draw(); }
    } else if (data.type === 'cancel' && picking) {
      pick();
    } else if (data.type === 'storage') {
      state.stores={};
      for (const name of ['localStorage','sessionStorage']) {
        const store = data.stores?.[name];
        if (Array.isArray(store?.keys)) state.stores[name]={keys:store.keys.slice(0,32).map(k=>clean(k,72)),count:num(store.count)};
      }
      if (from===device && panel==='storage') updateTable();
    } else if (['console','network'].includes(data.type) && Array.isArray(data.entries)) {
      const kind=data.type;
      const list=state[kind];
      for (const e of data.entries.slice(0,24)) {
        if (!e || !Number.isSafeInteger(e.seq) || e.seq<=state.latest[kind]) continue;
        state.latest[kind]=e.seq;
        if (paused) continue;
        if (kind==='network') {
          const href = url(e.url);
          if (href) list.push({url:href,name:file(href),kind:clean(e.kind,24),status:num(e.status,599),
            method:methods.includes(e.method)?e.method:'',
            bytes:num(e.bytes,1e12),start:num(e.start),duration:num(e.duration),protocol:clean(e.protocol,24)});
        } else {
          const level = ['debug','log','info','warn','error'].includes(e.level)?e.level:'log';
          list.push({text:clean(e.text,768),level,time:num(e.time,1e13),source:sourceRef(e)});
        }
      }
      if (list.length>180) list.splice(0,list.length-180);
      if (from===device && panel===kind) updateTable();
    }
  }

  const ms = n => n + t(' ms',' мс');
  const size = n => n ? (n < 1024 ? n + t(' B',' Б') : n < 1048576 ? (n/1024).toFixed(1) + t(' KB',' КБ') : (n/1048576).toFixed(1) + t(' MB',' МБ')) : '—';
  const match = s => !filter || s.toLowerCase().includes(filter.toLowerCase());
  const empty = text => body.append(el('div','empty',text));
  function showNetwork() {
    const list = active().network.filter(r=>match([r.url,r.status,r.kind].join(' ')));
    const total = Math.max(1, ...list.map(r=>r.start+r.duration));
    stats.textContent = t('Requests','Запросы')+' · '+list.length+'    '+size(list.reduce((n,r)=>n+r.bytes,0))+'    '+(list.length?ms(total):'—');
    const keys = el('div','request');
    keys.classList.add('hi-keys');
    const markers = el('div','markers');
    for(let i=0;i<5;i++) markers.append(span(ms(Math.round(total*i/5))));
    keys.append(span(t('Name','Имя')),span(t('Status','Статус')),span(t('Type','Тип')),
      span(t('Size','Размер')),span(t('Time','Время')),markers);
    body.append(keys);
    if (!list.length) return empty(filter?t('No matches','Нет совпадений'):t('Reload the page to capture requests.','Обновите страницу, чтобы увидеть запросы.'));
    for (const r of list) {
      const row = el('button','request');
      row.type='button';
      row.title=r.url;
      const waterfall=el('div','waterfall'),bar=el('i','bar');
      bar.style.marginLeft = r.start*100/total+'%';
      bar.style.width = r.duration*100/total+'%';
      waterfall.append(bar);
      const name = el('span','resource');
      name.append(icon(r.kind==='img'?'desktop':r.kind==='fetch'?'network':'source'),span(r.name));
      row.dataset.kind=r.kind;
      row.append(name,span(r.status||'—',r.status>=400?'error':r.status?'ok':'dim'),
        span(r.kind||'—','dim'),span(size(r.bytes)),span(ms(r.duration)),waterfall);
      row.onclick=()=>{rowDetails=r;draw();};
      body.append(row);
    }
  }
  function showConsole() {
    const list = active().console.filter(r=>match([r.level,r.text,r.source.url].join(' ')));
    stats.textContent = String(list.length)+' · '+t('Errors','Ошибки')+' '+list.filter(r=>r.level==='error').length;
    if (!list.length) return empty(filter?t('No matches','Нет совпадений'):t('The page has not logged any messages.','У страницы пока нет сообщений.'));
    for (const entry of list) {
      const row = el('div','message');
      const message=span(entry.text,entry.level);
      row.append(span(new Date(entry.time).toLocaleTimeString(ru?'ru-RU':'en-GB',{hour12:false}),'dim'),span(entry.level,entry.level),message);
      if (local(entry.source.url)) {
        const basename = file(entry.source.url);
        row.append(button('',entry.source.url,()=>source(entry.source),basename+(entry.source.line?':'+entry.source.line:'')));
      }
      body.append(row);
    }
  }
  function showStorage() {
    const stores = active().stores;
    stats.textContent = t('Keys only','Только ключи');
    if (!stores) return empty(t('Reading keys…','Чтение ключей…'));
    const layout=el('div','stores');
    for (const name of ['localStorage','sessionStorage']) {
      const store=stores[name], box=el('div','store');
      box.append(el('b','store-title',name+(store?' · '+store.count:'')));
      if (!store) box.append(span(t('Unavailable','Недоступно'),'dim'));
      else {
        for (const key of store.keys) if (match(key)) box.append(el('code','store-key',key));
        if (!store.count) box.append(span(t('Empty','Пусто'),'dim'));
        if (store.keys.length < store.count) box.append(span(t('Showing the first 32 keys','Показаны первые 32 ключа'),'dim'));
      }
      layout.append(box);
    }
    body.append(layout);
  }
  function detail() {
    const r=rowDetails;
    const box=el('div','detail');
    box.append(el('code','uri',r.url),el('div','meta',[r.kind,r.status||'—',r.protocol,size(r.bytes),ms(r.start)+' → '+ms(r.start+r.duration)].filter(Boolean).join('  ·  ')));
    const actions=el('div','edit');
    if (local(r.url)) actions.append(button('source',r.url,()=>source({url:r.url,line:1,column:1}),t('Open in Code','Открыть в коде')));
    // The WebKit probe caps addresses at 320 characters. Never draft a partial path.
    const draft=window.jdeLinks && r.url.length < 320;
    if (draft) {
      const method=el('select','input');
      method.setAttribute('aria-label',t('HTTP method','Метод HTTP'));
      for (const verb of methods) method.append(new Option(verb,verb));
      method.value=r.method||'GET';
      const name=t('Open in Voyager','Открыть в Voyager');
      actions.append(method,button('network',name,()=>{
        window.jdeLinks.send('voyager','request',{url:r.url,method:method.value});
      },name));
      actions.append(span(r.method?t('Check the method.','Проверьте метод.'):
        t('Method unknown. Check the selection.', 'Метод неизвестен. Проверьте выбор.'),'dim'));
    }
    if (actions.childElementCount) box.append(actions);
    if (window.jdeLinks) box.append(span(draft
      ? t('Draft only. URL parameters, fragment, headers, cookies and body are omitted.',
          'В черновик не попадут параметры URL, фрагмент, заголовки, cookie и тело запроса.')
      : t('This address may be truncated. Open it manually in Voyager.', 'Адрес мог быть обрезан. Откройте его в Voyager вручную.'),'dim'));
    body.append(box);
  }
  function style() {
    const key=styleField, selected=active().selected;
    if (!selected || !key) return;
    const box=el('div','detail'), form=el('form','edit');
    const label=el('label','label',key), input=el('input','input');
    input.value=selected.styles[key];
    input.autocomplete='off'; input.spellcheck=false; input.maxLength=64;
    input.id='hi-css-value'; label.htmlFor=input.id;
    const result=span(t('Temporary, until you leave Inspector.','Временно, до выхода из инспектора.'),'dim');
    function change(value) {
      const pattern=key.endsWith('color')
        ? /^(#[0-9a-f]{3,8}|[a-z]+|(?:rgb|hsl)a?\([\d.,% /]+\))$/i
        : /^(-?[\d.]+(px|%|em|rem|vw|vh)?|normal|bold|auto)( (-?[\d.]+(px|%|em|rem|vw|vh)?|auto)){0,3}$/i;
      if (value!==null && (!pattern.test(value)||!CSS.supports(key,value))) {
        result.textContent=t('Check the CSS value.','Проверьте значение CSS.');
        input.focus();
        return;
      }
      command({op:'style',property:key,value,path:selected.path});
      changePanel(panel);
    }
    form.onsubmit=e=>{e.preventDefault();change(input.value.trim());};
    form.append(label,input);
    if (key.endsWith('color')) {
      const swatch=el('input','color');
      swatch.type='color';
      swatch.setAttribute('aria-label',css[key]);
      const rgb=input.value.match(/^rgba?\((\d+),\s*(\d+),\s*(\d+)/);
      if (rgb) swatch.value='#'+rgb.slice(1).map(n=>Number(n).toString(16).padStart(2,'0')).join('');
      swatch.oninput=()=>{input.value=swatch.value;};
      form.append(swatch);
    }
    const apply = el('button','apply',t('Apply','Применить'));
    apply.type='submit';
    form.append(apply,button('refresh',t('Undo','Отменить'),()=>change(null),t('Undo','Отменить')));
    box.append(el('b','selector',selected.label),form,result);
    body.append(box);
    input.select();
  }
  function renderData() {
    const at = body.scrollTop, follow = panel==='console' && at+body.clientHeight >= body.scrollHeight-12;
    body.replaceChildren();
    if (styleField) return style();
    if (rowDetails) return detail();
    if (panel==='network') showNetwork();
    if (panel==='console') showConsole();
    if (panel==='storage') showStorage();
    body.scrollTop=follow?body.scrollHeight:at;
  }
  function draw() {
    head = el('div','head');
    const panels = el('div','panels');
    for (const [id,label] of Object.entries(tabs)) {
      const b=button(id,label,()=>changePanel(id),label);
      b.setAttribute('aria-pressed',String(panel===id));
      panels.append(b);
    }
    const tools=el('div','tools');
    head.append(panels);
    stats = span('','stats');
    head.append(stats);
    if (styleField || rowDetails) {
      tools.append(button('close',t('Back','Назад'),()=>changePanel(panel),t('Back','Назад')));
    } else {
      const phone=device==='mobile';
      tools.append(button(device,phone?t('Use desktop data','Показать данные компьютера'):t('Use phone data','Показать данные телефона'),()=>{
        device=phone?'desktop':'mobile';
        folded.clear();
        changePanel(panel); nav();
      }));
      if (panel!=='storage') {
        const pause = button(paused?'play':'pause',paused?t('Resume','Продолжить'):t('Pause','Приостановить'),()=>{paused=!paused;draw();});
        pause.setAttribute('aria-pressed',String(paused));
        tools.append(pause,button('clear',t('Clear','Очистить'),()=>{active()[panel]=[];renderData();}));
      }
      tools.append(button('refresh',panel==='storage'?t('Refresh','Обновить'):t('Reload page','Обновить страницу'),
        ()=>panel==='storage'?command({op:'storage'},device):reload()));
      tools.append(button('filter',t('Filter','Фильтр'),()=>{
        showFilter=!showFilter;
        if (!showFilter) filter='';
        draw();
        if (showFilter) head.querySelector('input').focus();
      }));
    }
    tools.append(button('close',t('Close Inspector','Закрыть инспектор'),close));
    head.append(tools);
    if (showFilter&&!styleField&&!rowDetails) {
      const input=el('input','input');
      input.type='search'; input.value=filter; input.maxLength=120;
      input.placeholder=t('Filter','Фильтр');
      input.setAttribute('aria-label',input.placeholder);
      input.oninput=()=>{filter=input.value;renderData();};
      input.onkeydown=e=>{if(e.key==='Escape'){e.stopPropagation();filter='';showFilter=false;draw();}};
      stats.replaceWith(input);
    }
    body = el('div','body');
    root.replaceChildren(head,body);
    renderData();
  }
  function destroy() {
    clearTimeout(timer); clearTimeout(navTimer);
    timer=navTimer=0;
    tab=''; table={desktop:newState(),mobile:newState()};
    folded.clear();
    root.replaceChildren();
  }
  function update(id) {
    if (!id || id===tab) return;
    destroy();
    tab=id;
    picking=paused=showFilter=false; filter='';
    styleField=rowDetails=null;
    device='desktop'; panel='network';
    draw();
    command({op:'snapshot'});
    nav();
  }
  return {update,receive,rows,pick,destroy};
};
