
const el=id=>document.getElementById(id),$=s=>document.querySelector(s),$$=s=>Array.from(document.querySelectorAll(s));
const host=acquireVsCodeApi();
const reduce=matchMedia('(prefers-reduced-motion: reduce)');
let motion=!initial.reduced&&!reduce.matches, running=false, started=false, submitting=false;
let step=0,lang=initial.language,theme=initial.theme,zoom=initial.zoom,minimap=initial.minimap;
const ex=new Set(),mods=new Set();
let active=1,peek=0,query='',review=false;
const t=(ru,en)=>lang?en:ru;
const ic=(id,size=20)=>{if(!glyph[id])throw Error("icon "+id);return `<i style="font-size:${size}px" aria-hidden="true">${glyph[id]}</i>`};
const im=(key,n=23)=>`<img width="${n}" height="${n}" draggable="false" alt="" src="${aur[key]}">`;
const mark=(j,n=32)=>`<span class="mark" style="--h:${items[j].hue};width:${n}px;height:${n}px">${items[j].icon}</span>`;
const btn=(a,contents,cls='',data='')=>`<button data-a="${a}" class="${cls}" ${data}>${contents}</button>`;
const pill=b=>'aria-pressed="'+b+'"',name=i=>themes[i][lang?'en':'name'];
function palette(i){
 const q=themes[i],v={ed:q.bg,sd:q.side,tx:q.text,mut:q.mut,hi:q.accent,on:q.on,k:q.colors[2],fn:q.colors[3],typ:q.colors[4],str:q.colors[5],num:q.colors[6]};
 return Object.entries(v).map(([k,x])=>'--'+k+':'+x).join(';')
}
const list=[
 ['python','Python','Microsoft'],['rust','rust-analyzer','rust-lang'],['go','Go','Go Team'],
 ['prettier','Prettier','Prettier'],['eslint','ESLint','Microsoft'],['vue','Vue – Official','Vue'],
 ['swift','Swift','Swift.org'],['kotlin','Kotlin','fwcd'],['dart','Dart','Dart Code'],
 ['yaml','YAML','Red Hat'],['java','Java','Red Hat'],['cpp','C/C++','clangd']];
