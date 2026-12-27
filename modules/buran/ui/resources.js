// Docker CLI data is never markup. Keep presentation and user-entered arguments separate.
(() => {
  'use strict';
  const required = (condition, code) => { if (!condition) throw Error(code); };
  const validName = value => /^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,127}$/.test(value);
  const clean = o => Object.fromEntries(Object.entries(o).filter(([,v]) =>
    v != null && v !== '' && (!Array.isArray(v) || v.length)));
  const lines = s => (s || '').split(/\r?\n/).filter(s => s.length);
  const ref = value => {
    const image = value.trim();
    required(image.length<=512 && /^[a-zA-Z0-9][a-zA-Z0-9._:/-]*(?:@sha256:[a-fA-F0-9]{64})?$/.test(image) &&
      !image.split('/').some(p=>['','.','..'].includes(p)), 'image');
    return image;
  };
  function relative(path) {
    required(path && !/^[\/-]|[\\\x00-\x1f\x7f]/.test(path) &&
      !path.split('/').some(p=>p==='..'||p.toLowerCase()==='.git'), 'path');
    return path;
  }
  function runArgs(form) {
    const image = ref(form.image), name = form.name.trim();
    required(!name || validName(name), 'name');
    const ports = lines(form.ports).map(line => {
      const m = /^(?:127\.0\.0\.1:)?(\d{1,5}):(\d{1,5})(\/(?:tcp|udp))?$/.exec(line.trim());
      required(m && [m[1],m[2]].every(n => +n >= 1 && +n <= 65535), 'ports');
      return '127.0.0.1:' + (+m[1]) + ':' + (+m[2]) + (m[3] || '');
    });
    const volumes = lines(form.volumes).map(value => {
      const [name,mount,mode,...extra] = value.trim().split(':');
      required(validName(name) && mount?.startsWith('/') && !/[,\\]/.test(mount) &&
        !mount.slice(1).split('/').some(p=>['','.','..'].includes(p)) &&
        !extra.length && [undefined,'ro','rw'].includes(mode), 'volumes');
      return value.trim();
    });
    const env = lines(form.env), command = lines(form.command);
    required(env.every(line => /^[A-Za-z_][A-Za-z0-9_]*=/.test(line)), 'env');
    required(ports.length <= 64 && volumes.length <= 64 && env.length <= 128 && command.length <= 128 &&
      [...env,...command].every(v => new TextEncoder().encode(v).length <= 4096), 'limit_exceeded');
    required(!form.network || (validName(form.network) && form.network.toLowerCase() !== 'host'), 'network');
    return clean({image,name,ports,volumes,env,command,network:form.network,restart:form.restart});
  }
  function composeArgs(form) {
    const file = form.file.trim(), projectName = form.projectName.trim(), service = form.service.trim();
    required(/\.ya?ml$/.test(file), 'yaml');
    relative(file);
    required(!projectName || /^[a-z0-9][a-z0-9_-]{0,127}$/.test(projectName), 'project');
    required(!service || (validName(service) && !['down','config'].includes(form.action)), 'service');
    return clean({file,projectName,service,build:form.action==='up' && form.build || undefined,
      confirmed:form.action==='down' || undefined});
  }
  function imageName(row) {
    const repo = row.Repository, tag = row.Tag;
    if (!repo || repo === '<none>') return row.ID;
    if (tag && tag !== '<none>') return repo + ':' + tag;
    return row.Digest && row.Digest !== '<none>' ? repo + '@' + row.Digest : row.ID;
  }
  function imageSize(label) {
    const units=/^(\d+(?:\.\d+)?)\s*([kmgtpe]?)(i?)b$/i.exec(label);
    return units? Number(units[1])*(units[3]?1024:1000)**' kmgtpe'.indexOf(units[2].toLowerCase()):-1;
  }
  function created(row) {
    const time=String(row.CreatedAt||'').replace(/^(\d{4}-\d{2}-\d{2}) (\d{2}:\d{2}:\d{2}) ([+-]\d\d)(\d\d).*$/,'$1T$2$3:$4');
    return Date.parse(time) || 0;
  }
  function inventory(mode, state) {
    const usage = new Map(), add = (key,c) => {
      if (!key) return;
      if (!usage.has(key)) usage.set(key,[]);
      usage.get(key).push(c);
    };
    for (const c of state.containers) {
      if (mode==='compose') add(c.project,c);
      else if (mode==='images') add(c.image,c);
      else for (const name of c[mode] || []) add(name,c);
    }
    const data = state[mode==='compose'?'projects':mode] || [];
    return data.map(row => {
      const name = mode==='images' ? imageName(row) : row.Name;
      if (!name) return null;
      let used = usage.get(name) || [];
      let values;
      if (mode==='images') {
        if (name.endsWith(':latest')) used=used.concat(usage.get(row.Repository)||[]);
        values=[row.ID?.replace(/^sha256:/,'').slice(0,12),row.Size,row.CreatedSince || row.CreatedAt];
      } else if (mode==='compose') values=[row.Status, row.ConfigFiles];
      else values=[row.Driver,row.Scope];
      return {name,values:values.map(v=>v||'—'),used,row};
    }).filter(Boolean);
  }

  function resources(B) {
    const {el,button,icon,t} = B;
    const tr = (en,ru) => () => t(en,ru);
    const close = tr('Close','Закрыть'), buildTitle = tr('Build Image','Собрать образ');
    const runTitle = tr('Run Container','Запустить контейнер'), pullTitle=tr('Pull Image','Скачать образ');
    const serviceLabel=tr('Service','Сервис'), projectLabel=tr('Project Name','Имя проекта');
    const imageLabel=tr('Image','Образ'), networkLabel=tr('Network','Сеть');
    const glyph={images:'image',volumes:'volume',networks:'network',compose:'compose'};
    const listTitle = mode => ({images:t('Images','Образы'),volumes:t('Volumes','Тома'),
      networks:t('Networks','Сети'),compose:t('Compose Projects','Проекты Compose')})[mode];
    const textButton = (ic,label,fn,style='') => button(ic,label,label,fn,style);
    const tool = (ic,label,fn,kind='') => button(ic,'',label,fn,'br-tool '+kind);
    const hint = text => el('p','br-note',text);
    const display = value => el('span','br-value',String(value));
    const fact = (label,value) => el('div','br-fact',el('span','',label),display(value));
    const formatError = e => {
      const msgs={
        image:t('Enter an image name and optional tag.','Укажите имя образа и при необходимости тег.'),
        name:t('Use letters, digits, dots, dashes and underscores. Start with a letter or digit.',
          'Используйте латиницу, цифры, точки, дефисы и подчёркивания. Первый символ — буква или цифра.'),
        ports:t('Use one mapping per line, e.g. 8080:80 or 5353:53/udp. Ports range from 1 to 65535.',
          'На каждой строке укажите пару портов от 1 до 65535, например 8080:80 или 5353:53/udp.'),
        volumes:t('Use a named volume and an absolute container path, e.g. data:/var/data:ro.',
          'Укажите именованный том и абсолютный путь в контейнере, например data:/var/data:ro.'),
        env:t('Use KEY=value, one variable per line.','Пишите переменные в формате KEY=value, по одной на строку.'),
        path:t('Enter a path inside the trusted project.','Укажите путь внутри доверенного проекта.'),
        yaml:t('Choose a project .yml or .yaml file.','Выберите в проекте файл .yml или .yaml.'),
        project:t('A project name needs lowercase letters, digits, dashes or underscores.',
          'Для имени проекта используйте строчную латиницу, цифры, дефисы и подчёркивания.'),
        service:t('Check the service name. Down and Config apply to the whole project.',
          'Проверьте имя сервиса. Удаление проекта и просмотр конфигурации доступны для всех сервисов сразу.'),
        changed:t('Docker context changed. Review your selection again.','Контекст Docker изменился. Проверьте выбор ещё раз.'),
        network:t('Choose an available network.','Выберите доступную сеть.'),
        container:t('Select a container.','Выберите контейнер.')
      };
      return Object.hasOwn(msgs,e.message) ? msgs[e.message] : B.explain(e);
    };

    let dialog, seq=0;
    // A two-step sheet freezes the exact request before review. Never read edited
    // fields, infer a different target or switch contexts after that point.
    function sheet(ic,title) {
      if (dialog?.open) return;
      const engine = B.state.engine, id='buran-resource-'+(++seq);
      const dlg=dialog=el('dialog','br-sheet');
      const heading=el('h2','',title);
      heading.id=id;
      dlg.setAttribute('aria-labelledby',id);
      const content=el('div','br-content'), fields=el('div','br-fields');
      const note=el('div','br-alert'), foot=el('div','br-foot');
      note.setAttribute('role','alert');
      const form=el('form','',el('div','br-top',icon(ic),heading,tool('x',close(),()=>dlg.close())),
        el('div','br-engine',icon('server'),engine),content,note,foot);
      dlg.append(form);
      const controls={};
      function field(key,label,value='',placeholder='',type='text',long=false,help='') {
        const input=controls[key]=el(Array.isArray(type)?'select':type==='lines'?'textarea':'input');
        if (Array.isArray(type)) {
          for (const [val,caption] of type) {
            const opt=el('option','',caption);
            opt.value=val;
            input.append(opt);
          }
        } else if (type==='lines') input.rows=3;
        else input.type=type;
        input.name=key;
        input.autocomplete='off';input.spellcheck=false;input.autocapitalize='off';
        input.placeholder=placeholder;
        if (type==='checkbox') input.checked=!!value; else input.value=value;
        const wrap=el('label','br-label'+(long?' br-wide':'')+(type==='checkbox'?' br-flag':''),
          el('span','',label),input,help?hint(help):null);
        fields.append(wrap);
        return input;
      }
      function suggest(key,list) {
        if (!list.length) return;
        const options=el('datalist','');
        options.id=id+'-'+key;
        for (const label of new Set(list)) {
          const option=el('option','');option.value=label;options.append(option);
        }
        controls[key].setAttribute('list',options.id);
        fields.append(options);
      }
      let request, pending=false;
      const values=()=>Object.fromEntries(Object.entries(controls).map(([k,v])=>[k,v.type==='checkbox'?v.checked:v.value]));
      const back=()=>{
        request=null;
        note.textContent='';
        content.replaceChildren(fields);
        foot.replaceChildren(textButton('',t('Cancel','Отмена'),()=>dlg.close()),textButton('chevron-right',
          t('Review','Проверить'),proceed,'primary'));
      };
      let compile;
      async function proceed(){
        if (pending || !dlg.open) return;
        note.textContent='';
        try {
          required(B.state.engine===engine,'changed');
          if (!request) {
            request=compile(values());
            const {facts,warning,danger,label}=request;
            const confirm=textButton('check',label,proceed,danger?'danger':'primary');
            const edit=textButton('',t('Back','Назад'),back);
            content.replaceChildren(el('div','br-summary',...facts.filter(([,v])=>v).map(([k,v])=>fact(k,v))),
              el('div','br-caution'+(danger?' br-risk':''),icon('info'),el('span','',warning)));
            foot.replaceChildren(edit,confirm);
            content.scrollTop=0;
            edit.focus();
            return;
          }
          const {op,args,read,label}=request;
          pending=true;
          const status=el('span','br-wait',t('Working…','Выполняется…'));
          status.setAttribute('role','status');
          foot.replaceChildren(status);
          const result = read ? await B.call(op,args) : await B.act(op,args);
          if (!dlg.open) return;
          if (read || ['image_build','image_push','compose_build','compose_up'].includes(op) && result?.output) {
            const out=el('pre','br-output',result?.output || t('No output','Нет вывода'));
            out.tabIndex=0;
            content.replaceChildren(out);
            const done=textButton('check',close(),()=>dlg.close(),'primary');
            foot.replaceChildren(textButton('',t('Back','Назад'),back),done);
            done.focus();
          } else {
            dlg.close();
            B.toast(t('Completed','Готово')+' · '+label);
          }
        } catch(e) {
          if (pending) back();
          note.textContent=formatError(e);
        } finally { pending=false; }
      }
      form.onsubmit=e=>{e.preventDefault(); if (content.contains(fields)) void proceed();};
      dlg.onclose=()=>{dlg.remove();if(dialog===dlg)dialog=null;};
      function open(make) {
        compile=make;
        back();
        document.body.append(dlg);
        dlg.showModal();
        fields.querySelector('input,select,textarea')?.focus();
      }
      return {field,suggest,fields,controls,open};
    }

    function run(image='') {
      const s=sheet('play',runTitle());if(!s)return;
      const {field,suggest}=s;
      field('image',imageLabel(),image,'nginx:alpine');
      suggest('image',B.state.images.map(imageName).filter(Boolean));
      field('name',t('Container Name','Имя контейнера'),'','web');
      const networks=B.state.networks.filter(n=>n.Name&&n.Name!=='host');
      field('network',networkLabel(),'','',[['',t('Default','По умолчанию')],...networks.map(n=>[n.Name,n.Name])]);
      field('restart',t('Restart Policy','Перезапуск'),'no','',[['no',t('Never','Никогда')],['always',t('Always','Всегда')],
        ['on-failure',t('On failure','При ошибке')],['unless-stopped',t('Unless stopped','До ручной остановки')]]);
      field('ports',t('Ports · localhost','Порты · localhost'),'','8080:80\n5353:53/udp','lines');
      field('volumes',t('Named Volumes','Именованные тома'),'','data:/var/data\nconfig:/etc/app:ro','lines');
      field('env',t('Environment','Переменные окружения'),'','MODE=dev','lines',false,
        t('Values are visible in Docker.','Значения видны в Docker.'));
      field('command',t('Command and Arguments','Команда и аргументы'),'','echo\nHello world','lines',false,
        t('One argument per line, without shell quotes.','По одному аргументу на строку, без кавычек оболочки.'));
      s.open(f=>{
        const args=runArgs(f);
        return {op:'container_run',args,label:t('Run','Запустить'),facts:[
          [imageLabel(),args.image],[t('Container','Контейнер'),args.name],[networkLabel(),args.network||t('Default','По умолчанию')],
          [t('Restart','Перезапуск'),args.restart],[t('Ports','Порты'),args.ports?.join('\n')],
          [t('Volumes','Тома'),args.volumes?.join('\n')],[t('Variables','Переменные'),args.env?.map(v=>v.split('=')[0]).join(', ')],
          [t('Command','Команда'),args.command&&JSON.stringify(args.command)]],
          warning:t('Docker may pull the image. Its code will run and can change writable volumes.',
            'Docker может скачать образ. Код внутри контейнера получит доступ на запись к подключённым томам без отметки ro.')};
      });
    }
    function imageJob(op,image='') {
      const push=op==='push',tag=op==='tag',build=op==='build';
      const title=build?buildTitle():tag?t('Tag Image','Добавить тег'):push?t('Push Image','Опубликовать образ'):pullTitle();
      const s=sheet(build?'build':tag?'tag':push?'upload':'download',title);if(!s)return;
      s.field('image',imageLabel(),image,'registry.example/team/app:1.0','text',true).readOnly=tag||push;
      if (tag) s.field('tag',t('New Reference','Новая ссылка'),'','team/app:1.1','text',true);
      if (build) {
        s.field('contextDir',t('Build Context','Контекст сборки'),'.');
        s.field('dockerfile','Dockerfile','','Dockerfile');
        s.fields.append(hint(t('Both paths are relative to the project. Leave Dockerfile blank to use the one in the context.',
          'Оба пути указываются от корня проекта. Оставьте Dockerfile пустым, чтобы использовать файл из контекста.')));
      }
      s.open(f=>{
        const args={image:ref(f.image)};
        if(tag)args.tag=ref(f.tag);
        if(push)args.confirmed=true;
        if(build){
          args.contextDir=relative(f.contextDir.trim()||'.');
          if(f.dockerfile.trim())args.dockerfile=relative(f.dockerfile.trim());
        }
        return {op:'image_'+op,args,label:title,danger:push,facts:[[imageLabel(),args.image],[t('New Reference','Новая ссылка'),args.tag],
          [t('Context','Контекст'),args.contextDir],['Dockerfile',build?(args.dockerfile||args.contextDir+'/Dockerfile'):null]],
          warning:push?t('All layers will be published to the registry. An existing remote tag may be replaced.',
            'Все слои будут отправлены в реестр. Существующий тег в реестре может быть заменён.'):
            build?t('Docker reads the build context and runs Dockerfile instructions. Only build trusted projects.',
              'Docker прочитает контекст сборки и выполнит инструкции Dockerfile. Собирайте только доверенные проекты.'):
            tag?t('An existing local tag can change its target.','Существующий локальный тег может начать указывать на другой образ.'):
            t('This can update an existing local tag.','Загрузка может обновить существующий локальный тег.')};
      });
    }
    const pull=()=>imageJob('pull'),build=()=>imageJob('build');

    function compose(file='', project='') {
      const s=sheet('compose','Docker Compose');if(!s)return;
      const files=B.state.files || [];
      const manual=t('Enter a relative path','Ввести относительный путь');
      const choose=s.field('choice',t('Project File','Файл проекта'),files.includes(file)?file:'','',
        [['',t('Select a file…','Выберите файл…')],...files.map(f=>[f,f]),['/',manual]],true);
      const entry=s.field('file',manual,file,'infra/compose.yaml','text',true);
      if (file&&!files.includes(file) || !files.length) choose.value='/';
      choose.onchange=()=>{entry.parentElement.hidden=choose.value!=='/';};
      choose.onchange();
      const action=s.field('action',t('Action','Действие'),'up','',[
        ['up',t('Create and start','Создать и запустить')],['start',t('Start','Запустить')],
        ['stop',t('Stop','Остановить')],['restart',t('Restart','Перезапустить')],
        ['pull',t('Pull images','Скачать образы')],['build',t('Build','Собрать')],
        ['logs',t('View logs','Посмотреть логи')],['config',t('View configuration','Посмотреть конфигурацию')],
        ['down',t('Remove project','Удалить проект')]]);
      const name=s.field('projectName',projectLabel(),project,t('From Compose','Из Compose'));
      s.suggest('projectName',B.state.projects.map(p=>p.Name));
      const service=s.field('service',serviceLabel(),'',t('All services','Все сервисы'));
      s.suggest('service',B.state.containers.filter(c=>!project||c.project===project).map(c=>c.service).filter(Boolean));
      const build=s.field('build',t('Build before start','Собрать перед запуском'),false,'','checkbox');
      action.onchange=()=>{
        build.parentElement.hidden=action.value!=='up';
        service.disabled=['down','config'].includes(action.value);
        name.placeholder=action.value==='down'?t('Required','Обязательно'):t('From Compose','Из Compose');
      };
      action.onchange();
      s.open(f=>{
        const args=composeArgs({...f,file:f.choice==='/'?f.file:f.choice,service:service.disabled?'':f.service});
        const down=f.action==='down', read=['config','logs'].includes(f.action);
        if(down)required(args.projectName,'project');
        const label=action.selectedOptions[0].textContent;
        return {op:'compose_'+f.action,args,read,label,danger:down,
          facts:[[t('File','Файл'),args.file],[projectLabel(),args.projectName||t('Compose default','Определит Compose')],
            [serviceLabel(),args.service||t('All services','Все сервисы')],[t('Action','Действие'),label],
            [t('Build','Сборка'),args.build?t('Before start','Перед запуском'):null]],
          warning:read?t('Compose reads the project configuration. The output may contain secrets.',
            'Compose прочитает конфигурацию проекта. Вывод может содержать секреты.'):
            (down?t('Containers and project networks will be removed. Data in container layers will be lost. ',
              'Контейнеры и сети проекта будут удалены. Данные внутри контейнеров будут потеряны. '):'')+
            t('Check the Compose file first. It can run code, mount host directories and expose ports.',
              'Проверьте файл Compose. Он может запускать код, подключать каталоги компьютера и открывать порты.')};
      });
    }
    function create(kind) {
      const volume=kind==='volume', label=t('Create','Создать');
      const s=sheet(kind,volume?t('Create Volume','Создать том'):t('Create Network','Создать сеть'));if(!s)return;
      const title=t('Name','Имя');
      s.field('name',title,'',volume?'app_data':'app_net','text',true);
      s.open(f=>{
        const name=f.name.trim();
        required(validName(name),'name');
        return {op:kind+'_create',args:{name},label,facts:[[title,name]],warning:volume?
          t('Docker creates persistent storage. An existing volume may be reused.',
            'Docker создаст постоянное хранилище. Если такой том уже есть, он может быть использован повторно.'):
          t('Docker will create a network with the default driver.','Docker создаст сеть с драйвером по умолчанию.')};
      });
    }
    async function remove(kind,item) {
      const engine=B.state.engine, label=t('Remove','Удалить');
      const consequence=kind==='volume'?t('All data in this volume will be permanently lost.',
        'Все данные тома будут безвозвратно потеряны.'):kind==='image'?
        t('Docker will remove this reference and possibly its local image.','Docker удалит эту ссылку и, возможно, сам локальный образ.'):
        t('Containers can no longer join this network.','Контейнеры больше не смогут подключаться к этой сети.');
      const target=engine+' · '+item.name+(kind==='image'?' · '+item.row.ID:'');
      if (!await B.confirm(label+' · '+item.name+'?',target+'\n'+consequence,label,true)) return;
      if (B.state.engine!==engine || !B.state[kind+'s'].some(row=>kind==='image'?
          imageName(row)===item.name&&row.ID===item.row.ID : row.Name===item.name && row.ID===item.row.ID))
        return B.toast(formatError(Error('changed')));
      await B.act(kind+'_remove',{[kind==='image'?'image':'name']:item.name,confirmed:true});
      B.toast(t('Removed','Удалено')+' · '+item.name);
    }
    function link(item,disconnect) {
      const label=disconnect?t('Disconnect','Отключить'):t('Connect','Подключить');
      const s=sheet('link',label+' · '+item.name);if(!s)return;
      const options=disconnect?item.used:B.state.containers.filter(c=>!item.used.includes(c));
      const container=t('Container','Контейнер');
      s.field('id',container,'','',[['',t('Select a container…','Выберите контейнер…')],...options.map(c=>[c.id,c.name])],true);
      s.open(({id})=>{
        const c=options.find(c=>c.id===id);
        required(c,'container');
        return {op:disconnect?'network_disconnect':'network_connect',args:{id,name:item.name},label,danger:disconnect,
          facts:[[networkLabel(),item.name],[container,c.name],['ID',id]],warning:disconnect?
            t('Active connections over this network will close.','Соединения через эту сеть прервутся.'):
            t('Other members of the network can reach this container.','Контейнер станет доступен другим участникам сети.')};
      });
    }

    function actions(mode,item) {
      if (mode==='compose') return [textButton('settings',t('Manage','Управлять'),()=>compose(item.row.localFile||'',item.name))];
      const kind=glyph[mode], list=[];
      if (mode==='images') {
        list.push(tool('play',runTitle(),()=>run(item.name)),tool('tag',t('Add Tag','Добавить тег'),()=>imageJob('tag',item.name)));
        if(item.name!==item.row.ID&&!item.name.includes('@'))
          list.push(tool('upload',t('Push','Опубликовать'),()=>imageJob('push',item.name)));
      } else if(mode==='networks'){
        if (['host','none','bridge'].includes(item.name)) return list;
        if (item.used.length<B.state.containers.length)
          list.push(tool('link',t('Connect Container','Подключить контейнер'),()=>link(item,false)));
        if (item.used.length)list.push(tool('x',t('Disconnect Container','Отключить контейнер'),()=>link(item,true)));
      }
      if (!item.used.length || mode==='images')
        list.push(tool('trash',t('Remove','Удалить'),()=>remove(kind,item),'br-remove'));
      return list;
    }
    const screens=new Map();
    let generation=0;
    function render(mode,root) {
      const rev=++generation;
      if (!screens.has(mode)) screens.set(mode,{query:'',col:0,order:1,page:0});
      const view=screens.get(mode), engine=B.state.engine;
      if(view.engine!==engine) Object.assign(view,{engine,query:'',page:0,key:null});
      const heading=listTitle(mode), records=inventory(mode,B.state);
      if(mode==='compose')for(const item of records){
        item.values[0]=item.values[0].replace(/\b(running|paused|created|exited|restarting|dead)\b/g,
          state=>t(state,({running:'Работают',paused:'На паузе',created:'Созданы',exited:'Остановлены',restarting:'Перезапуск',dead:'Ошибка'})[state]));
        if(item.row.localFile)item.values[1]=item.row.localFile;
      }
      const badge=el('span','br-badge'), search=el('input','');
      search.type='search';search.placeholder=t('Search','Поиск');
      search.setAttribute('aria-label',heading+' · '+search.placeholder);
      search.value=view.query;
      const bar=el('div','br-bar',el('h1','',heading),badge,
        el('label','br-search',icon('search'),search));
      if (mode==='images') {
        bar.append(textButton('build',t('Build','Собрать'),build),textButton('download',t('Pull','Скачать'),pull,'primary'));
      } else bar.append(mode==='compose'?textButton('compose',t('Open Compose','Открыть Compose'),()=>compose(),'primary'):
        textButton('plus',t('Create','Создать'),()=>create(glyph[mode]),'primary'));
      const table=el('div','br-scroll'),pager=el('div','br-pager'),detail=el('section','br-detail');
      detail.hidden=true;
      const error=mode==='compose' && B.state.composeError;
      const panel=el('section','br',bar,table,pager,detail);
      const old=root.querySelector('.br-search input');
      const restore=old && old===document.activeElement;
      root.replaceChildren(panel);
      if(restore)search.focus();
      function highlight(key) {
        view.key=key;
        for(const row of table.querySelectorAll('tbody tr'))row.classList.toggle('br-active',row.dataset.key===key);
      }
      function dismiss(){
        highlight(null);detail.hidden=true;detail.replaceChildren();
      }
      let loadId=0;
      async function inspect(item) {
        const index=++loadId, {name,used,row}=item;
        highlight(name);
        const summary=el('div','br-info');
        const title=el('div','br-top',icon(glyph[mode]),el('h2','',name),tool('x',close(),dismiss));
        const details=el('div','br-inspect',summary);
        detail.replaceChildren(title,details);
        detail.hidden=false;
        const members=used.map(c=>c.name).join(', ');
        summary.append(fact(t('Containers','Контейнеры'),members||'—'));
        if (mode==='compose') {
          summary.append(fact(t('Status','Состояние'),row.Status||'—'),
            fact(t('Files','Файлы'),row.ConfigFiles||'—'),
            fact(t('Services','Сервисы'),[...new Set(used.map(c=>c.service).filter(Boolean))].join(', ')||'—'));
          return;
        }
        const loading=hint(t('Loading…','Загрузка…'));
        details.append(loading);
        const valid=()=>view.key===name && generation===rev && index===loadId && engine===B.state.engine;
        try {
          const data=await B.call('inspect',{kind:glyph[mode],id:row.ID||name});
          if (!valid())return;
          const labels={Id:'ID',Os:t('OS','ОС'),Architecture:t('Architecture','Архитектура'),Created:t('Created','Создан'),
            CreatedAt:t('Created','Создан'),Driver:t('Driver','Драйвер'),Scope:t('Scope','Область'),
            Internal:t('Internal','Внутренняя'),EnableIPv6:'IPv6',Mountpoint:t('Mount Point','Путь монтирования')};
          for (const [k,label] of Object.entries(labels)) if(data[k]!=null)
            summary.append(fact(label,typeof data[k]==='boolean'?(data[k]?t('Yes','Да'):t('No','Нет')):data[k]));
          const expand=el('details','',el('summary','',t('Inspect JSON · may contain secrets','JSON · может содержать секреты')));
          expand.ontoggle=()=>{if(expand.open && expand.childElementCount===1)expand.append(el('pre','br-output',JSON.stringify(data,null,2)));};
          if (mode==='images') {
            const layers=el('details','',el('summary','',t('Layer History','История слоёв')));
            let loaded=false;
            layers.ontoggle=async()=>{
              if(!layers.open||loaded||!valid())return;
              loaded=true;
              const body=el('div','br-layers',hint(t('Loading…','Загрузка…')));
              layers.append(body);
              try{
                const history=await B.call('history',{id:row.ID||name});
                if(!valid())return;
                body.replaceChildren(...history.map(layer=>fact(layer.Size||'—',layer.CreatedBy||layer.Comment||layer.ID)));
                if(!history.length)body.append(hint(t('No layers','Слоёв нет')));
              }catch(e){if(valid())body.replaceChildren(hint(formatError(e)));}
            };
            details.append(layers);
          }
          details.append(expand);
        } catch(e) {
          if (valid())details.append(el('p','br-alert',formatError(e)));
        } finally {loading.remove();}
      }

      const headers=[t('Name','Имя'),...(mode==='images'?['ID',t('Size','Размер'),t('Created','Создан')]:
        mode==='compose'?[t('Status','Состояние'),t('Files','Файлы')]:[t('Driver','Драйвер'),t('Scope','Область')]),
        t('Containers','Контейнеры')];
      if(mode==='images'){
        const dates=new Intl.DateTimeFormat(t('en-US','ru-RU'),{day:'numeric',month:'short',year:'numeric'});
        for(const item of records){
          item.time=created(item.row);
          if(item.time)item.values[2]=dates.format(item.time);
          item.bytes=imageSize(item.row.Size);
        }
      }
      const sortValue=item=>view.col===0?item.name:view.col===headers.length-1?item.used.length:
        mode==='images'&&view.col===2?item.bytes:mode==='images'&&view.col===3?item.time:item.values[view.col-1];
      const pageSize=60;
      function draw() {
        const query=view.query.trim().toLowerCase(), cmp=new Intl.Collator(undefined,{numeric:true});
        const rows=records.filter(r=>!query || [r.name,r.row.ID,...r.values,...r.used.map(c=>c.name)].join(' ').toLowerCase().includes(query));
        rows.sort((a,b)=>{
          const x=sortValue(a),y=sortValue(b);
          return view.order*(typeof x==='number'?x-y:cmp.compare(x,y));
        });
        badge.textContent=rows.length;
        const pages=Math.max(1,Math.ceil(rows.length/pageSize));
        view.page=Math.min(pages-1,Math.max(0,view.page));
        pager.hidden=pages===1;
        if(pages>1){
          const prev=tool('chevron-down',t('Previous','Назад'),()=>{view.page--;draw();},'br-prev');
          const next=tool('chevron-right',t('Next','Вперёд'),()=>{view.page++;draw();});
          prev.disabled=view.page===0;next.disabled=view.page===pages-1;
          pager.replaceChildren(prev,el('span','',(view.page+1)+' / '+pages),next);
        }
        if(!rows.length){
          dismiss();
          table.replaceChildren(el('div','br-empty',icon(query?'search':glyph[mode]),el('b','',query?
            t('No matches','Ничего не найдено'):error?t('Could not load Compose projects','Не удалось получить проекты Compose'):
              t('No resources here yet','Здесь пока пусто')),error?el('p','br-alert',B.explain(Error(error))):null));
          return;
        }
        const header=el('tr','');
        headers.forEach((label,i)=>{
          const selected=view.col===i;
          const th=el('th','',textButton(selected?'chevron-down':'',label,()=>{
            view.order=selected?-view.order:1;view.col=i;draw();
          }));
          th.scope='col';
          if (selected)th.setAttribute('aria-sort',view.order===1?'ascending':'descending');
          header.append(th);
        });
        header.append(el('th','',t('Actions','Действия')));
        const body=el('tbody','');
        const group=rows.slice(view.page*pageSize,(view.page+1)*pageSize);
        if(!group.some(r=>r.name===view.key))dismiss();
        for (const item of group) {
          const select=()=>view.key===item.name?dismiss():inspect(item);
          const key=textButton(glyph[mode],item.name,select,'br-name');
          const buttons=actions(mode,item);
          for(const b of buttons)b.setAttribute('aria-label',b.title+' · '+item.name);
          const row=el('tr','',el('td','',key),...item.values.map(v=>{
            const td=el('td','',String(v));td.title=v;return td;
          }),el('td','',String(item.used.length)),el('td','',el('div','br-actions',...buttons)));
          row.dataset.key=item.name;
          row.classList.toggle('br-active',view.key===item.name);
          row.onclick=e=>{if(!e.target.closest('button'))void select();};
          key.onkeydown=e=>{
            if(!['ArrowDown','ArrowUp'].includes(e.key))return;
            e.preventDefault();
            (e.key==='ArrowDown'?row.nextElementSibling:row.previousElementSibling)?.querySelector('button')?.focus();
          };
          body.append(row);
        }
        const grid=el('table','',el('thead','',header),body);
        grid.setAttribute('aria-label',heading);
        table.replaceChildren(grid);table.scrollTop=0;
      }
      search.oninput=()=>{view.query=search.value;view.page=0;draw();};
      panel.onkeydown=e=>{
        if(e.key==='Escape'&&!detail.hidden)dismiss();
        if((e.metaKey||e.ctrlKey)&&e.key.toLowerCase()==='f'){e.preventDefault();search.focus();search.select();}
      };
      draw();
      const selected=records.find(r=>r.name===view.key);
      if(selected)void inspect(selected);
    }
    return {render,run,pull,build,compose};
  }
  if (typeof window!=='undefined') window.BuranResources=resources;
  if (typeof module==='object' && module.exports) module.exports={resources,runArgs,composeArgs,inventory,imageName,relative,imageSize,created};
})();
