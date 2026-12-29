
// The editor is a local visual preview. No commands or requests are executed.
const samples=[
 ['launch.py','python','Python','python launch.py','def launch(fuel: int) -> bool:\n    reserve = 42\n    return fuel > reserve\n\n\ndef main():\n    fuel = 120\n    if launch(fuel):\n        print("Liftoff!")\n\nmain()'],
 ['flight.rs','rust','Rust','cargo run','fn launch(fuel: u32) -> bool {\n    let reserve = 42;\n    fuel > reserve\n}\n\nfn main() {\n    let fuel = 120;\n    if launch(fuel) {\n        println!("Liftoff!");\n    }\n}'],
 ['main.go','go','Go','go run main.go','package main\n\nimport "fmt"\n\nfunc main() {\n    fuel := 120\n    reserve := 42\n    if fuel > reserve {\n        fmt.Println("Liftoff!")\n    }\n}'],
 ['index.ts','ts','TypeScript','prettier --check index.ts','function launch(fuel: number) {\n  const reserve = 42;\n  return fuel > reserve;\n}\n\nconst fuel = 120;\n\nif (launch(fuel)) {\n  console.log("Liftoff!");\n}'],
 ['main.js','javascript','JavaScript','eslint main.js','const reserve = 42;\nconst fuel = 120;\n\nfunction launch(fuel) {\n  return fuel > reserve;\n}\n\nif (launch(fuel)) {\n  console.log("Liftoff!");\n}'],
 ['App.vue','vue','Vue','npm run dev','<script setup>\nimport { ref } from "vue";\nconst fuel = ref(120);\n<\/script>\n\n<template>\n  <span v-if="fuel > 42">\n    Liftoff!\n  </span>\n</template>'],
 ['Flight.swift','swift','Swift','swift Flight.swift','func launch(_ fuel: Int) -> Bool {\n    let reserve = 42\n    return fuel > reserve\n}\n\nlet fuel = 120\nif launch(fuel) {\n    print("Liftoff!")\n}'],
 ['Flight.kt','kotlin','Kotlin','kotlin FlightKt','fun launch(fuel: Int): Boolean {\n    val reserve = 42\n    return fuel > reserve\n}\n\nfun main() {\n    if (launch(120)) {\n        println("Liftoff!")\n    }\n}'],
 ['flight.dart','dart','Dart','dart run flight.dart','bool launch(int fuel) {\n    final reserve = 42;\n    return fuel > reserve;\n}\n\nvoid main() {\n    if (launch(120)) {\n        print("Liftoff!");\n    }\n}'],
 ['config.yaml','yaml','YAML','cat config.yaml','mission: "Atlas"\nengine:\n  fuel: 120\n  reserve: 42\n\nsystems:\n  telemetry: true\n  guidance: true\n\ntarget: "orbit"'],
 ['Flight.java','java','Java','java Flight.java','class Flight {\n    static boolean go(int fuel) {\n        return fuel > 42;\n    }\n\n    public static void main(\n        String[] args) {\n        if (go(120))\n            System.out.print("Go!");\n    }\n}'],
 ['flight.cpp','cpp','C++','./flight','#include <iostream>\n\nbool launch(int fuel) {\n    return fuel > 42;\n}\n\nint main() {\n    if (launch(120)) {\n        std::cout << "Liftoff!";\n    }\n}']
];
const esc=s=>s.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;');
function colored(line){
 const tokens=/(\"[^\"]*\"|\b\d+\b|\b(?:let|int|final|void|fn|package|import|func|val|fun|def|if|class|static|return|function|const|bool|boolean|Int|Boolean|Bool|number|u32|public|true|from|String)\b|\w+!?(?=\())/g;
 return line.split(tokens).map((w,j)=>{
  if(j%2===0)return esc(w);
  const key=w[0]==='"'?'str':/^\d/.test(w)?'num':line.includes(w+'(')?'fn':/^(int|u32|Bool|bool|boolean|Boolean|Int|number|String)$/.test(w)?'typ':'k';
  return `<em style="color:var(--${key})">${esc(w)}</em>`
 }).join('')
}
function codeBlock(src){
 const lines=src.split('\n');
 const map=minimap?'<div class="miniMap">'+Array.from({length:5},(_,n)=>lines.map((s,j)=>`<u style="width:${Math.min(100,s.trim().length*2.7)}%;margin-left:${(s.length-s.trimStart().length)*2}%;background:var(--${['fn','str','k','typ','mut'][(j+n)%5]})"></u>`).join('')).join('')+'</div>':'';
 const size=Math.min(zoom, (minimap?354:411)/(Math.max(...lines.map(a=>a.length))*.603));
 return `<div class="codePane" style="--f:${zoom}px;--step:${Math.min(zoom*1.55,26.3)}px;--fit:${Math.min(1,size/zoom)}">${lines.map((s,i)=>`<div class="ln ${i===2?'markline':''}"><u>${i+1}</u><span>${colored(s)}${i===2?'<b class="caret"></b>':''}</span></div>`).join('')}${map}</div>`
}
const navTopics=()=>t([
 ['Коллекции','Экипаж','Телеметрия','Задачи','Журнал'],['Изменения','flight.rs','main.rs','Cargo.toml'],['Базы данных','atlas','missions','crew','launches'],['Коллекции','atlas','events','sessions','users'],['Серверы','atlas-dev','gateway','staging'],['Контейнеры','Образы','Тома','Сети'],['Мои задачи','Все задачи','Проекты','Циклы'],['Вкладки','Atlas','Документация','Закладки'],['Документы','Atlas.pdf','Brief.docx','Notes.odt']
],[
 ['Collections','Crew','Telemetry','Tasks','History'],['Changes','flight.rs','main.rs','Cargo.toml'],['Databases','atlas','missions','crew','launches'],['Collections','atlas','events','sessions','users'],['Servers','atlas-dev','gateway','staging'],['Containers','Images','Volumes','Networks'],['My tasks','All tasks','Projects','Cycles'],['Tabs','Atlas','Docs','Bookmarks'],['Documents','Atlas.pdf','Brief.docx','Notes.odt']
]);
function tree(j,n){
 const [file,key]=samples[j];
 const row=(ico,k,cl='')=>`<div class="treeRow ${cl}">${ico}${k}</div>`;
 if(n!==null){
 const group=navTopics()[n];
 return `<div class="tree"><strong>${items[n].name}</strong><div class="group">${ic('chevron-down',13)}${group[0]}</div>${group.slice(1).map((s,i)=>row(ic(n===2?(i===0?'database':'layout'):n===4?'terminal':n===5?'layers':n===6?'tasklist':n===7?'globe':n===0?'arrow-right':'file',16),s,i===(n===2||n===3?1:0)?'on':'')).join('')}</div>`
 }
 return `<div class="tree"><strong>${t('Файлы','Files')}${ic('ellipsis',17)}</strong>
 ${row(ic('chevron-right',13)+im('folder',18),'assets')}${row(ic('chevron-down',13)+im('folder',18),'src')}
 ${row(im(key,18),file,'on child')+row(im('json',18),'config.json','child')+row(ic('chevron-right',13)+im('folder',18),'tests')+row(im('markdown',18),'README.md','root')+(j===1?row(im('cargo',18),'Cargo.toml','root'):'')}</div>`
}
function terminal(j){
 const answer=({3:'All files formatted.',4:'0 errors, 0 warnings',5:'VITE  ready in 123 ms',9:'mission: "Atlas"',10:'Go!'})[j]||'Liftoff!';
 return `<div class="term"><div class="termHead"><strong>${t('Терминал','Terminal')}</strong>${t('Вывод','Output')} <b></b>zsh ${ic('add',14)}${ic('ellipsis',15)}</div><div class="stdout"><em>atlas</em> <s>main</s> ${ic('chevron-right',12)} ${samples[j][3]}<br>${answer}<br><em>atlas</em> <s>main</s> ${ic('chevron-right',12)} <b></b></div></div>`
}
function toolPanel(n){
 const control=(x,a)=>`<div class="cmd">${x}<b>${a}</b></div>`;
 const crumbs=(...list)=>`<div class="bar">${list.map(s=>`<span>${s}</span>`).join('')}</div>`;
 const sql=rows=>`<div class="data">${rows.map(row=>'<div>'+row.map(s=>'<span>'+s+'</span>').join('')+'</div>').join('')}</div>`;
 const tag=s=>`<em class="active">${s}</em>`;
 const field=x=>`<div class="snippet">${x}</div>`;
 const line=(i,k,v)=>`<div class="ln"><u>${i}</u>${k}${v}</div>`;
 const data=t('Результат','Results'),send=t('Отправить','Send');
 const tabs=crumbs(t("Запрос","Query"),t("Данные","Data"),t("Структура","Structure"),t("Связи","Relations"));
 let view='';
 switch(n){
 case 0:view=control(tag('GET')+'  api.atlas.dev/v1/crew',send)+crumbs(t('Параметры','Params'),t('Заголовки','Headers'),t('Тело','Body'))+sql([['Key','Value',''],['mission','atlas','✓'],['limit','3','✓']])+
 `<h4>${t('Ответ','Response')} ${tag('200 OK')}<small>84 ms</small></h4>`+field('{\n  "mission": "Atlas",\n  "crew": [\n    "Mira", "Leo", "Ada"\n  ]\n}');break;
 case 1:view=control(ic('git-branch',16)+'  main',t('Получить','Fetch'))+crumbs(t('Изменения','Changes'),t('История','History'))+`<h4>${im('rust',19)} src/flight.rs  ${tag('+2')} <small>−1</small></h4>`+field('<small>@@ -1,5 +1,6 @@</small>\n fn launch(fuel: u32) -> bool {\n<del>−    fuel > 42</del><ins>+    let reserve = 42;\n+    fuel > reserve</ins> }')+control('Update launch reserve',t('Коммит','Commit'));break;
 case 2:view=tabs+control(ic('database',16)+'  atlas / public',ic('play',14)+t(' Выполнить',' Run'))+field(line(1,tag('SELECT '),'id, name, status')+line(2,tag('FROM '),'missions')+line(3,tag('ORDER BY '),'id;'))+`<h4>${data} <small>4 rows · 12 ms</small></h4>`+sql([['id','name','status'],['01','Atlas',tag('Active')],['02','Odyssey','Planned'],['03','Zenith','Planned'],['04','Aurora','Done']]);break;
 case 3:view=crumbs(t('Документы','Documents'),t('Индексы','Indexes'))+control('{ type: "launch" }',t('Найти','Find'))+field('{\n  "_id": "7ca83e",\n  "type": "launch",\n  "flight": "Atlas",\n  "speed": 7860\n}')+field('{\n  "_id": "7ca842",\n  "type": "launch",\n  "flight": "Odyssey",\n  "speed": 7910\n}');break;
 case 4:view=crumbs(t('Терминал','Terminal'),'SFTP',t('Порты','Ports'))+`<h4>${ic('lock',16)}atlas-dev ${tag('SSH')}</h4>`+field('Welcome to Ubuntu 24.04 LTS\n\n'+tag('dev@atlas')+' ~/app % ls\nCargo.toml   src   target\n\n'+tag('dev@atlas')+' ~/app % cargo test\n    Finished in 0.92s\n\nrunning 2 tests\ntest preflight ... '+tag('ok')+'\ntest launch    ... '+tag('ok')+'\n\n'+tag('dev@atlas')+' ~/app % ▌');break;
 case 5:view=control(ic('layers',17)+'  atlas',tag('3 / 3'))+sql([['Container','Image','Port'],[tag('● api'),'atlas:dev','8080'],[tag('● db'),'postgres:17','5432'],[tag('● cache'),'redis:7','6379']])+crumbs(t('Логи','Logs'),t('Порты','Ports'),t('Файлы','Files'))+field('12:20:41  Starting atlas-api\n12:20:42  Connected to db\n12:20:42  Server ready on :8080\n12:20:43  GET /health    '+tag('200 OK'));break;
 case 6:view=control(ic('tasklist',17)+'  Atlas',t('+ Задача','+ New task'))+crumbs(t('Доска','Board'),t('Список','List'))+`<div class="board">${t(['В планах','В работе','Готово'],['To do','In progress','Done']).map((x,i)=>`<div>${x}${[0,1].map(k=>`<div><small>AT-${28-i*2-k}</small>${t(['Настроить CI','Миграции','Проверка API','Навигация','Новый логотип','Темы'],['Set up CI','Migrations','Test API','Navigation','New logo','Themes'])[i*2+k]}<u></u></div>`).join('')}</div>`).join('')}</div>`;break;
 case 7:view=control(ic('arrow-left',16)+ic('refresh',16)+'   localhost:3000',ic('browser',16))+`<div class="pageMock"><b>${ic('globe',22)} Atlas</b><h3>Mission control</h3><p>All systems operational</p><div class="spark"></div></div>`;break;
 case 8:view=control('Atlas.pdf', '1 / 8')+`<div class="paper"><small>01    /    FLIGHT SYSTEMS</small><h3>Atlas</h3>Mission report<div class="chart">${[34,46,36,54,63,73,59,84,97,82,107,112].map(h=>'<b style="height:'+h+'px"></b>').join('')}</div><strong>Flight telemetry</strong><p>Launch sequence completed. The payload reached its target orbit on schedule.</p></div>`;break;
 }
 return `<div class="toolPanel">${view}</div>`
}
function editorHTML(){
 const j=step===1||!ex.size&&step>2?1:active,n=step===3?peek:null;
 const [file,key,lg]=samples[j],sel=n!==null;
 const title=sel?mark(n,19)+items[n].name:im(key,18)+file;
 const extra=step===4?[...mods].slice(0,4).map(i=>mark(i,18)).join(''):'';
 return `<div class="window" style="${palette(theme)}">
 <div class="titlebar"><span class="dots"><u></u><u></u><u></u></span>${im('folder',18)}<strong>Atlas</strong>${ic('chevron-down',13)}<div class="q">${ic('search',14)}${t('Поиск файлов и команд','Search files and commands')}</div><b></b>${ic('layout-sidebar-left',17)}${ic('layout-panel',17)}${ic('layout-sidebar-right',17)}</div>
 <div class="inner"><div class="rail">${['files','search','source-control','debug-alt','extensions','layers'].map((k,i)=>'<span class="'+((sel?5:0)===i?'on':'')+'">'+ic(k,20)+'</span>').join('')}<b></b>${ic('account',18)}${ic('settings-gear',19)}</div>${tree(j,n)}
 <div class="work"><div class="tabs"><strong>${title}${ic('close',13)}</strong>${sel?im(key,17)+file:im('json',17)+'config.json'}<b></b>${ic('split-horizontal',16)}${ic('ellipsis',16)}</div>
 ${sel?toolPanel(n):codeBlock(samples[j][4])+terminal(j)}</div></div>
 <div class="status">${ic('check',14)}${t('Готово','Ready')}${ic('git-branch',13)}main <b></b>${extra} UTF-8　${sel?items[n].name:lg} ${ic('bell',14)}</div>
 ${theme===4?'<div class="snow">'+Array.from({length:43},(_,i)=>`<u style="left:${i*77%101}%;top:${i*i*7%101}%;--n:${i%13}"></u>`).join('')+'</div>':''}</div>`
}