const sets=[[3,4,5],[0,1,2],[6,7,8]], setNames=()=>t(['Веб','Бэкенд','Мобильные'],['Web','Backend','Mobile']);
const labels=()=>t(['Приветствие','Редактор','Расширения','Модули','Итог'],['Welcome','Editor','Extensions','Modules','Review']);
const moduleTypes=()=>t(['Запросы к API','Git и GitHub','SQL','MongoDB и Redis','SSH и SFTP','Docker','Задачи','Браузер','Документы'],['API requests','Git and GitHub','SQL','MongoDB and Redis','SSH and SFTP','Docker','Tasks','Browser','Documents']);
const checked=yes=>`<u class="pick">${yes?ic('check',14):''}</u>`;
function languageControl(){
 return '<div class="language">'+ic('globe',21)+'<div class="switch" role="group" aria-label="'+t('Язык интерфейса','Interface language')+'">'+['Русский','English'].map((s,i)=>btn('lang'+i,s,'',pill(lang===i)+' lang="'+(i?'en':'ru')+'"')).join('')+'</div></div>';
}
function welcome(){
 const symbol=logo.replace('<defs></defs>', '<defs><linearGradient id="jade" x1="0" y1="0" x2=".76" y2="1"><stop stop-color="#d2fff2"/><stop offset=".52" stop-color="#8df5d4"/><stop offset="1" stop-color="#4cd7bb"/></linearGradient></defs>').replaceAll('#8df5d4','url(#jade)').replace('stop-color="url(#jade)"','stop-color="#8df5d4"');
 const dots=[[262,74,-.5,3.3],[218,58,2.9,2.8],[316,92,3.94,1.8],[316,92,.74,2.1]];
 const sky='<svg class="paths" viewBox="-350 -140 700 280" fill="none"><defs><linearGradient id="threadLight" x1="0" y1=".1" x2="1" y2=".9"><stop stop-color="#74aaff" stop-opacity=".12"/><stop offset=".34" stop-color="#b3caff" stop-opacity=".5"/><stop offset=".64" stop-color="#acffeb" stop-opacity=".93"/><stop offset="1" stop-color="#668aff" stop-opacity=".22"/></linearGradient></defs>'+dots.slice(0,3).map(([x,y],i)=>'<ellipse rx="'+x+'" ry="'+y+'" stroke="url(#threadLight)" opacity="'+[.69,.44,.3][i]+'"/>').join('')+dots.map(([x,y,r,s],i)=>'<circle class="sat" data-phase="'+r+'" data-x="'+x+'" data-y="'+y+'" cx="'+(x*Math.cos(r))+'" cy="'+(y*Math.sin(r))+'" r="'+s+'" fill="'+(i===0?'#9dffdd':'#dde9ff')+'"/>').join('')+'</svg>';
 const heading=t('Добро пожаловать в','Welcome to')+' <em>JDE</em>';
 const detail=t('Настройте редактор и выберите инструменты для работы.','Set up your editor and choose the tools you need.');
 const startText=review?t('К итогу','Review'):t('Начать настройку','Start setup');
 return '<div class="welcome"><div class="insignia" aria-hidden="true">'+sky+'<div class="identity">'+symbol+'</div></div><h1>'+heading+'</h1><p>'+detail+'</p>'+btn('next',startText+ic('arrow-right',22),'primary start')+'</div>';
}
function animateWelcome(){
 if(!started||!motion)return;
 $$('.identity path').forEach((p,j)=>tween(p,[{opacity:0,transform:'translate(-13px,13px)'},{opacity:1,transform:'none'}],440,80*j));
 tween($('.paths'),[{opacity:0,scale:'.9'},{opacity:1,scale:'1'}],640);
 $$('.welcome h1,.welcome p,.start').forEach((node,i)=>tween(node,[{opacity:0,transform:'translateY(12px)'},{opacity:1,transform:'none'}],345,100+60*i));
}
function satellites(ms){
 if(step!==0||!motion)return;
 for(const [i,c] of $$('.sat').entries()){
  const phi=Number(c.dataset.phase)+ms*[.00029,.0004,.00017,.00017][i];
  c.setAttribute('cx',c.dataset.x*Math.cos(phi));
  c.setAttribute('cy',c.dataset.y*Math.sin(phi));
 }
}
let raf,elapsed=0;
function animateSky(){
 cancelAnimationFrame(raf);
 if(!running||!motion||step!==0||document.hidden)return;
 let last=performance.now();
 function tick(now){
  elapsed+=Math.max(0,Math.min(65,now-last));last=now;
  satellites(elapsed);raf=requestAnimationFrame(tick)
 }
 raf=requestAnimationFrame(tick)
}
document.addEventListener('visibilitychange',animateSky);

