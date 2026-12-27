// Import Linear's issue export as inert local data. Only the confirmation
// handler writes anything, through Mission's checked, undoable restore path.
globalThis.MissionLinear = (() => {
  'use strict';
  const limit = 8 * 1024 * 1024;
  const encoder = new TextEncoder();
  const size = text => encoder.encode(text).length;
  const english = en => en;
  const palette = ['#86c9ff','#ff99ad','#c1a7fb','#7ee3d9','#ffcd81','#adca7d'];
  const statusMap = new Map([
    ['todo', ['backlog','triage','unstarted','todo','to do','open','planned','ready','new']],
    ['doing', ['started','doing','in progress','active']],
    ['review', ['review','in review','in qa','testing']],
    ['done', ['done','complete','completed','resolved','closed']],
    ['canceled', ['canceled','cancelled','duplicate']],
  ].flatMap(([status, names]) => names.map(name => [name, status])));
  // Linear's numeric priority runs in the opposite direction to Mission's.
  const priorityMap = new Map([
    ['no priority',0],['none',0],['0',0],['urgent',4],['1',4],['high',3],['2',3],
    ['medium',2],['3',2],['low',1],['4',1],
  ]);
  const normalize = s => s.trim().toLowerCase().replace(/[\s_-]+/g,' ');
  const aliases = new Map([
    ['identifier','id'],['issue id','id'],['issue identifier','id'],['issue title','title'],
    ['state','status'],['due','due date'],['label','labels'],['estimate points','estimate'],
    ['created at','created'],['updated at','updated'],['completed at','completed'],['archived at','archived'],
  ]);
  function checkSize(text, t) {
    if (text.length > limit || size(text) > limit)
      throw Error(t('The input and final board must each fit in 8 MiB.', 'Текст и итоговая доска должны занимать до 8 МиБ каждый.'));
  }
  function separator(text) {
    let quoted = false;
    for (const c of text.trimStart()) {
      if (c === '"') quoted = !quoted;
      if (quoted) continue;
      if (c === ',' || c === '\t' || c === ';') return c;
      if (c === '\n' || c === '\r') break;
    }
    return ',';
  }

  // Keep fields positional. Pasted headers are never used as object keys.
  function parse(source, t = english) {
    checkSize(source, t);
    if (/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f\ud800-\udfff]/u.test(source))
      throw Error(t('Invalid text. Paste a UTF-8 export.', 'Некорректный текст. Вставьте экспорт в UTF-8.'));
    const text = source.replace(/^\uFEFF/, '');
    const sep = separator(text);
    const end = c => c === sep || c === '\n' || c === '\r';
    const pad = c => c === ' ' || (c === '\t' && sep !== '\t');
    const rows = [];
    let row = [], i = 0;
    const fail = reason => { throw Error(t('Record ', 'Запись ') + (rows.length + 1) + ' · ' + reason); };
    const badQuote = t('Check the quotation marks.', 'Проверьте кавычки.');
    while (i <= text.length) {
      while (pad(text[i])) i++;
      let value;
      if (text[i] === '"') {
        const start = ++i;
        while (i < text.length) {
          if (text[i] !== '"') i++;
          else if (text[i + 1] === '"') i += 2;
          else break;
        }
        if (i === text.length) fail(badQuote);
        value = text.slice(start,i++).replace(/""/g,'"');
        while (pad(text[i])) i++;
        if (i < text.length && !end(text[i])) fail(badQuote);
      } else {
        const start = i;
        while (i < text.length && !end(text[i])) {
          if (text[i] === '"') fail(badQuote);
          i++;
        }
        value = text.slice(start,i).trimEnd();
      }
      row.push(value);
      if (row.length > 128) fail(t('Use at most 128 columns.', 'Допустимо до 128 столбцов.'));
      if (text[i] === sep) { i++; continue; }
      if (row.length > 1 || value.trim()) {
        if (rows.length && rows[0].length !== row.length)
          fail(t('Column count differs from the header.', 'Число столбцов отличается от заголовка.'));
        if (rows.length > 10000) fail(t('Use at most 10,000 issues.', 'Допустимо до 10 000 задач.'));
        rows.push(row);
      }
      row = [];
      if (text[i++] === '\r' && text[i] === '\n') i++;
    }
    return rows;
  }

  function validDay(value) {
    if (!/^\d{4}-\d\d-\d\d$/.test(value) || value.startsWith('0000')) return false;
    const date = new Date(value + 'T00:00:00Z');
    return Number.isFinite(date.getTime()) && date.toISOString().slice(0,10) === value;
  }
  function timestamp(value) {
    if (!validDay(value.slice(0,10)) || !/^\d{4}-\d\d-\d\d(?:[T ]\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:\d\d))?$/.test(value)) return 0;
    const at = Math.floor(Date.parse(value.replace(' ','T')) / 1000);
    return at > 0 && at <= 253402300799 ? at : 0;
  }
  function prepare(state, source, t = english, now = Math.floor(Date.now() / 1000)) {
    const [headers, ...rows] = parse(source, t);
    if (!rows.length) throw Error(t('Paste the header and at least one issue.', 'Вставьте заголовок и хотя бы одну задачу.'));
    const columns = new Map();
    headers.forEach((title, i) => {
      const name = normalize(title);
      const key = aliases.get(name) || name;
      if (!name || /[\r\n\t]/.test(title) || size(title) > 128 || columns.has(key))
        throw Error(t('Use short, distinct column names.', 'Укажите короткие неповторяющиеся названия столбцов.'));
      columns.set(key, i);
    });
    if (!columns.has('title')) throw Error(t('The Title column is required.', 'Нужен столбец Title.'));
    const next = {...state, tasks:state.tasks.slice(), labels:state.labels.slice()};
    const seen = new Set();
    for (const task of state.tasks) {
      const match = /^Linear ID: ([^\n\r]+)/.exec(task.description);
      if (match) seen.add(match[1].trim().toLowerCase());
    }
    const byName = new Map(next.labels.map(l => [l.name.trim().toLowerCase(),l.id]));
    let nextLabel = 1 + Math.max(0,...byName.values());
    let addedBytes = 0;
    const warnings = {duplicates:0,unkeyed:0,status:0,priority:0,dates:0,estimate:0,labels:0};
    const preview = [];
    let archived = 0;
    for (const [index, row] of rows.entries()) {
      const get = key => row[columns.get(key)]?.trim() || '';
      const fail = reason => {throw Error(t('Record ','Запись ') + (index + 2) + ' · ' + reason);};
      const id = get('id');
      if (/[\r\n\t]/.test(id) || size(id) > 255) fail(t('Invalid issue ID.', 'Некорректный ID задачи.'));
      if (!id) warnings.unkeyed++;
      else if (seen.has(id.toLowerCase())) {warnings.duplicates++; continue;}
      else seen.add(id.toLowerCase());
      if (next.tasks.length >= 10000 || !Number.isSafeInteger(next.nextId + 1))
        fail(t('The board cannot hold any more tasks.', 'Достигнут лимит задач на доске.'));
      const title = get('title');
      if (!title || /[\t\r\n]/.test(title) || size(title) > 512)
        fail(t('Enter a single-line title up to 512 bytes.', 'Нужно название в одну строку длиной до 512 байт.'));
      const notes = [];
      if (id) notes.push('Linear ID: ' + id);
      const description = row[columns.get('description')];
      if (description?.trim()) notes.push(description);
      const mapped = new Set(['id','title','description','labels','status','priority','estimate','due date']);
      const status = statusMap.get(normalize(get('status')));
      if (get('status') && !status) {warnings.status++; mapped.delete('status');}
      const priority = priorityMap.get(normalize(get('priority')));
      if (get('priority') && priority == null) {warnings.priority++; mapped.delete('priority');}
      const due = get('due date');
      const isDate = validDay(due);
      if (due && !isDate) {warnings.dates++; mapped.delete('due date');}
      const points = get('estimate');
      const estimate = /^\d{1,3}(?:\.0+)?$/.test(points) && Number(points) <= 100 ? Number(points) : 0;
      if (points && !estimate && !/^0(?:\.0+)?$/.test(points)) {warnings.estimate++; mapped.delete('estimate');}

      const labels = new Set();
      const names = get('labels').split(/[,;]/,65);
      for (const raw of names) {
        const name = raw.trim();
        if (!name) continue;
        const key = name.toLowerCase();
        if (!byName.has(key)) {
          if (next.labels.length >= 256 || !Number.isSafeInteger(nextLabel) ||
              /[\t\r\n]/.test(name) || size(name) > 96 || labels.size >= 64) {
            mapped.delete('labels');
            break;
          }
          byName.set(key,nextLabel);
          next.labels.push({id:nextLabel++,name,color:palette[next.labels.length % palette.length]});
        }
        if (labels.size === 64) break;
        labels.add(byName.get(key));
      }
      if (names.length > 64) mapped.delete('labels');
      if (!mapped.has('labels')) warnings.labels++;
      // Unknown columns (including branch names, links and paths) stay text.
      const extra = [];
      for (const [key, i] of columns) {
        if (!mapped.has(key) && row[i].trim()) extra.push(headers[i] + ': ' + row[i]);
      }
      if (extra.length) notes.push(extra.join('\n'));
      const body = notes.join('\n\n');
      if (size(body) > 65536) fail(t('Description with metadata exceeds 64 KiB.', 'Описание с метаданными превышает 64 КиБ.'));
      const done = status === 'done' ? timestamp(get('completed')) : 0;
      const updatedAt = timestamp(get('updated'));
      const created = timestamp(get('created')) || done || updatedAt || now;
      const updated = Math.max(created, done, updatedAt || now);
      const task = {
        id:next.nextId++, title, description:body, status:status || 'todo', priority:priority ?? 0,
        due:isDate ? due : '', sprint:0, labels:[...labels], estimate, favorite:false,
        archived:!!timestamp(get('archived')) || /^(true|yes|1)$/i.test(get('archived')),
        created, updated, completed:status === 'done' ? (done >= created ? done : updated) : 0,
        comments:[], steps:[], files:[], branch:'', commits:[], blockedBy:[], related:[],
      };
      if (task.archived) archived++;
      if (preview.length < 5) preview.push({id,title,status:task.status});
      addedBytes += size(JSON.stringify(task));
      if (addedBytes > limit) fail(t('The import exceeds 8 MiB.', 'Объём импорта превышает 8 МиБ.'));
      next.tasks.push(task);
    }
    checkSize(JSON.stringify(next), t);
    return {next, added:next.tasks.length - state.tasks.length, labels:next.labels.length - state.labels.length,
      archived, warnings, preview};
  }

  function show(api) {
    const {t} = api;
    const box = document.createElement('dialog');
    box.className = 'sheet mission-linear';
    const title = t('Import from Linear','Импорт из Linear');
    box.setAttribute('aria-label',title);
    // Only static markup and local strings. The preview uses textContent.
    box.innerHTML = '<form><header><h2>'+title+'</h2><button type="button" aria-label="'+t('Close','Закрыть')+'">×</button></header>'+
      '<section><p>'+t('Paste CSV or tab-separated issues with a Title column. IDs prevent duplicate imports.',
        'Вставьте CSV или таблицу с разделителями-табуляциями и столбцом Title. Повторы определяются по ID.')+'</p>'+
      '<label class="field"><span>'+t('Linear export','Экспорт Linear')+'</span>'+
      '<textarea name="csv" class="json" rows="7" spellcheck="false" placeholder="ID,Title,Status,Priority"></textarea></label>'+
      '<section data-linear="summary" aria-live="polite" hidden></section></section>'+
      '<p role="alert" hidden></p><footer class="sheet-actions"><button type="button" data-linear="cancel">'+t('Cancel','Отмена')+'</button>'+
      '<button type="button" class="primary" data-linear="preview">'+t('Preview','Предпросмотр')+'</button>'+
      '<button type="submit" class="primary" data-linear="import" hidden>'+t('Import','Импортировать')+'</button></footer></form>';
    const form = box.querySelector('form'), input = form.querySelector('textarea');
    const summary = box.querySelector('[data-linear=summary]'), error = box.querySelector('[role=alert]');
    const preview = box.querySelector('[data-linear=preview]'), save = box.querySelector('[data-linear=import]');
    let staged, base;
    function reset() {
      staged = base = null;
      error.hidden = summary.hidden = save.hidden = true;
      summary.replaceChildren();
      preview.hidden = false;
      preview.disabled = !input.value.trim();
    }
    function fail(text) {
      error.textContent = text;
      error.hidden = false;
    }
    function line(tag, text) {
      const node = document.createElement(tag);
      node.textContent = text;
      summary.append(node);
    }
    preview.onclick = () => {
      reset();
      base = api.state;
      try { staged = prepare(base,input.value,t); }
      catch (e) {fail(e.message);return;}
      const {added, labels, archived, warnings} = staged;
      line('h3',t('New tasks','Новые задачи')+' · '+added+'  /  '+t('New labels','Новые метки')+' · '+labels);
      if (added) line('p',t('Backlog','Бэклог')+' · '+(added-archived)+'  /  '+t('Archived','В архиве')+' · '+archived);
      const notes = [
        [warnings.duplicates,t('Duplicate IDs skipped','Пропущено повторов ID')],
        [warnings.unkeyed,t('No ID, may duplicate on reimport','Без ID, при повторном импорте возможны дубли')],
        [warnings.status,t('Unknown status set to To do','Неизвестный статус заменён на «К выполнению»')],
        [warnings.priority,t('Unknown priority cleared','Неизвестный приоритет сброшен')],
        [warnings.dates,t('Invalid due dates kept as text','Неверные сроки сохранены как текст')],
        [warnings.estimate,t('Unsupported estimates kept as text','Неподдерживаемые оценки сохранены как текст')],
        [warnings.labels,t('Label lists over the limits kept as text','Списки меток сверх лимита сохранены как текст')],
      ];
      for (const [count,note] of notes) if (count) line('p', note+' · '+count);
      if (added) {
        const names = {todo:t('To do','К выполнению'),doing:t('In progress','В работе'),review:t('In review','На проверке'),
          done:t('Done','Готово'),canceled:t('Canceled','Отменено')};
        for (const task of staged.preview)
          line('p', [task.id,task.title,names[task.status]].filter(Boolean).join(' · '));
        if (added > staged.preview.length) line('p', t('More tasks','Ещё задач')+' · '+(added-staged.preview.length));
        line('p',t('IDs and extra fields stay in descriptions. Existing tasks stay unchanged.',
          'ID и дополнительные поля сохранятся в описаниях. Текущие задачи останутся без изменений.'));
      }
      summary.hidden = false;
      preview.hidden = !!added;
      save.hidden = !added;
      summary.scrollIntoView({block:'nearest'});
    };
    form.onsubmit = async event => {
      event.preventDefault();
      if (!staged?.added || form.inert || save.hidden) return;
      form.inert = true;
      error.hidden = true;
      try {
        const {added,next} = staged;
        if (!await api.confirm(t('Add tasks to this board?','Добавить задачи на эту доску?')+' · '+added)) return;
        if (api.state !== base) {
          reset();
          return fail(t('The board changed. Preview again.', 'Доска изменилась. Повторите предпросмотр.'));
        }
        if (!await api.restore(JSON.stringify(next))) return fail(api.error());
        box.close();
        api.notify(t('Tasks imported','Импортировано задач')+' · '+added);
      } catch {fail(t('Could not import tasks.', 'Не удалось импортировать задачи.'));}
      finally {form.inert = false;}
    };
    input.oninput = reset;
    box.querySelector('header button').onclick = box.querySelector('[data-linear=cancel]').onclick = () => box.close();
    box.oncancel = event => {if (form.inert) event.preventDefault();};
    box.onclose = () => box.remove();
    reset();
    document.body.append(box);
    box.showModal();
    input.focus();
    return box;
  }
  return {show, parse, prepare};
})();
if (typeof module === 'object') module.exports = globalThis.MissionLinear;
