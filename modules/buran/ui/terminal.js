// Keep Docker exec sessions scoped to the selected engine and container.
// Reattaching the tab never implicitly starts a new shell.
window.BuranTerminal = ({call,t,el,button,explain},root,container,engine) => {
  let session,term,timer,resize,observer,disposed=false,writing=false,sequence=0;
  const shell=el('select','');
  shell.setAttribute('aria-label',t('Container shell','Оболочка контейнера'));
  for(const path of ['/bin/sh','/bin/bash','/bin/ash','/bin/zsh','/bin/dash'])shell.append(new Option(path,path));
  const status=el('span','dim',t('Runs inside','Запуск внутри')+' '+container.name);
  const start=button('terminal',t('Connect','Подключиться'),'',connect,'primary');
  const close=button('x','','Disconnect',()=>stop(t('Session closed','Сеанс завершён')));
  close.title=t('Disconnect','Отключиться');close.setAttribute('aria-label',close.title);
  close.hidden=true;
  const surface=el('div','pty');
  const input=[];
  root.replaceChildren(el('div','bar pty-bar',shell,start,close,status),surface);
  function stop(text) {
    sequence++;
    clearTimeout(timer);clearTimeout(resize);
    if(session)call('shell_close',{session,engine}).catch(()=>{});
    session=null;observer?.disconnect();term?.dispose();term=null;
    input.length=0;writing=false;
    start.disabled=false;start.hidden=false;close.hidden=true;shell.disabled=false;
    status.textContent=text;surface.replaceChildren();
  }
  async function connect(){
    const current=++sequence;
    const alive=()=>!disposed && sequence===current;
    const fail=e=>{if(alive())stop(explain(e));};
    start.disabled=true;shell.disabled=true;
    try {
      term?.dispose();surface.replaceChildren();
      const style=getComputedStyle(surface);
      term=new Terminal({fontFamily:style.getPropertyValue('--mono').trim()||'monospace',fontSize:14,lineHeight:1.23,
        cursorBlink:true,scrollback:5000,allowProposedApi:false,
        theme:{background:style.backgroundColor,foreground:style.color,cursor:style.color}});
      term.open(surface);
      const fit=()=>{
        if(!alive()||!surface.clientWidth)return;
        const screen=surface.querySelector('.xterm-screen')?.getBoundingClientRect();
        if(!screen?.width||!screen.height)return;
        // Xterm measures a string of repeated letters. The rendered grid gives
        // the actual cell width and height after font and DPI rounding.
        const cols=Math.max(4,Math.min(1024,Math.floor((surface.clientWidth-18)/(screen.width/term.cols))));
        const rows=Math.max(2,Math.min(1024,Math.floor((surface.clientHeight-2)/(screen.height/term.rows))));
        if(cols===term.cols&&rows===term.rows)return;
        term.resize(cols,rows);
        clearTimeout(resize);
        if(session)resize=setTimeout(()=>{if(alive()&&session)call('shell_resize',{session,cols,rows,engine}).catch(fail);},80);
      };
      fit();
      const opened=await call('shell_open',{engine,id:container.id,shell:shell.value,cols:term.cols,rows:term.rows});
      if(!alive()){call('shell_close',{session:opened.session,engine}).catch(()=>{});return;}
      session=opened.session;
      observer=new ResizeObserver(fit);observer.observe(surface);document.fonts?.ready.then(fit);
      status.textContent=container.name+'  ·  '+engine;
      start.hidden=true;close.hidden=false;
      async function drain(){
        if(writing)return;
        writing=true;
        try{
          while(alive()&&input.length)await call('shell_input',{session,data:input.shift(),engine});
        }catch(e){fail(e);}
        finally{if(alive())writing=false;}
      }
      term.onData(text=>{
        const data=new TextEncoder().encode(text);
        if(data.length>262144||input.length>128){fail(Error('limit_exceeded'));return;}
        for(let i=0;i<data.length;i+=16384)input.push(btoa(String.fromCharCode(...data.subarray(i,i+16384))));
        drain();
      });
      term.focus();
      async function read(){
        if(!alive())return;
        try{
          const frame=await call('shell_read',{session,engine});
          if(!alive())return;
          if(frame.data)term.write(Uint8Array.from(atob(frame.data),c=>c.charCodeAt(0)));
          if(frame.closed){
            session=null;observer.disconnect();term.options.disableStdin=true;
            status.textContent=t('Process exited','Процесс завершён');start.hidden=false;start.disabled=false;
            shell.disabled=false;close.hidden=true;
            return;
          }
          timer=setTimeout(read,document.hidden?500:frame.data?18:65);
        }catch(e){fail(e);}
      }
      read();
    }catch(e){fail(e);}
  }
  return ()=>{disposed=true;stop('');};
};