function track(){
 const stops=[0,1,2,3,4].map(j=>btn('go'+j,`<b>${j<step?ic('check',17):j+1}</b>${labels()[j]}`,'stop '+(j<step?'done':j===step?'here':''),j===step?'aria-current="step"':'')).join('');
 return `${step===0?languageControl():'<div class="brand">'+logo+'JDE</div>'}<nav aria-label="${t('Настройка JDE','Set up JDE')}"><svg class="thread" viewBox="0 0 760 60" fill="none"><path id="track" d="M30 41 Q380 -11 730 41" pathLength="4"/><use href="#track" stroke-dasharray="${step} 5" stroke="#8ff4d6"/></svg>${stops}</nav>`+btn('skip',t('Пропустить','Skip')+ic('chevron-right',17),'skip')
}
function swatch(i){
 const strokes=[['k',20,0],['fn',35,0],['tx',14,0],['str',36,1],['num',19,0],['k',25,1],['fn',34,0],['typ',62,1],['tx',14,2]];
 return btn('theme'+i,`<div class="chip" style="${palette(i)}"><div class="swBar"><u></u><u></u><u></u></div><div class="swCode">${strokes.map(([k,w,l])=>`<s style="width:${w}%;background:var(--${k});margin-left:${l===1?13:l===2?0:0}%"></s>`).join('')}</div>${theme===i?checked(true):''}</div><span>${name(i)}</span>`,'swatch',pill(theme===i))
}
function editorForm(){
 return `<div class="setting colors"><div>${ic('symbol-color',22)}${t('Цветовая тема','Color theme')}</div></div>
 <div class="themes">${themes.map((_,i)=>swatch(i)).join('')}</div>
 <div class="setting size"><div>${ic('text-size',23)}${t('Размер шрифта','Font size')}</div><div class="sizePick">${btn('minus',ic('remove',18),'','aria-label="'+t('Уменьшить шрифт','Decrease font size')+'" '+(zoom===11?'disabled':''))}<output>${zoom}</output>${btn('plus',ic('add',18),'','aria-label="'+t('Увеличить шрифт','Increase font size')+'" '+(zoom===20?'disabled':''))}</div></div>
 <div class="setting map"><div>${ic('layout-sidebar-right',22)}${t('Мини-карта кода','Code minimap')}</div>${btn('map','<s></s>','toggle','role="switch" aria-label="'+t('Мини-карта кода','Code minimap')+'" aria-checked="'+minimap+'"')}</div>`;
}
function toolSubtitle(group,index,fallback){
 switch(initial.tools?.[group]?.[index]){
  case 'disabled':return t('Выключено','Disabled');
  case 'ready':return t('Включено','Enabled');
  case 'restart':return t('После перезапуска','Restart required');
  default:return fallback;
 }
}
function extensionRows(){
 const q=query.toLocaleLowerCase().trim();
 const rows=list.map(([key,n,pub],j)=>[key,n,pub,...sets.map((arr,i)=>arr.includes(j)?setNames()[i]:'')].join(' ').toLowerCase().includes(q)?btn('ex'+j,im(key,32)+`<span><strong>${n}</strong><small>${toolSubtitle('extensions',j,pub)}</small></span>`+checked(ex.has(j)),'ext',pill(ex.has(j))+' title="'+pub+'"'):'').join('');
 return rows||`<div class="empty">${ic("search",24)}${t('Расширений по этому запросу нет','No matching extensions')}${btn('unfilter',t('Показать все','Show all'))}</div>`
}
function extensions(){
 return `<div class="bundle">${setNames().map((s,j)=>btn('pack'+j,(sets[j].every(k=>ex.has(k))?ic('check',14):ic('add',14))+s,'bundleBtn',pill(sets[j].every(k=>ex.has(k))))).join('')}<label class="find">${ic('search',16)}<input type="search" id="query" spellcheck="false" autocomplete="off" placeholder="${t('Поиск','Search')}" aria-label="${t('Поиск расширений','Find extensions')}"></label></div><div class="grid extgrid">${extensionRows()}</div>`
}
function modules(){
 return `<div class="grid modulegrid">${items.map((m,j)=>btn('mod'+j,`<span class="orbit"><s></s><s></s></span>${mark(j,40)}<strong>${m.name}</strong><small>${toolSubtitle('modules',j,moduleTypes()[j])}</small>${checked(mods.has(j))}`,'mod',pill(mods.has(j))+' title="'+moduleTypes()[j]+'" style="--h:'+m.hue+'"')).join('')}</div>`
}
function selectedDisabled(){
 return [...ex].some(i=>initial.tools?.extensions?.[i]==='disabled')||[...mods].some(i=>initial.tools?.modules?.[i]==='disabled');
}
function summary(){
 const chosen=(group,lookup)=>[...group].map(lookup).join(', ')||t('Не выбраны','None selected');
 const rows=[[0,'globe',t('Язык','Language'),lang?'English':'Русский'],[1,'symbol-color',t('Редактор','Editor'),name(theme)+' · '+zoom+(minimap?' · '+t('Мини-карта','Minimap'):'')],[2,'extensions',labels()[2],chosen(ex,i=>list[i][1])],[3,'layers',labels()[3],chosen(mods,i=>items[i].name)]];
 return `<div class="summary">${rows.map(([id,k,s,val],j)=>btn('edit'+j,ic(k)+`<span>${s}</span><strong>${val}</strong>`+ic('edit',16),'edit','data-step="'+id+'"')).join('')}</div>
 <div class="info">${ic(mods.size||selectedDisabled()?'lock':'settings-gear',18)}${selectedDisabled()?t('JDE спросит разрешение на установку модулей и включение инструментов.','JDE will ask before installing modules or enabling disabled tools.'):mods.size?t('Перед установкой модулей JDE запросит разрешения.','JDE will ask for permissions before installing modules.'):t('Все параметры можно изменить в настройках JDE.','You can change these options in JDE settings.')}</div>`
}
function panel(){
 if(step===0)return welcome();
 let titles=t(['','Внешний вид','Расширения','Модули JDE','Проверьте настройки'],['','Appearance','Extensions','JDE modules','Review your setup']);
 let note=t(['','Изменения сразу видны в окне справа.','Выберите набор или отдельные расширения.','Добавьте нужные инструменты в редактор.',''],['','See your changes in the preview on the right.','Pick a bundle or individual extensions.','Choose the tools you want in your editor.','']);
 const selection=step===2?ex:mods;
 const status=(step===2||step===3)?`<div class="count">${t('Выбрано','Selected')}<b>${selection.size}</b>${selection.size?btn('clear',t('Сбросить','Clear'),'clear'):''}</div>`:'';
 let next=step===4?((ex.size+mods.size)?t('Применить и начать','Apply and start'):t('Открыть JDE','Open JDE')):review?t('К итогу','Review'):t('Далее','Continue');
 return `<div class="form step${step}"><h1>${titles[step]}</h1>${note[step]?'<p>'+note[step]+'</p>':''}<div class="options">${[welcome,editorForm,extensions,modules,summary][step]()}</div>
 <footer>${step>0?btn('back',ic('arrow-left',18)+t('Назад','Back'),'back'):''}${status}${btn('next',next+ic(step===4?'check':'arrow-right',19),'primary')}</footer></div>`
}


