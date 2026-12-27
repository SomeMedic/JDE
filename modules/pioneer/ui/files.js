/* The transfer engine only moves bounded base64 chunks between the broker and SFTP.
   Neither pane grants ambient access to the local filesystem. */
const browserFiles = (() => {
  'use strict';
  const fail = code => { throw new Error(code); };
  const parent = path => path.slice(0, Math.max(0, path.lastIndexOf('/'))) || (path.startsWith('/') ? '/' : '');
  function join(dir, name) {
    if (!name || name === '.' || name === '..' || /[\/\x00-\x1f\x7f\ufffd]/.test(name)) fail('invalid_path');
    return (dir === '/' ? '/' : dir ? dir + '/' : '') + name;
  }
  function sorted(files, key, direction, search) {
    const query = search.trim().toLowerCase();
    return files.filter(f => f.name.toLowerCase().includes(query)).sort((a,b) =>
      Number(b.dir)-Number(a.dir) || direction * (key === 'name' ? a.name.localeCompare(b.name) :
        a[key]-b[key] || a.name.localeCompare(b.name)));
  }
  const rpc = (remote, op, args, call) => call(remote ? op : 'local_' + op, args);

  // Inspect the source tree before creating the destination. Don't follow a link
  // or silently skip inaccessible entries and report the directory as complete.
  async function plan(job, call, checkpoint) {
    const nodes = [{...job.entry, src:job.src, dst:job.dst, depth:0}];
    let total = 0;
    for (const item of nodes) {
      if (item.link) fail('not_a_file');
      if (!item.dir) {
        total += item.size;
        if (!Number.isSafeInteger(total) || total < 0) fail('limit_exceeded');
        continue;
      }
      if (item.depth >= 32) fail('limit_exceeded');
      await checkpoint();
      const result = await rpc(job.remote, 'list', {path:item.src}, call);
      if (job.remote && result.path !== item.src) fail('conflict');
      const files = job.remote ? result.entries : result;
      if (nodes.length + files.length > 4096) fail('limit_exceeded');
      for (const file of files) {
        nodes.push({...file, src:join(item.src,file.name), dst:join(item.dst,file.name), depth:item.depth+1});
      }
    }
    return {nodes, total};
  }

  async function transfer(job, send, checkpoint, progress) {
    // Only a pre-dispatch rejection by the local broker is safe to replay.
    // Wait out its one-second window without blocking the terminal or UI.
    const call=async (op,args)=>{
      try { return await send(op,args); }
      catch (err) {
        if (err.message!=='rate_limited' || !op.startsWith('local_') || op==='local_cancel') throw err;
        await new Promise(resolve=>setTimeout(resolve,1010));
        await checkpoint();
        return send(op,args);
      }
    };
    const {nodes, total} = await plan(job, call, checkpoint);
    let bytes = 0;
    for (const item of nodes) {
      await checkpoint();
      if (item.dir) {
        await rpc(!job.remote, 'mkdir', {path:item.dst}, call);
        continue;
      }
      let offset = 0;
      try {
        do {
          await checkpoint();
          const part = await rpc(job.remote, 'read', {path:item.src,offset}, call);
          const n = part.data.length * 3 / 4 - (part.data.endsWith('==') ? 2 : part.data.endsWith('=') ? 1 : 0);
          if (part.size !== item.size || !Number.isInteger(n) || n < 0 || n > 65536 ||
              (!n && !part.eof) || offset+n > item.size || part.eof !== (offset+n === item.size)) fail('conflict');
          await checkpoint();
          await rpc(!job.remote, 'write', {path:item.dst,offset,data:part.data,last:part.eof}, call);
          offset += n;
          bytes += n;
          progress(bytes, total);
        } while (offset < item.size);
      } catch (e) {
        await Promise.allSettled([rpc(job.remote,'cancel',{path:item.src},call),
          rpc(!job.remote,'cancel',{path:item.dst},call)]);
        throw e;
      }
    }
  }

  if (typeof module === 'object' && module.exports) {
    module.exports = {parent, join, sorted, transfer};
    return;
  }

  const {t,el,icon,button} = P;
  // The locale arrives in the initial state message, after script evaluation.
  let rootName, refresh, close, dateFmt;
  const action = (image,label,fn) => button(image,'',label,fn,'tool');
  const itemButton = (image,label,fn) => button(image,label,label,fn,'pf-item');
  const invoke = fn => () => Promise.resolve().then(fn).catch(P.error);
  const cancelled = 'transfer_cancelled';
  const stamp = () => JSON.stringify([P.host()?.id,P.host()?.user,P.host()?.host,P.host()?.port,P.host()?.pin]);
  const size = bytes => {
    const i = Math.max(0, Math.min(4,Math.floor(Math.log2(bytes || 1) / 10)));
    return +(bytes/1024**i).toFixed(i ? 1 : 0) + ' ' + t('B KB MB GB TB','Б КБ МБ ГБ ТБ').split(' ')[i];
  };
  const filename = entry => {
    const glyph = icon(entry.link ? 'lock' : entry.dir ? 'folder' : 'file');
    glyph.classList.add(entry.dir ? (/^(src|public|config|lib)$/i.test(entry.name) ? 'pf-purple':'pf-gold')
      : /\.(toml|json|ts|rs|md)$/i.test(entry.name) ? 'pf-blue':'pf-purple');
    const label = el('span','pf-filename',glyph,el('b','',entry.name));
    label.title = entry.name;
    return label;
  };

  function pane(remote) {
    return {remote,path:'',entries:null,selected:null,sort:'name',dir:1,search:'',loading:true,revision:0};
  }
  let local = pane(false), remote = pane(true);
  let box, queue, popup, session, editor, active, queueClosed = false, tasks = [];
  const dirty = () => !!editor && editor.value !== editor.original;
  const pending = job => !job.done && !job.failed && !job.cancel;
  const busy = () => dirty() || !!editor?.saving || tasks.some(pending);
  const other = side => side.remote ? local : remote;
  const title = side => side.remote ? P.host()?.name : t('My Mac','Мой Mac');
  const sync = token => { if (!token || P.token() !== token || token !== session) fail('ssh_disconnected'); };
  const unmenu = () => {popup?.remove();popup = null;};

  async function load(side, path = side.path) {
    const token = session, rev = ++side.revision;
    side.loading = true;
    updateActions();
    try {
      const data = await rpc(side.remote,'list',{path},P.call);
      if (token !== session || rev !== side.revision) return;
      const real = side.remote ? data.path : path;
      if (real !== side.path) side.search = '';
      side.path = real;
      side.entries = side.remote ? data.entries : data;
      side.selected = null;
    } catch (err) {
      if (token === session && rev === side.revision) P.error(err);
    } finally {
      if (token === session && rev === side.revision) {
        side.loading = false;
        if (!side.remote || !editor) draw(side);
        updateActions();
      }
    }
  }

  async function go(side,path) {
    if (side.remote && !await closeEditor()) return;
    await load(side,path);
  }

  async function goPath(side) {
    const token = session;
    const value = await P.ask(t('Go to Folder','Перейти к папке'),
      side.remote ? title(side) : rootName, side.path);
    if (value === null) return;
    sync(token);
    return go(side, value);
  }

  async function make(side) {
    const dir = side.path, token = session;
    const name = await P.ask(t('New Folder','Новая папка'), title(side)+' · '+(dir||rootName));
    if (name === null) return;
    sync(token);
    await rpc(side.remote,'mkdir',{path:join(dir,name)},P.call);
    if (session === token && side.path === dir) await load(side);
  }

  async function mutate(side, remove) {
    const selected = side.selected, dir = side.path, token = session;
    const path = join(dir,selected.name);
    if (remove) {
      const label = t('Delete','Удалить');
      if (!await P.confirm(t('Permanently delete?','Удалить безвозвратно?'), title(side)+' · '+path,label,true)) return;
      sync(token);
      await P.call('remove',{path});
    } else {
      const name = await P.ask(t('Rename','Переименовать'), title(side)+' · '+path,selected.name);
      if (name === null || name === selected.name) return;
      sync(token);
      await P.call('rename',{path,to:join(dir,name)});
    }
    if (token === session && side.path === dir) await load(side);
  }

  function menu(side) {
    if (popup) {unmenu();return;}
    popup = el('div','pf-menu');
    const option = (glyph,label,fn) => popup.append(itemButton(glyph,label,() => {unmenu();return fn();}));
    option('search',t('Find in Folder','Найти в папке'),()=>filter(side));
    option('home',t('Go to Folder','Перейти к папке'),()=>goPath(side));
    if (side.entries) {
      option('folder-plus',t('New Folder','Новая папка'),()=>make(side));
      if (side.remote) {
        option('terminal',t('Open Terminal Here','Открыть терминал здесь'),()=>P.shell(side.path));
        option('bookmark',t('Bookmark Project','В закладки'),()=>P.bookmark(side.path));
        if (side.selected) {
          if (!side.selected.dir && !side.selected.link) option('edit',t('Edit','Редактировать'),()=>edit(side.selected));
          option('edit',t('Rename','Переименовать'),()=>mutate(side,false));
          option('trash',t('Delete','Удалить'),()=>mutate(side,true));
        }
      }
    }
    side.dom.append(popup);
    popup.querySelector('button')?.focus();
    popup.onfocusout = e => {if (e.relatedTarget && !popup?.contains(e.relatedTarget)) unmenu();};
  }

  function filter(side) {
    const input = side.dom.querySelector('input[type=search]');
    if (!input) return;
    input.hidden=false;
    input.focus();
    input.select();
  }

  function openEntry(side,file) {
    if (!file || side.loading) return;
    if (file.dir) return go(side,join(side.path,file.name));
    if (file.link) return;
    if (side.remote) return edit(file);
    side.send.focus();
  }

  function updateActions() {
    for (const side of [local,remote]) {
      const destination=other(side);
      if (side.send) side.send.hidden = !side.selected || side.selected.link || !!editor ||
        side.loading || destination.loading || !destination.entries;
    }
  }

  function rows(side) {
    const selected = side.selected;
    const files = sorted(side.entries || [],side.sort,side.dir,side.search);
    const list = side.list;
    list.replaceChildren();
    if (!files.length) {
      list.append(el('p','pf-message muted', side.loading ? t('Loading…','Загрузка…') : !side.entries ?
        t('Folder unavailable','Папка недоступна') : side.search ? t('No matches','Ничего не найдено') :
        t('Empty folder','Пустая папка')));
    }
    const select = (index,focus) => {
      const cur=list.children[index];
      if (!cur || !files[index]) return;
      const prev=list.querySelector('[aria-selected=true]');
      if (prev) {prev.setAttribute('aria-selected','false');prev.tabIndex=-1;}
      cur.setAttribute('aria-selected','true');
      list.tabIndex=-1;
      cur.tabIndex=0;
      side.selected=files[index];
      if (focus) cur.focus();
      updateActions();
    };
    list.tabIndex=0;
    list.onkeydown = e => {
      const i=files.indexOf(side.selected);
      if (['ArrowDown','ArrowUp','Home','End'].includes(e.key)) {
        e.preventDefault();
        select(e.key==='End' ? files.length-1 : e.key==='Home' ? 0 : e.key==='ArrowUp' ?
          Math.max(i-1,0) : Math.min(i+1,files.length-1),true);
      } else if (e.key==='Enter' && i>=0) {
        e.preventDefault();invoke(()=>openEntry(side,files[i]))();
      } else if (e.key==='Backspace' && side.path) {
        e.preventDefault();invoke(()=>go(side,parent(side.path)))();
      }
    };
    for (const [i,file] of files.entries()) {
      const row=el('div','pf-row pf-grid',filename(file),el('span','',file.dir || file.link ? '—' : size(file.size)),
        el('span','',file.mtime ? dateFmt.format(new Date(file.mtime*1000)) : '—'));
      row.tabIndex=-1;
      row.setAttribute('role','option');
      row.setAttribute('aria-selected','false');
      row.onclick=()=>select(i,true);
      row.ondblclick=invoke(()=>openEntry(side,file));
      row.oncontextmenu=e=>{e.preventDefault();select(i,true);unmenu();menu(side);};
      list.append(row);
    }
    side.selected=null;
    if (selected && files.includes(selected)) select(files.indexOf(selected),false);
    updateActions();
  }

  function draw(side) {
    if (!side.dom) return;
    unmenu();
    if (side.remote && editor) return drawEditor();
    const name=title(side), path=side.path || (side.remote ? '~' : rootName);
    const enter=action('home',t('Home','Домой'),()=>go(side,''));
    const jump=button('',path,path,()=>goPath(side),'pf-jump');
    const up=action('arrow-up',t('Parent Folder','На уровень выше'),()=>go(side,parent(side.path)));
    up.disabled=!side.path || side.path==='/';
    const address=el('div','grow pf-address',el('strong','row',icon(side.remote ? 'server':'laptop'),el('b','',name)),
      el('div','pf-path',enter,jump,up));
    const send=side.remote?t('Download','Скачать'):t('Send','Отправить');
    side.send=button(side.remote?'arrow-left':'arrow-right',send,send,()=>enqueue(side),'primary pf-send');
    const mkdir=action('folder-plus',t('New Folder','Новая папка'),()=>make(side));
    mkdir.disabled=!side.entries;
    const tools=el('div','pf-top',address,side.send,mkdir,
      action('refresh',refresh,()=>load(side)),action('more',t('More','Ещё'),()=>menu(side)));
    const search=el('input','pf-search');
    search.type='search';
    search.placeholder=t('Find in Folder','Найти в папке');
    search.setAttribute('aria-label',search.placeholder);
    search.hidden=!side.search;
    search.value=side.search;
    search.oninput=()=>{side.search=search.value;rows(side);};
    search.onkeydown=e=>{if(e.key==='Escape'){e.stopPropagation();search.hidden=true;side.search=search.value='';rows(side);side.list.focus();}};
    const header=el('div','pf-grid pf-head');
    for (const [key,label] of [['name',t('Name','Имя')],['size',t('Size','Размер')],['mtime',t('Modified','Изменён')]]) {
      header.append(button(side.sort===key ? (side.dir===1?'chevron-down':'chevron-up'):'',label,label,()=>{
        side.dir=side.sort===key?-side.dir:1;side.sort=key;draw(side);
      }));
    }
    side.list=el('div','pf-list');
    side.list.setAttribute('role','listbox');
    side.list.setAttribute('aria-label',name+' · '+path);
    side.dom.replaceChildren(tools,search,header,side.list);
    rows(side);
  }

  function pause(job,paused) {
    job.paused=paused;
    if (!paused) job.resume?.();
  }
  function cancel(job) {
    job.cancel=true;
    pause(job,false);
  }
  function progressNode(job) {
    if (job.failed) return el('span','pf-error',job.failed==='conflict' ?
      t('Conflict','Конфликт') : t('Failed','Ошибка'));
    if (job.done) return el('span','row pf-done',icon('check'),t('Done','Готово'));
    if (job.cancel) return el('span','muted',t('Canceled','Отменено'));
    if (job.paused) return el('span','muted',t('Paused','Пауза'));
    if (job!==active) return el('span','muted',t('Queued','В очереди'));
    const bar=el('progress','grow');
    bar.setAttribute('aria-label',job.entry.name);
    const percent=el('span',''), rate=el('span','pf-rate');
    job.paint=()=>{
      if (!job.total) return;
      bar.value=job.bytes/job.total;
      percent.textContent=Math.floor(bar.value*100)+'%';
      rate.textContent=size(job.bytes*1000 / Math.max(1,performance.now()-job.started))+t('/s','/с');
    };
    job.paint();
    return el('div','row',bar,percent,rate);
  }
  function drawQueue() {
    if (!queue) return;
    const live=tasks.filter(pending), pauseAll=live.some(j=>!j.paused);
    const toggle=(paused,fn)=>action(paused?'play':'pause',paused?t('Resume','Продолжить'):t('Pause','Пауза'),fn);
    const label=t('Transfers','Передачи');
    const top=el('div','row pf-qtitle',button(queueClosed?'chevron-up':'chevron-down',label,label,()=>{
      queueClosed=!queueClosed;drawQueue();
    }),el('small','',String(tasks.length)),el('span','grow'),live.length ?
      toggle(!pauseAll,()=>{live.forEach(job=>pause(job,pauseAll));drawQueue();}) : null);
    queue.classList.toggle('pf-collapsed',queueClosed || !tasks.length);
    queue.replaceChildren(top);
    if (queueClosed || !tasks.length) return;
    const list=el('div','pf-jobs');
    for (const job of tasks) {
      const title=el('span','pf-route',job.route);
      title.title=job.src+' → '+job.dst;
      const controls=el('div','row',pending(job) ? toggle(job.paused,()=>{
        pause(job,!job.paused);drawQueue();
      }):null,action('x',pending(job)?t('Cancel','Отменить'):close,()=>{
        if (pending(job)) cancel(job);
        else tasks=tasks.filter(item=>item!==job);
        drawQueue();
      }));
      list.append(el('div','pf-job',icon(job.done?'check':job.remote?'arrow-left':'arrow-right'),
        filename(job.entry),title,progressNode(job),controls));
    }
    queue.append(list);
  }
  async function pump() {
    if (active) return;
    const job=tasks.find(pending);
    if (!job) return;
    active=job;
    job.started=performance.now();
    drawQueue();
    const checkpoint=async()=>{
      while (job.paused && !job.cancel) await new Promise(resolve=>job.resume=resolve);
      if (job.cancel) fail(cancelled);
      sync(job.token);
    };
    const request=async(op,args)=>{
      if (op!=='local_cancel') sync(job.token);
      return P.call(op,args);
    };
    try {
      await transfer(job,request,checkpoint,(bytes,total)=>{
        job.bytes=bytes;job.total=total;
        if (!job.last || performance.now()-job.last>=100) {
          job.last=performance.now();job.paint?.();
        }
      });
      job.done=true;
    } catch (err) {
      if (!job.cancel) {
        job.failed=err.message || 'sftp_failed';
        if (session===job.token) P.error(err);
      }
    } finally {
      active=null;
      if (session===job.token) {
        const dest=job.remote?local:remote;
        if (dest.path===parent(job.dst) && !dest.loading) void load(dest);
        drawQueue();
      }
      void pump();
    }
  }
  async function enqueue(source) {
    const entry=source.selected, dest=other(source), token=session;
    if (!entry || entry.link || !dest.entries || source.loading || dest.loading) return;
    if (tasks.filter(pending).length>=32) fail('limit_exceeded');
    const src=join(source.path,entry.name), target=dest.path;
    let name=entry.name;
    if (dest.entries.some(f=>f.name===name)) {
      name=await P.ask(t('Name already in use','Имя уже занято'),t('Copy as','Скопировать как'),name);
      if (name===null) return;
    }
    const dst=join(target,name);
    if (entry.dir || (!source.remote && P.host()?.protected)) {
      const description=title(source)+' · '+src+' → '+title(dest)+' · '+dst;
      const note=entry.dir ? t(' Only accessible files are copied. Canceling keeps completed files.',
        ' Копируются только доступные файлы. При отмене завершённые файлы останутся.'):'';
      if (!await P.confirm(t('Copy files?','Скопировать файлы?'),description+note,t('Copy','Скопировать'))) return;
    }
    sync(token);
    if (tasks.some(j=>pending(j) && j.remote===source.remote && j.dst===dst)) fail('conflict');
    if (tasks.length>=64) tasks.splice(tasks.findIndex(j=>!pending(j)),1);
    tasks.push({entry,src,dst,route:title(source)+' → '+title(dest),remote:source.remote,token});
    queueClosed=false;
    drawQueue();
    void pump();
  }

  const normalize = text => text.replace(/\r\n?/g,'\n');
  async function closeEditor() {
    const old=editor;
    if (!old) return true;
    if (old.saving || (dirty() && !await P.confirm(t('Discard edits?','Сбросить правки?'),
        old.name,t('Discard','Сбросить'),true)) || editor!==old) return false;
    editor=null;
    draw(remote);
    return true;
  }
  async function edit(entry) {
    const token=session, name=join(remote.path,entry.name), revision=remote.revision;
    const data=await P.call('editor_open',{path:name});
    sync(token);
    if (revision!==remote.revision || editor) return;
    const text=normalize(data.text);
    editor={name,stamp:stamp(),original:text,value:text,digest:data.digest,
      newline:data.text.includes('\r\n')?'\r\n':data.text.includes('\r')?'\r':'\n'};
    draw(remote);
    updateActions();
  }

  async function save(doc,copy=false) {
    if (doc.saving || editor!==doc || !dirty()) return;
    const token=session;
    const text=doc.value.replaceAll('\n',doc.newline);
    const bytes=new TextEncoder().encode(text);
    if (bytes.length>192*1024) fail('limit_exceeded');
    let target=doc.name;
    if (copy) {
      const name=await P.ask(t('Save a Copy','Сохранить копию'),title(remote),doc.name.split('/').pop()+'.copy');
      if (name===null) return;
      target=join(parent(doc.name),name);
    }
    if (P.host()?.protected && !await P.confirm(t('Save remote file?','Сохранить удалённый файл?'),
      title(remote)+' · '+target,t('Save','Сохранить'))) return;
    sync(token);
    if (doc!==editor || doc.stamp!==stamp()) return;
    // A save-as streams to the same SFTP upload slot used by the queue.
    if (copy && tasks.some(pending)) fail('transfer_busy');
    doc.saving=true;
    drawEditor();
    try {
      if (copy) {
        for(let i=0;i<bytes.length || !i;i+=32768) {
          sync(token);
          const data=btoa(String.fromCharCode(...bytes.subarray(i,i+32768)));
          await P.call('write',{path:target,offset:i,data,last:i+32768>=bytes.length});
        }
        sync(token);
        const saved=await P.call('editor_open',{path:target});
        sync(token);
        if (saved.text!==text) fail('conflict');
        doc.name=target;
        doc.digest=saved.digest;
      } else {
        const saved=await P.call('editor_save',{path:target,text,digest:doc.digest});
        sync(token);
        doc.digest=saved.digest;
      }
      doc.original=normalize(text);
      doc.conflict=false;
      P.toast(t('Saved','Сохранено'));
      void load(remote);
    } catch (error) {
      if (copy && session===token) await P.call('cancel',{path:target}).catch(()=>{});
      if (!copy && error.message==='conflict') doc.conflict=true;
      else throw error;
    } finally {
      doc.saving=false;
      if (token===session && doc===editor) drawEditor();
    }
  }

  function drawEditor() {
    const doc=editor;
    const saveLabel=t('Save','Сохранить');
    const saveButton=button('save',saveLabel,saveLabel,()=>save(doc),'primary');
    const label=el('b','grow',title(remote)+' · '+doc.name);
    label.title=label.textContent;
    const top=el('div','row pf-editor-title',action('x',close,closeEditor),label,saveButton);
    const text=el('textarea','pf-text');
    text.spellcheck=false;
    text.autocorrect='off';
    text.autocapitalize='off';
    text.wrap='off';
    text.setAttribute('aria-label',doc.name);
    text.readOnly=!!doc.saving;
    text.value=doc.value;
    const changed=()=>{
      doc.value=text.value;
      saveButton.disabled=!dirty() || !!doc.saving || !!doc.conflict;
      label.textContent=(dirty()?'● ':'')+label.title;
    };
    text.oninput=changed;
    text.onkeydown=e=>{
      if ((e.metaKey||e.ctrlKey) && e.key.toLowerCase()==='s') {
        e.preventDefault();e.stopPropagation();
        if (!saveButton.disabled) invoke(()=>save(doc))();
      }
      if (e.key==='Tab' && !e.shiftKey && !text.readOnly) {
        e.preventDefault();text.setRangeText('\t',text.selectionStart,text.selectionEnd,'end');changed();
      }
    };
    changed();
    remote.dom.replaceChildren(top);
    if (doc.conflict) {
      const copy=t('Save a Copy','Сохранить копию'),reload=t('Reload','Перечитать');
      remote.dom.append(el('div','pf-conflict',
        el('b','',t('The remote file changed. Your edits are kept here.','Файл на сервере изменён. Ваши правки сохранены в окне.')),
        button('save',copy,copy,()=>save(doc,true)),button('refresh',reload,reload,async()=>{
          if (!await P.confirm(t('Discard edits?','Сбросить правки?'),doc.name,reload,true)) return;
          const token=session;
          const data=await P.call('editor_open',{path:doc.name});
          sync(token);
          if (editor!==doc) return;
          doc.digest=data.digest;doc.original=doc.value=normalize(data.text);doc.conflict=false;
          doc.newline=data.text.includes('\r\n')?'\r\n':data.text.includes('\r')?'\r':'\n';
          drawEditor();
        })));
    }
    remote.dom.append(text);
    if (!doc.saving && text.isConnected) text.focus();
  }

  function reset(keep=false) {
    for (const job of tasks) cancel(job);
    tasks=[];
    unmenu();
    if (!keep || !dirty()) editor=null;
    else editor.saving=false;
    box=null;queue=null;session=null;
    local=pane(false);remote=pane(true);
  }
  function render(root) {
    if (session!==P.token()) {
      reset(true);
      if (editor?.stamp!==stamp()) editor=null;
      session=P.token();
    }
    if (!session) return;
    if (!box) {
      rootName=t('Project','Проект');refresh=t('Refresh','Обновить');close=t('Close','Закрыть');
      dateFmt=new Intl.DateTimeFormat(t('en-US','ru-RU'),{day:'numeric',month:'short',hour:'2-digit',minute:'2-digit'});
      local.dom=el('section','pf-side');
      remote.dom=el('section','pf-side pf-remote');
      const panes=el('div','pf-panes',local.dom,remote.dom);
      queue=el('section','pf-queue');
      box=el('div','pf',panes,queue);
      box.onpointerdown=e=>{if (!e.target.closest('.pf-menu,.pf-top>.tool:last-child')) unmenu();};
      box.onkeydown=e=>{
        if (e.key==='Escape') unmenu();
        if ((e.metaKey||e.ctrlKey) && e.key.toLowerCase()==='f' && !editor) {
          e.preventDefault();filter(remote.dom.contains(e.target)?remote:local);
        }
      };
      draw(local);draw(remote);drawQueue();
      void load(local);void load(remote,editor ? parent(editor.name):'');
    }
    root.replaceChildren(box);
  }
  return {render,open:path=>go(remote,path),reset:()=>reset(),lost:()=>reset(true),busy,dirty,cwd:()=>remote.path};
})();
