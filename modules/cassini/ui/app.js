(() => {
  const api=acquireVsCodeApi();
  const post=m=>api.postMessage(m);
  const $=id=>document.getElementById(id);
  const t=(en,ru)=>russian?ru:en;
  const nameOf=path=>path.split('/').at(-1);
  const parent=path=>path.split('/').slice(0,-1).join('/');
  const {clamp,label}=Reader;
  const el=(tag,cls='',text)=>{
    const node=document.createElement(tag);
    if(cls)node.className=cls;
    if(text!==undefined)node.textContent=text;
    return node;
  };
  const paths={
    prev:'M6 15l6-6 6 6',next:'M6 9l6 6 6-6',left:'M15 5l-7 7 7 7',right:'M9 5l7 7-7 7',
    plus:'M4 12h16M12 4v16',minus:'M4 12h16',close:'M6 6l12 12M18 6 6 18',
    folder:'M3 19V5h7l3 3h8v11z',refresh:'M20 11a8 8 0 1 0-1.4 6M20 4v7h-7',
    bookmark:'M6 21V5q0-2 2-2h8q2 0 2 2v16l-6-4z',
    search:'M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0ZM16 16l5 5',
    atlas:'M6 3h9l4 4v14H5V3zM14 3v5h5M9 12h6m-6 4h5',
    spread:'M12 6Q8 3 2 5v14q5-2 10 1 5-3 10-1V5q-6-2-10 1v14',
    split:'M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM12 4v16M6 8h3m-3 4h2',
    info:'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 11v5m0-8v-.2',
    list:'M3 6h2m4 0h12M3 12h2m4 0h12M3 18h2m4 0h12',
    more:'M4 12h.1M12 12h.1m7.9 0h.1',
  };
  function icon(k,solid=false,size=18){
    const ns='http://www.w3.org/2000/svg',svg=document.createElementNS(ns,'svg'),p=document.createElementNS(ns,'path');
    for(const [attr,v] of Object.entries({width:size,height:size,viewBox:'0 0 24 24',fill:solid?'currentColor':'none',
      stroke:'currentColor','stroke-linecap':'round','stroke-linejoin':'round','stroke-width':k==='more'?4:2,'aria-hidden':true}))svg.setAttribute(attr,v);
    p.setAttribute('d',paths[k]);svg.append(p);return svg;
  }
  function decorate(b,k,title,on){
    b.title=title;b.setAttribute('aria-label',title);
    if(k)b.replaceChildren(icon(k,on&&k==='bookmark'));
    if(on!==undefined)b.setAttribute('aria-pressed',String(on));
    return b;
  }
  function button(action,k,title,on,cls=''){
    const b=decorate(el('button',cls),k,title,on);
    b.dataset.action=action;
    if(!k)b.textContent=title;
    return b;
  }
  function group(...children){
    const g=el('div','group');
    g.append(...children.filter(Boolean));
    return g;
  }
  let russian=false,ready=false,hasNav=false,queuedPath='',revision=0,project='',recent=[],folder='',entries=[];
  let doc=null,pos=null,epoch=0,draw=0,searchRun=0,batch=0,navRevision=0,navClicks=[],hits=[],scanning=false;
  let saveTimer,noticeTimer,searchTimer,resizeTimer,scale=1,queryErrors=0,cancelReview;
  const stride=10;
  // One request in flight. Page turns and saves jump ahead of indexing and thumbnails.
  let serial=0,flight=null;
  const queue=[];
  function rpc(operation,args,background=false){
    return new Promise((resolve,reject)=>{
      const job={id:String(++serial),operation,args,resolve,reject,background,epoch};
      const i=background?-1:queue.findIndex(x=>x.background);
      if(i<0)queue.push(job);else queue.splice(i,0,job);
      pump();
    });
  }
  function pump(){
    if(flight)return;
    while(queue.length){
      const item=queue.shift();
      if(item.epoch!==epoch && !['save','forget'].includes(item.operation)){
        item.reject(new Error('stale_document'));continue;
      }
      flight=item;
      flight.timer=setTimeout(()=>answer({id:item.id,error:'timeout'}),60000);
      post({action:'cassini',id:item.id,operation:item.operation,args:item.args,revision});
      break;
    }
  }
  function answer(m){
    if(!flight||m.id!==flight.id)return;
    const item=flight;
    if(m.kind==='part'){
      (item.chunks??=[]).push(m.chunk);
      if(!m.last){post({action:'cassini',id:m.id,operation:'part'});return;}
      try{m.result=JSON.parse(item.chunks.join(''));}catch{m.error='invalid_document';}
    }
    clearTimeout(item.timer);flight=null;
    if(m.error)item.reject(new Error(m.error));
    else{
      if(['save','forget'].includes(item.operation))revision=m.result.revision;
      item.resolve(m.result);
    }
    pump();
  }
  function notify(text,persistent=false) {
    clearTimeout(noticeTimer);
    (doc?$('reader'):document.body).append($('notice'));
    $('notice').querySelector('span').textContent=text;
    $('notice').hidden=!text;
    if(!persistent)noticeTimer=setTimeout(()=>$('notice').hidden=true,5500);
  }
  function error(e){
    if(e.message==='stale_document')return;
    const code=e.message;
    let msg;
    if(code==='conflict')msg=t('The document or reading list changed. Reopen Cassini before saving your place.','Документ или список чтения изменился. Откройте Cassini заново, чтобы сохранить позицию.');
    else if(code.includes('encrypt'))msg=t('This document is password-protected. Open an unencrypted copy.','Документ защищён паролем. Откройте копию без шифрования.');
    else if(code==='document_too_large'||code==='limit_exceeded')msg=t('The file or page exceeds the preview limit. Documents can be up to 64 MiB.','Файл или страница превышает лимит просмотра. Размер документа ограничен 64 МиБ.');
    else if(['invalid_document','unsupported_format'].includes(code))msg=t('Cannot read this document. Check its format and whether it is damaged.','Не удалось прочитать документ. Проверьте его формат и целостность.');
    else if(code==='not_found')msg=t('File not found. It may have moved.','Файл не найден. Возможно, его переместили.');
    else if(code==='timeout')msg=t('Reading took too long. Try opening the document again.','Чтение заняло слишком много времени. Попробуйте снова открыть документ.');
    else if(code==='invalid_data')msg=t('Could not load or save your reading position.','Не удалось загрузить или сохранить позицию чтения.');
    else msg=t('Check that this project is trusted and the document is readable.','Проверьте доверие к проекту и доступ к документу.');
    notify(msg,true);
  }
  function warning(){
    const messages=[];
    if(doc.changed)messages.push(t('The file has changed. Check your bookmarks.','Файл изменился. Проверьте позиции закладок.'));
    if(doc.format!=='pdf')messages.push(doc.format==='doc'
      ? t('Word 97–2003 preview. Layout, floating objects, headers and footnotes may differ or be missing.','Просмотр Word 97–2003. Вёрстка может отличаться, часть объектов, колонтитулов и сносок может отсутствовать.')
      : t('Office preview. Pagination and formatting may differ.','Предпросмотр документа. Разбивка на страницы и оформление могут отличаться.'));
    if(doc.omitted||doc.warnings?.length>1)messages.push(t('Some images or objects are unavailable.','Некоторые изображения или объекты недоступны.'));
    if(doc.textUnavailable)messages.push(t('This page has no readable text layer.','На странице нет доступного текстового слоя.'));
    if(messages.length)notify(messages.join(' '));
  }
  function save(now=false){
    clearTimeout(saveTimer);
    if(!doc||!pos)return;
    const path=doc.path;
    const task=()=>{
      const position={...pos,bookmarks:pos.bookmarks.slice()};
      recent=[{path,page:pos.page},...recent.filter(r=>r.path!==path)].slice(0,48);
      return rpc('save',{path,position}).catch(error);
    };
    if(now)return task();
    saveTimer=setTimeout(task,200);
  }
  function leave(){
    cancelReview?.();
    if(doc)save(true);
    doc=null;pos=null;epoch++;draw++;searchRun++;batch=0;hits=[];scanning=false;
    clearTimeout(searchTimer);
    $('reader').hidden=true;$('stage').replaceChildren();$('notice').hidden=true;
    $('find').hidden=true;$('popup').hidden=true;$('reader').className='';
    $('busy').hidden=true;
  }
  function showFiles(){
    leave();
    rpc('close',{path:''}).catch(error);
    $('home').hidden=false;
    publish('files',[]);
    hostMode('atlas');
    list(folder);
  }
  function fileButton(path,dir,page,size){
    const row=el('div','entry'),btn=el('button');
    const ext=path.split('.').at(-1).toLowerCase();
    btn.append(dir?icon('folder'):el('span','tag '+ext,ext.toUpperCase()),el('span','name',nameOf(path)));
    btn.title=path;
    const detail=page?t('Page ','Стр. ')+page:dir?'':size>=1048576?(size/1048576).toFixed(1)+t(' MiB',' МиБ'):Math.ceil(size/1024)+t(' KiB',' КиБ');
    if(dir)btn.append(el('small','',t('Folder','Папка')));else btn.append(el('small','',detail));
    btn.onclick=()=>dir?list(path):open(path);
    row.append(btn);
    if(page){
      const forget=button('forget','close',t('Remove from recent','Убрать из недавних'));
      forget.onclick=async()=>{
        try{await rpc('forget',{path});recent=recent.filter(r=>r.path!==path);renderFiles();}catch(e){error(e);}
      };
      row.append(forget);
    }
    return row;
  }
  function renderFiles(){
    if($('home').hidden)return;
    const q=$('filter').value.toLowerCase();
    $('recent').replaceChildren();
    const rows=[];
    const chosen=recent.filter(r=>r.path.toLowerCase().includes(q)).slice(0,5);
    if(chosen.length){
      $('recent').append(el('h2','',t('Continue reading','Продолжить чтение')));
      for(const {path,page} of chosen){
        $('recent').append(fileButton(path,false,page));
        rows.push([{kind:'document',label:label(nameOf(path)),count:page},()=>open(path)]);
      }
    }
    $('directory').replaceChildren();
    const parts=folder?folder.split('/'):[];
    [project,...parts].forEach((part,i)=>{
      const b=el('button','',part);
      b.onclick=()=>list(parts.slice(0,i).join('/'));
      if(i)$('directory').append(icon('right',false,14));
      $('directory').append(b);
    });
    const filtered=entries.filter(f=>f.name.toLowerCase().includes(q));
    $('files').replaceChildren();
    $('empty').textContent=filtered.length?'':q?t('No matching documents here.','В этой папке совпадений нет.'):
      t('Open a PDF, DOC, DOCX or ODT from your project files.','Откройте PDF, DOC, DOCX или ODT из файлов проекта.');
    let count=0;
    function more(){
      for(const item of filtered.slice(count,count+100)){
        const path=folder?folder+'/'+item.name:item.name;
        $('files').append(fileButton(path,item.dir,0,item.size));
      }
      count+=100;
      if(count<filtered.length){
        const b=el('button','',t('Show more','Показать ещё'));
        b.onclick=()=>{b.remove();more();};$('files').append(b);
      }
    }
    more();
    for(const file of filtered.filter(f=>!f.dir).slice(0,100)){
      const path=folder?folder+'/'+file.name:file.name;
      if(!chosen.some(r=>r.path===path))rows.push([{kind:'document',label:label(file.name)},()=>open(path)]);
    }
    publish('files',rows);
  }
  let listing=0;
  async function list(path){
    const token=++listing;
    try{
      const data=await rpc('list',{path});
      if(token!==listing||$('home').hidden)return;
      entries=data.sort((a,b)=>Number(b.dir)-Number(a.dir)||a.name.localeCompare(b.name,undefined,{numeric:true}));
      folder=path;$('filter').value='';renderFiles();
    }catch(e){
      if(token!==listing)return;
      if(path){list('');}else{entries=[];renderFiles();}
      error(e);
    }
  }

  function reviewLink(file,link,review){
    const dialog=$('linkReview'),input=$('reviewPage');
    $('reviewTitle').textContent=t('Check the Mission link','Проверьте ссылку из Mission');
    $('reviewPath').textContent=label(file.path);
    const reason=[];
    if(review.unversioned)reason.push(t('This older link does not identify a file version.', 'В старой ссылке нет версии файла.'));
    if(review.changed)reason.push(t('This document changed after it was linked.', 'Содержимое документа изменилось после создания ссылки.'));
    if(review.missingPage)reason.push(t('Page '+link.page+' no longer exists.', 'Страницы '+link.page+' больше нет.'));
    reason.push(t('Choose a page to open. The task link will stay unchanged.', 'Выберите страницу. Ссылка в задаче останется прежней.'));
    $('reviewReason').textContent=reason.join(' ');
    $('reviewLabel').textContent=t('Page','Страница')+' (1–'+file.pages+')';
    input.max=file.pages;
    input.value=review.missingPage?'':link.page;
    $('reviewOpen').textContent=t('Open Page','Открыть страницу');
    $('reviewCancel').textContent=t('Choose Another Document','Выбрать другой документ');
    return new Promise(resolve=>{
      function finish(page){
        dialog.oncancel=$('reviewCancel').onclick=dialog.querySelector('form').onsubmit=null;
        cancelReview=null;
        dialog.close();
        resolve(page);
      }
      cancelReview=()=>finish(null);
      dialog.oncancel=$('reviewCancel').onclick=cancelReview;
      dialog.querySelector('form').onsubmit=e=>{e.preventDefault();finish(input.valueAsNumber);};
      dialog.showModal();
      input.focus();
    });
  }
  async function open(path,link){
    leave();$('home').hidden=true;
    const token=epoch;
    $('busy').textContent=t('Opening ','Открываем ')+nameOf(path);$('busy').hidden=false;
    try{
      const file=await rpc('open',{path});
      if(token!==epoch)return;
      if(file.format!=='pdf'){
        await document.fonts.ready;
        const content=await Office.paginate(file.blocks,()=>token===epoch);
        if(token!==epoch)return;
        file.sheets=content.pages;file.pages=content.pages.length;
        file.outline=content.outline;file.omitted=content.omitted;
        delete file.blocks;
      }
      folder=parent(path);
      let linkedPage=link?.page;
      const review=link&&Reader.linkReview(link,file);
      if(review){
        $('busy').hidden=true;
        linkedPage=await reviewLink(file,link,review);
        if(token!==epoch)return;
        if(!linkedPage){showFiles();$('filter').focus();return;}
      }
      doc=Object.assign(file,{cache:new Map(),pending:new Map(),thumbs:new Map(),texts:new Map()});
      pos=Reader.position(file.position,file.pages);
      if(linkedPage){
        // A saved search would otherwise jump back to its last match.
        Object.assign(pos,{page:linkedPage,offset:0,section:'pages',query:'',hit:0});
      }
      batch=pos.section==='pages'?Math.floor((pos.page-1)/stride):0;
      $('reader').hidden=false;$('busy').hidden=true;
      $('query').value=pos.query;
      $('find').hidden=pos.section!=='search';
      $('reader').className=pos.mode;
      toolbar();publishNav();hostMode(pos.mode);warning();
      await display();
      if(token!==epoch)return;
      if(pos.query)search(true);
      save(true);
    }catch(e){
      if(token!==epoch)return;
      showFiles();
      if(link&&e.message==='not_found'){
        notify(t('The linked file was not found. Choose another document and link its page to Mission.',
          'Связанный файл не найден. Выберите другой документ и свяжите его страницу с задачей Mission.'),true);
        $('filter').focus();
      }else error(e);
    }
  }
  const hostMode=mode=>{if(hasNav)post({action:'cassini_mode',mode});};
  function publish(section,items){
    if(!hasNav)return;
    navClicks=items.map(i=>i[1]);
    const rows=items.map(([data])=>({level:0,...data,label:label(data.label)}));
    post({action:'cassini_navigator',revision:++navRevision,title:doc?label(nameOf(doc.path)):'Cassini',
      page:pos?.page||1,pages:doc?.pages||0,query:label(pos?.query||''),section,rows});
  }
  function publishNav(){
    if(!doc||!hasNav)return;
    const {section,page,bookmarks}=pos;
    const items=[];
    const add=(data,action)=>items.push([data,action]);
    const flip=delta=>()=>{batch+=delta;publishNav();previews();};
    if(section==='pages'){
      const first=batch*stride+1,last=Math.min(doc.pages,first+stride-1);
      if(first>1)add({kind:'previous',label:t('Previous pages','Предыдущие страницы')},flip(-1));
      for(let p=first;p<=last;p++){
        add({kind:'page',label:String(p),count:p,selected:page===p,live:bookmarks.includes(p),thumbnail:doc.thumbs.get(p)},()=>go(p));
      }
      if(last<doc.pages)add({kind:'more',label:t('More pages','Следующие страницы')},flip(1));
    }else{
      const source=section==='outline'?doc.outline:section==='bookmarks'?bookmarks.map(p=>({page:p,title:t('Page ','Страница ')+p})):hits;
      const start=Math.max(0,batch)*150,end=Math.min(start+150,source.length);
      if(start>0)add({kind:'previous',label:t('Previous','Назад')},flip(-1));
      for(let i=start;i<end;i++){
        const r=source[i],match=section==='search';
        add({kind:match?'search':section==='bookmarks'?'bookmark':'outline',
          label:r.title||r.label,level:clamp(r.level||0,0,3),count:r.page,
          selected:match? (i===pos.hit&&page===r.page):r.page===page},()=>match?jumpHit(i):go(r.page));
      }
      if(end<source.length)add({kind:'more',label:t('More','Ещё')},flip(1));
    }
    publish(section,items);
  }
  let previewRun=0;
  async function previews(){
    if(!hasNav||!doc||pos.section!=='pages'||pos.mode==='spread')return;
    const book=doc;
    const first=batch*stride+1,last=Math.min(first+stride-1,book.pages);
    if(book.previewBatch===first)return;
    book.previewBatch=first;
    const token=++previewRun;
    for(let n=first;n<=last;n++){
      if(book!==doc||previewRun!==token)return;
      if(pos.section!=='pages'||pos.mode==='spread'){book.previewBatch=0;return;}
      if(doc.thumbs.has(n))continue;
      let src;
      try{
        if(doc.sheets){
          const sheet=doc.sheets[n-1];
          $('measure').replaceChildren(sheet);
          try{src=Office.thumbnail(sheet);}finally{$('measure').replaceChildren();}
        }else src=(await rpc('render',{path:book.path,page:n,width:126},true)).src;
      }catch{ /* A malformed thumbnail must not prevent reading another page. */ }
      if(doc!==book||token!==previewRun)return;
      if(pos.section!=='pages'||pos.mode==='spread'){book.previewBatch=0;return;}
      doc.thumbs.set(n,src);
      if(doc.thumbs.size>50)doc.thumbs.delete(doc.thumbs.keys().next().value);
      if(n===first||n%4===0)publishNav();
    }
    publishNav();
  }
  function choose(section){
    if(section==='files'){showFiles();return;}
    if(!doc)return;
    if(!['pages','outline','bookmarks','search'].includes(section))return;
    pos.section=section;
    batch=section==='pages'?Math.floor((pos.page-1)/stride):section==='search'?Math.floor(pos.hit/150):0;
    $('find').hidden=section!=='search';
    toolbar();publishNav();
    if(section==='pages')previews();
    if(section==='search'){
      $('query').focus();$('query').select();updateCount();
    }
    save();
  }
  function toolbar(){
    if(!doc)return;
    const {mode,page,bookmarks}=pos;
    const range=Reader.visible(page,doc.pages,mode);
    const input=el('input');
    input.id='page';input.inputMode='numeric';input.maxLength=5;input.value=page;
    input.setAttribute('aria-label',t('Page number','Номер страницы'));
    input.onfocus=()=>input.select();
    input.onchange=()=>{const n=Number(input.value);if(Number.isInteger(n)&&n>0)go(n);else input.value=pos.page;};
    const lock=bookmarks.includes(page);
    const mark=button('bookmark','bookmark',lock?t('Remove bookmark','Убрать закладку'):t('Bookmark page','Добавить закладку'),lock);
    const find=button('search','search',t('Find in document','Найти в документе'),!$('find').hidden);
    if(mode!=='spread')find.append(el('span','wide',t('Find','Найти')));
    const zoom=button('zoom',null,Math.round(scale*100)+'%');zoom.id='zoom';zoom.append(icon('next',false,12));
    zoom.title=t('Zoom and fit','Масштаб и размер страницы');
    const modes=group(button('atlas','atlas',t('Atlas','Атлас'),mode==='atlas'),
      button('spread','spread',t('Spread','Разворот'),mode==='spread'),button('split','split',t('Side by side','Рядом'),mode==='split'));
    modes.classList.add('modes');
    const a=group(button('library','folder',t('Project documents','Документы проекта')),
      mode!=='spread'&&button('prev','prev',t('Previous page','Предыдущая страница'),undefined,'compactHide'),
      mode!=='spread'&&button('next','next',t('Next page','Следующая страница'),undefined,'compactHide'),
      input,el('span','',range.length===2?'– '+range[1]:''),el('span','',t('of ','из ')+doc.pages),mark);
    a.children[a.children.length-2].id='of';
    if(range.length===2)input.value=range[0];
    const b=group(button('minus','minus',t('Zoom out','Уменьшить'),undefined,'compactHide'),zoom,button('plus','plus',t('Zoom in','Увеличить'),undefined,'compactHide'));
    const c=group(find,el('span','sep'),modes,button('more','more',t('More actions','Другие действия')));
    if(doc.format!=='pdf'||doc.textUnavailable||doc.changed)c.prepend(button('info','info',t('Preview limitations','Ограничения просмотра')));
    $('tools').replaceChildren(a,b,c);
    for(const btn of document.querySelectorAll('[data-action="prev"]'))btn.disabled=range[0]===1;
    for(const btn of document.querySelectorAll('[data-action="next"]'))btn.disabled=range.at(-1)===doc.pages;
  }
  function overlay(page){
    const layer=el('div','layer');
    const context=document.createElement('canvas').getContext('2d');
    context.font='100px Arial';
    for(const part of page.spans){
      const span=el('span','',part.text);
      const width=context.measureText(part.text.trimStart()).width;
      if(!width||!part.h)continue;
      const h=part.h*page.h;
      span.style.cssText='left:'+part.x*100+'%;top:'+part.y*100+'%;font-size:'+h+'px;transform:scaleX('+(part.w*page.w*100/(width*h))+')';
      span.style.whiteSpace='nowrap';
      layer.append(span);
    }
    return layer;
  }
  function highlight(root,n){
    const found=Reader.matches(root.textContent,pos.query);
    const active=hits[pos.hit];
    if(!found.length)return;
    const walker=document.createTreeWalker(root,NodeFilter.SHOW_TEXT);
    const nodes=[];let i=0,offset=0;
    for(let node=walker.nextNode();node;node=walker.nextNode())nodes.push(node);
    for(const node of nodes){
      const text=node.data,end=offset+text.length;
      while(i<found.length&&found[i].end<=offset)i++;
      if(i===found.length)break;
      if(found[i].start<end){
        const frag=document.createDocumentFragment();let cursor=0;
        for(let j=i;j<found.length&&found[j].start<end;j++){
          const match=found[j],start=Math.max(0,match.start-offset),stop=Math.min(text.length,match.end-offset);
          if(cursor<start)frag.append(text.slice(cursor,start));
          const current=active?.page===n&&active.ordinal===j;
          frag.append(el('mark',current?'current':'',text.slice(start,stop)));cursor=stop;
        }
        frag.append(text.slice(cursor));node.replaceWith(frag);
      }
      offset=end;
    }
  }
  function rememberText(book,n,text){
    book.texts.set(n,text);
    if(book.texts.size>48)book.texts.delete(book.texts.keys().next().value);
    return text;
  }
  async function pageAt(book,n,width) {
    if(book.sheets)return {sheet:book.sheets[n-1],w:Office.W,h:Office.H};
    const cached=book.cache.get(n);
    if(cached&&cached.requested>=width)return cached;
    // A viewport resize and a page turn can request the same raster.
    const job=book.pending.get(n);
    if(job&&job.width>=width)return job.promise;
    const promise=renderPage(book,n,width);
    book.pending.set(n,{width,promise});
    try{return await promise;}
    finally{if(book.pending.get(n)?.promise===promise)book.pending.delete(n);}
  }
  async function renderPage(book,n,width){
    const page=await rpc('render',{path:book.path,page:n,width});
    page.requested=width;page.w=Office.W;page.h=page.w*page.height/page.width;
    rememberText(book,n,page.spans.map(s=>s.text).join(''));
    book.cache.set(n,page);
    if(book.cache.size>4)book.cache.delete(book.cache.keys().next().value);
    return page;
  }
  async function display(focusHit=pos?.section==='search'&&hits[pos.hit]?.page===pos.page){
    if(!doc)return;
    const ticket=++draw,book=doc;
    const viewport=$('viewport'),stage=$('stage');
    const pages=Reader.visible(pos.page,doc.pages,pos.mode);
    const floating=pos.mode==='spread';
    const width=viewport.clientWidth-(floating?(innerWidth<=550?80:128):(innerWidth<=790?24:36));
    const clearance=floating?Math.max(74,$('tools').offsetHeight+30):0;
    stage.style.setProperty('--clearance',clearance+'px');
    const height=Math.max(100,viewport.clientHeight-(floating?clearance+18:(innerWidth<=790?24:36)));
    const target=clamp(Math.ceil((pos.fit==='custom'?Office.W*pos.zoom/100:width/pages.length)*Math.min(2,devicePixelRatio)/160)*160,640,2400);
    const timer=setTimeout(()=>{
      if(ticket===draw){$('busy').textContent=t('Rendering page…','Открываем страницу…');$('busy').hidden=false;}
    },230);
    try{
      const data=await Promise.all(pages.map(n=>pageAt(book,n,target)));
      if(ticket!==draw)return;
      const layout=Reader.layout(width,height,data,pos);
      scale=layout.scale;
      stage.style.gap=layout.gap+'px';
      const ready=[];
      const rendered=data.map((item,i)=>{
        const n=pages[i];
        const paper=el('div','paper');
        paper.style.width=item.w*scale+'px';paper.style.height=item.h*scale+'px';
        paper.dataset.page=n;
        paper.setAttribute('role','region');paper.setAttribute('aria-label',t('Page ','Страница ')+n);
        let layer;
        if(item.sheet){
          layer=item.sheet.cloneNode(true);
        }else{
          const image=el('img');
          image.alt='';image.draggable=false;image.src=item.src;
          ready.push(image.decode());
          paper.append(image);
          layer=overlay(item);
        }
        layer.style.width=item.w+'px';layer.style.height=item.h+'px';
        layer.style.transform='scale('+scale+')';
        if(pos.query)highlight(layer,n);
        paper.append(layer);return paper;
      });
      // Keep the previous page visible until all sheets in a spread are ready.
      await Promise.all(ready);
      if(ticket!==draw)return;
      const unavailable=data.some(d=>!d.sheet&&(d.textUnavailable||!d.spans.length));
      if(unavailable&&!doc.textUnavailable){doc.textUnavailable=true;warning();}
      doc.textUnavailable=unavailable;
      stage.replaceChildren(...rendered);
      if(document.activeElement!==$('page'))toolbar();
      viewport.scrollTop=pos.offset*(viewport.scrollHeight-viewport.clientHeight);
      viewport.scrollLeft=(viewport.scrollWidth-viewport.clientWidth)/2;
      if(focusHit)stage.querySelector('mark.current')?.scrollIntoView({block:'center',inline:'center'});
      previews();
    }catch(e){
      if(ticket===draw){stage.replaceChildren();error(e);}
    }finally{
      clearTimeout(timer);if(ticket===draw)$('busy').hidden=true;
    }
  }
  function go(n,focus=false){
    if(!doc)return;
    pos.page=clamp(n,1,doc.pages);pos.offset=0;
    if(pos.section==='pages')batch=Math.floor((pos.page-1)/stride);
    toolbar();publishNav();display(focus);save();
  }
  function step(delta){
    if(doc)go(Reader.step(pos.page,doc.pages,pos.mode,delta));
  }
  function zoom(fit,amount){
    pos.fit=fit;
    if(amount)pos.zoom=clamp(Math.round(amount),25,400);
    display();save();
  }
  function mode(key){
    pos.mode=key;$('reader').className=key;
    toolbar();publishNav();hostMode(key);display();save();
  }

  function updateCount(){
    $('matches').textContent=!pos.query?'':(hits.length?(pos.hit+1)+' / '+hits.length:scanning?'':t('No matches','Нет совпадений'))+(scanning?' …':'');
    for(const a of ['prevHit','nextHit','focusHit'])document.querySelector('[data-action="'+a+'"]').disabled=!hits.length;
  }
  async function search(restore=false){
    const version=++searchRun,book=doc;
    const q=pos.query,previous=pos.hit,fromPage=pos.page;
    hits=[];queryErrors=0;pos.hit=0;scanning=!!q;
    if(pos.section==='search')batch=0;
    updateCount();publishNav();
    if(!q){display();save();return;}
    // Reveal the first local match while the rest of the book is still
    // indexed. A manual page change during the scan takes precedence.
    let selected=restore;
    for(let n=1;n<=book.pages;n++){
      if(version!==searchRun)return;
      let text=book.texts.get(n);
      if(text===undefined){
        try{
          text=book.sheets?Office.pageText(book.sheets[n-1]):await rpc('text',{path:book.path,page:n},true);
          if(version!==searchRun)return;
          rememberText(book,n,text);
        }catch{if(version!==searchRun)return;queryErrors++;continue;}
      }
      const before=hits.length;
      Reader.matches(text,q,10000-hits.length).forEach((m,ordinal)=>{
        hits.push({...m,page:n,ordinal});
      });
      if(pos.page!==fromPage)selected=true;
      if(!selected&&n>=fromPage&&hits.length>before){
        selected=true;
        jumpHit(before);
      }
      if(hits.length>=10000)break;
      if(n%10===0){
        updateCount();if(pos.section==='search')publishNav();
        await new Promise(r=>setTimeout(r,0));
      }
    }
    if(searchRun!==version)return;
    scanning=false;
    if(restore)pos.hit=clamp(previous,0,Math.max(0,hits.length-1));
    if(queryErrors)notify(t('Some pages could not be searched.','Не на всех страницах доступен поиск.'));
    else if(hits.length===10000)notify(t('Showing the first 10,000 results.','Показаны первые 10 000 совпадений.'));
    if(hits.length&&!selected)jumpHit(0);
    else{
      if(pos.section==='search')batch=Math.floor(pos.hit/150);
      updateCount();publishNav();
      if(restore||!hits.length)display(restore&&!!hits.length&&hits[pos.hit].page===pos.page);
      save();
    }
  }
  function jumpHit(index){
    if(!hits.length)return;
    pos.hit=(index+hits.length)%hits.length;
    if(pos.section==='search')batch=Math.floor(pos.hit/150);
    go(hits[pos.hit].page,true);updateCount();
  }
  function menu(target,options){
    const popup=$('popup');
    popup.replaceChildren();
    for(const [title,call,checked] of options){
      const b=el('button','',title);
      if(checked!==undefined)b.setAttribute('aria-pressed',String(checked));
      b.onclick=()=>{popup.hidden=true;call();};popup.append(b);
    }
    const rect=target.getBoundingClientRect();
    popup.hidden=false;
    popup.style.left=Math.max(6,Math.min(rect.left,innerWidth-popup.offsetWidth-6))+'px';
    popup.style.top=(rect.top>innerHeight/2?Math.max(4,rect.top-popup.offsetHeight-6):rect.bottom+6)+'px';
    popup.firstElementChild?.focus();
  }
  function mark(){
    const marks=pos.bookmarks;
    if(marks.includes(pos.page))marks.splice(marks.indexOf(pos.page),1);
    else{
      if(marks.length===512){notify(t('This document has 512 bookmarks.','В документе уже 512 закладок.'));return;}
      marks.push(pos.page);marks.sort((a,b)=>a-b);
    }
    toolbar();publishNav();save(true);
  }
  function command(k,target){
    if(k==='refresh')return list(folder);
    if(k==='dismiss'){$('notice').hidden=true;return;}
    if(!doc)return;
    switch(k){
      case 'library':showFiles();break;
      case 'prev':step(-1);break;
      case 'next':step(1);break;
      case 'bookmark':mark();break;
      case 'info':warning();break;
      case 'plus':case 'minus':zoom('custom',scale*100+(k==='plus'?10:-10));break;
      case 'zoom':menu(target,[
        [t('Fit page','Страница целиком'),()=>zoom('page'),pos.fit==='page'],
        [t('Fit width','По ширине'),()=>zoom('width'),pos.fit==='width'],
        ...[50,75,100,125,150,200,300,400].map(n=>[n+'%',()=>zoom('custom',n),pos.fit==='custom'&&pos.zoom===n])
      ]);break;
      case 'atlas':case 'spread':case 'split':mode(k);break;
      case 'search':if($('find').hidden)choose('search');else $('query').focus();break;
      case 'closeFind':
        $('query').value='';pos.query='';clearTimeout(searchTimer);choose('pages');search();$('viewport').focus();break;
      case 'nextHit':case 'prevHit':jumpHit(pos.hit+(k==='nextHit'?1:-1));break;
      case 'focusHit':
        if(hits.length){
          pos.fit='custom';pos.zoom=clamp(Math.round(scale*100),100,400);
          jumpHit(pos.hit);$('query').focus();
        }
        break;
      case 'more':menu(target,[
        ...(window.jdeLinks?[[t('Link page to Mission task','Связать страницу с задачей Mission'),()=>{
          const id=pos.page+'@'+doc.fingerprint+':'+doc.path;
          if(!Reader.documentLink(id)){
            notify(t('The document path is too long to link.','Путь к документу слишком длинный для ссылки.'));return;
          }
          const name=Array.from(label(nameOf(doc.path))).slice(0,55).join('');
          window.jdeLinks.send('mission','attach',{type:'document',id,label:name+t(' · p. ',' · стр. ')+pos.page});
        }]]:[]),
        [t('Reload document','Перечитать с диска'),()=>open(doc.path)],
        [t('First page','Первая страница'),()=>go(1)],
        [t('Last page','Последняя страница'),()=>go(doc.pages)],
        [t('Page thumbnails','Миниатюры'),()=>choose('pages')],
        [t('Outline','Структура'),()=>choose('outline')],
        [t('Bookmarks','Закладки'),()=>choose('bookmarks')],
        [t('Project files','Файлы проекта'),()=>post({action:'cassini_show_files'})]
      ]);break;
    }
  }
  function initialize(message){
    russian=message.locale==='ru';
    document.documentElement.lang=russian?'ru':'en';
    hasNav=message.cassiniNavigator===1;
    revision=message.revision;project=message.project;recent=message.recent||[];
    $('location').textContent=t('Documents in ','Документы проекта ')+project;
    $('brand').replaceChildren($('folio').content.cloneNode(true));
    $('lens').replaceChildren(icon('search'));
    decorate($('refresh'),'refresh',t('Refresh','Обновить'));
    for(const [key,path,title] of [
      ['prev','left',t('Previous spread','Предыдущий разворот')],['next','right',t('Next spread','Следующий разворот')],
      ['closeFind','close',t('Close search','Закрыть поиск')],['dismiss','close',t('Dismiss','Скрыть')],
      ['focusHit','plus',t('Enlarge and center the current match','Увеличить совпадение и показать по центру')],
      ['prevHit','prev',t('Previous match','Предыдущее совпадение')],['nextHit','next',t('Next match','Следующее совпадение')]
    ])decorate(document.querySelector('[data-action="'+key+'"]'),path,title);
    $('filter').placeholder=t('Find a document in this folder','Найти документ в папке');
    $('query').placeholder=t('Find in document','Найти в документе');
    for(const input of [$('filter'),$('query')])input.setAttribute('aria-label',input.placeholder);
    if(message.error){error(new Error(message.error));return;}
    ready=true;
    window.jdeLinks?.bind(api,({source,type,data})=>{
      if(source!=='mission'||type!=='resource'||data?.type!=='document')return;
      const ref=Reader.documentLink(data.id);
      if(ref)open(ref.path,ref);
      else notify(t('Invalid document link.', 'Некорректная ссылка на документ.'),true);
    }, 1);
    const path=queuedPath||message.initial||recent[0]?.path;
    if(path)open(path);else showFiles();
  }
  window.addEventListener('message',e=>{
    const m=e.data;
    if(!m||typeof m!=='object')return;
    if(m.kind==='state')initialize(m);
    else if(m.kind==='response'||m.kind==='part')answer(m);
    else if(m.kind==='notice')notify(m.body);
    else if(m.kind==='cassini_open'){
      if(ready)open(m.path);else queuedPath=m.path;
    }else if(m.kind==='cassini_navigation'&&m.revision===navRevision){
      if(m.tool)choose(m.tool);else navClicks[m.row]?.();
    }
  });
  document.addEventListener('click',e=>{
    const b=e.target.closest('[data-action]');
    if(!e.target.closest('#popup'))$('popup').hidden=true;
    if(b&&!b.disabled)command(b.dataset.action,b);
  });
  $('filter').addEventListener('input',renderFiles);
  $('query').addEventListener('input',()=>{
    if(!doc)return;
    clearTimeout(searchTimer);
    searchRun++;
    pos.query=$('query').value.trim().replace(/[\u0000-\u001f\u007f-\u009f]/gu,' ');
    pos.hit=0;hits=[];scanning=!!pos.query;updateCount();
    searchTimer=setTimeout(()=>search(),180);
  });
  document.addEventListener('keydown',e=>{
    const key=e.key,cmd=e.metaKey||e.ctrlKey;
    if(!ready||$('linkReview').open)return;
    if(key==='Escape'&&!$('popup').hidden){$('popup').hidden=true;return;}
    if(!doc){if(cmd&&key.toLowerCase()==='f'){e.preventDefault();$('filter').focus();}return;}
    if(cmd&&key.toLowerCase()==='f'){e.preventDefault();choose('search');return;}
    if(key==='Escape'){
      if(!$('find').hidden)command('closeFind');
      else if(pos.mode!=='atlas')mode('atlas');
      return;
    }
    if(cmd&&['-','+','=','0'].includes(key)){
      e.preventDefault();
      if(key==='0')zoom('page');else command(key==='-'?'minus':'plus');
      return;
    }
    if(e.target.tagName==='INPUT'){
      if(key==='Enter'){
        if(e.target===$('page'))e.target.blur();
        else if(!scanning)jumpHit(pos.hit+(e.shiftKey?-1:1));
      }
      return;
    }
    if(cmd)return;
    if(['ArrowLeft','ArrowRight','PageUp','PageDown','Home','End'].includes(key)){
      e.preventDefault();
      if(key==='Home'||key==='End')go(key==='End'?doc.pages:1);
      else step(['ArrowLeft','PageUp'].includes(key)?-1:1);
    }
  });
  $('stage').addEventListener('pointerdown',e=>{
    const paper=e.target.closest('.paper');
    if(!paper||!doc||pos.mode!=='spread')return;
    pos.page=Number(paper.dataset.page);toolbar();publishNav();save();
  });
  $('viewport').addEventListener('scroll',()=>{
    if(!pos)return;
    const view=$('viewport');
    pos.offset=clamp(view.scrollTop/Math.max(1,view.scrollHeight-view.clientHeight),0,1);
    save();
  },{passive:true});
  let wheelSum=0,lastWheel=0;
  $('viewport').addEventListener('wheel',e=>{
    if(!pos||e.ctrlKey||e.metaKey||Math.abs(e.deltaY)<Math.abs(e.deltaX))return;
    const v=$('viewport'),now=performance.now();
    const boundary=e.deltaY>0?v.scrollTop+v.clientHeight>=v.scrollHeight-1:v.scrollTop<=0;
    if(!boundary||now-lastWheel>170||Math.sign(e.deltaY)!==Math.sign(wheelSum))wheelSum=0;
    const waiting=lastWheel>now;lastWheel=waiting?lastWheel:now;
    if(waiting||!boundary)return;
    wheelSum+=e.deltaY*(e.deltaMode===1?24:1);
    if(Math.abs(wheelSum)>62){step(Math.sign(wheelSum));wheelSum=0;lastWheel=now+470;}
  },{passive:true});
  const resize=new ResizeObserver(()=>{
    if(!doc)return;
    clearTimeout(resizeTimer);resizeTimer=setTimeout(()=>{if(doc)display();},95);
  });
  resize.observe($('viewport'));
  window.addEventListener('pagehide',()=>save(true));
  post({action:'ready'});
})();