let lastKey='';
const tween=(node,frames,ms=280,delay=0)=>{
 if(!node||!motion)return;
 node.animate(frames,{duration:ms,delay,easing:'cubic-bezier(.17,.84,.22,1)',fill:'backwards'});
};
function redrawEditor(cause=''){
 const p=el('preview'),n=step===3?peek:null;
 const key=[lang,theme,step===1?1:active,n,zoom,minimap,step===4?[...mods]:''].join('-');
 if(key===lastKey&&cause!=='new')return;lastKey=key;
 const prior=p.querySelector('.window');let old;
 if(prior&&cause==='theme'&&motion){
  old=prior.cloneNode(true);old.classList.add('old');old.setAttribute('inert','')
 }
 p.innerHTML=('<div class="previewLabel">'+ic('eye',17)+t("Предпросмотр","Preview")+'</div>')+editorHTML();
 if(old){p.appendChild(old);tween(old,[{opacity:1,clipPath:'inset(0 0 0 0)'},{opacity:.26,clipPath:'inset(0 0 0 100%)'}],270);old.style.opacity='0';setTimeout(()=>old.remove(),300)}
 else if(cause==='content'){
  tween($('.work'),[{opacity:.48,transform:'translateY(6px)'},{opacity:1,transform:'none'}],190);
  tween($('.tree .on'),[{opacity:.35,transform:'translateX(-4px)'},{opacity:1,transform:'none'}],170)
 }
 if(cause==='size'||cause==='map')tween($('.codePane'),[{opacity:.8,transform:'translateY(2px)'},{opacity:1,transform:'none'}],145)
}
function updateControls(){
 document.body.classList.toggle('still',!motion);animateSky()
}
function draw(cause='',before=null){
 const selected=document.activeElement?.dataset.a;
 document.querySelector('.vanish')?.remove();
 if(before===0 && motion){
   const prior=$('.welcome');
   prior.classList.add('vanish');
   prior.setAttribute('inert','');
   prior.querySelectorAll('[data-a]').forEach(button=>button.removeAttribute('data-a'));
   el('content').append(prior);
   tween(prior,[{opacity:1,transform:'scale(1)'},{opacity:0,transform:'translateY(-9px) scale(.975)'}],160);
   setTimeout(()=>prior.remove(),180);
 }
 document.title=t('Настройка JDE','Set up JDE');
 document.documentElement.lang=lang?'en':'ru';
 el('stage').dataset.step=step;
 el('header').innerHTML=track();el('config').innerHTML=panel();if(el('query'))el('query').value=query;
 updateControls();
 if(step===0){
  lastKey='';el('preview').replaceChildren();
  if(cause==='new'||before!==null)animateWelcome();
  else satellites(elapsed);
 }else{
  redrawEditor(cause);
  if(before===0)tween(el('preview'),[{transform:'translateX(14px)',opacity:0},{transform:'none',opacity:1}],305,70);
 }
 if(before!==null){
  if(before===0||step===0)tween(el('header').firstElementChild,[{opacity:0},{opacity:1}],205);
  tween($('.form'),[{transform:'translateX('+(before<step?17:-17)+'px)',opacity:0},{opacity:1,transform:'none'}],270,before===0?70:0);
  tween($('.here b'),[{transform:'scale(.84)'},{transform:'scale(1)'}],270);
  const link=$('.thread use');
  tween(link,[{strokeDasharray:before+' 5'},{strokeDasharray:step+' 5'}],335);
  $$('.mod,.ext,.edit,.swatch').forEach((node,j)=>tween(node,[{opacity:.25,transform:'translateY(9px)'},{opacity:1,transform:'none'}],235,Math.floor(j/3)*27));
  if(keyMode)$('.here')?.focus({preventScroll:true});
 }else if(selected&&keyMode)document.querySelector('[data-a="'+selected+'"]')?.focus({preventScroll:true})
}
let keyMode=false;
function submit(skip){
 if(submitting||!running)return;
 submitting=true;
 el('stage').inert=true;
 const payload=skip?{action:'skip'}:{action:'apply',language:lang,theme,zoom,minimap,extensions:[...ex],modules:[...mods]};
 // Losing focus during the exit must never leave an inert, empty window.
 function send(){
  if(running)host.postMessage(payload);
  else restore();
 }
 if(!motion)return send();
 el('stage').animate([{opacity:1},{opacity:0,transform:'translate(-50%,-51%) scale(var(--scale))'}],{duration:180,fill:'forwards',easing:'ease-in'}).finished.then(send,restore);
}
function restore(){
 submitting=false;
 el('stage').inert=false;
 el('stage').getAnimations().forEach(animation=>animation.cancel());
}
function goto(i,edit=false){
 if(i===step||i<0||i>4)return;
 const previous=step;step=i;query='';review=edit;
 if(i===4||i===2)active=[...ex].at(-1)??1;
 if(i===3)peek=[...mods].at(-1)??0;
 draw('content',previous)
}
function hover(a){
 if(a?.startsWith('mod')&&step===3&&peek!==+a.slice(3)){peek=+a.slice(3);redrawEditor('content')}
 if(a&&/^ex\d+$/.test(a)&&step===2&&active!==+a.slice(2)){active=+a.slice(2);redrawEditor('content')}
}
function run(a){
 if(submitting||!running)return;
 if(a==='skip')return submit(true);
 if(a==='next')return step===4?submit(false):goto(review?4:step+1);
 if(a==='back')return goto(review?4:step-1);
 if(a.startsWith('go'))return goto(+a.slice(2));
 if(a.startsWith('edit'))return goto([0,1,2,3][+a.slice(4)],true);
 let effect='';
 if(a.startsWith('lang'))lang=+a.at(-1);
 if(a.startsWith('theme')){if(+a.slice(5)===theme)return;theme=+a.slice(5);effect='theme'}
 if(a==='minus'||a==='plus'){zoom=Math.min(20,Math.max(11,zoom+(a==='plus'?1:-1)));effect='size'}
 if(a==='map'){minimap=!minimap;effect='map'}
 if(/^ex\d+$/.test(a)||/^mod\d+$/.test(a)){
  const isEx=a.startsWith('ex'),s=isEx?ex:mods,k=+a.slice(isEx?2:3);
  if(s.has(k))s.delete(k);else s.add(k);
  if(isEx)active=k;else peek=k;effect='content'
 }
 if(a.startsWith('pack')){
  const set=sets[+a.at(-1)],all=set.every(k=>ex.has(k));for(const k of set)all?ex.delete(k):ex.add(k);
  active=all?([...ex].at(-1)??1):set[0];query='';effect='content'
 }
 if(a==='clear'){if(step===2){ex.clear();active=1;query=''}else mods.clear();effect='content'}
 if(a==='unfilter')query='';
 draw(effect);
 const node=$('[data-a="'+a+'"]');
 if(a==='map')tween(node.querySelector('s'),[{transform:'translateX('+(minimap?0:20)+'px)'},{transform:'translateX('+(minimap?20:0)+'px)'}],160);
 else tween(node?.querySelector('.pick')??node,[{scale:'.94'},{scale:'1'}],148);
}
function fit(){
 if(!innerWidth||!innerHeight)return;
 const f=Math.min(innerWidth/1440,innerHeight/900);
 const s=el('stage').style;s.setProperty('--scale',f);s.setProperty('--dx',Math.max(0,(innerWidth/f-1440)/2)+'px');s.setProperty('--dy',Math.max(0,(innerHeight/f-900)/2)+'px')
}
window.addEventListener('resize',fit);
const action=e=>e.target.closest('[data-a]')?.dataset.a;
document.addEventListener('pointermove',e=>{keyMode=false;hover(action(e))});
document.addEventListener('click',e=>{const a=action(e);if(a)run(a)});
document.addEventListener('input',e=>{if(e.target.id==='query'){query=e.target.value;$('.extgrid').innerHTML=extensionRows()}});
document.addEventListener('focusin',e=>{if(keyMode)hover(action(e))});
document.addEventListener('keydown',e=>{
 if(e.repeat||e.isComposing||e.metaKey||e.ctrlKey||e.altKey||e.target.tagName==='INPUT')return;
 keyMode=true;
 if(e.key==='ArrowRight'&&step<4)run('next');
 if(e.key==='ArrowLeft'&&step>0)run('back');
 if(e.key==='Enter'&&e.target.tagName!=='BUTTON')run('next');
});
window.addEventListener('message',({data})=>{
 if(Array.isArray(data?.moduleStates)&&data.moduleStates.length===items.length){
  initial.tools??={};
  initial.tools.modules=data.moduleStates;
  if((step===3||step===4)&&!submitting)draw();
  return;
 }
 if(typeof data?.active!=='boolean')return;
 running=data.active;
 if(!running && submitting)restore();
 if(running&&!started){
  started=true;
  el('stage').style.visibility='visible';
  animateWelcome();
 }
 animateSky();
 if(running)fit();
});
reduce.addEventListener('change',()=>{
 motion=!initial.reduced&&!reduce.matches;
 if(!motion)document.getAnimations().forEach(a=>a.cancel());
 updateControls();
});
async function start(){
 await Promise.all(['Halo','Sans','Regular','Mono','Strong','Pebble'].map(n=>document.fonts.load('18px '+n)));
 fit();
 draw('new');
 host.postMessage({action:'ready'});
}
start().catch(()=>host.postMessage({action:'failed'}));
