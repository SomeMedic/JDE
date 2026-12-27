/* Hubble: one collection page at a time. Never use a projected row for a write. */
(function (global) {
  'use strict';

  const own = (obj, key) => Object.prototype.hasOwnProperty.call(obj, key);
  const object = value => value !== null && typeof value === 'object' && !Array.isArray(value);
  const pretty = value => JSON.stringify(value, null, 2);
  const short = (text, max = 140) => text.length > max ? text.slice(0, max - 1) + '…' : text;
  const maxColumns = 40;
  const types = new Map([
    ['$numberInt', 'Int32'], ['$numberLong', 'Int64'], ['$numberDouble', 'Double'],
    ['$numberDecimal', 'Decimal128'], ['$oid', 'ObjectId'], ['$date', 'Date'],
    ['$binary', 'Binary'], ['$timestamp', 'Timestamp'], ['$regularExpression', 'RegExp'],
    ['$minKey', 'MinKey'], ['$maxKey', 'MaxKey'], ['$symbol', 'Symbol'],
    ['$code', 'Code'], ['$undefined', 'Undefined'], ['$dbPointer', 'DBPointer']
  ]);

  function bsonType(value) {
    if (value === undefined) return 'Missing';
    if (value === null) return 'Null';
    if (Array.isArray(value)) return 'Array';
    if (object(value)) {
      const keys = Object.keys(value);
      if (keys.length === 1 && types.has(keys[0])) return types.get(keys[0]);
      return 'Object';
    }
    return {boolean: 'Boolean', string: 'String', number: 'Number'}[typeof value];
  }

  // Keep 64-bit quantities as strings. Convert a date to local time only for display.
  function display(value, locale, compact = false) {
    const type = bsonType(value);
    switch (type) {
      case 'Object': return compact ? '{' + Object.keys(value).length + '}' : JSON.stringify(value);
      case 'Array': return compact ? '[' + value.length + ']' : JSON.stringify(value);
      case 'String': case 'Number': case 'Boolean': case 'Null': return String(value);
      case 'Missing': return '—';
      case 'ObjectId': return String(value.$oid);
      case 'Date': {
        const raw = value.$date?.$numberLong;
        const date = new Date(raw == null ? value.$date : Number(raw));
        if (!Number.isFinite(date.getTime())) return JSON.stringify(value);
        return compact ? date.toLocaleString(locale, {dateStyle:'short', timeStyle:'short'}) : date.toISOString();
      }
      case 'Int32': case 'Int64': case 'Double': case 'Decimal128': return String(Object.values(value)[0]);
      default: return JSON.stringify(value);
    }
  }

  function columnNames(rows) {
    const names = new Set();
    for (const row of rows) for (const key of Object.keys(row)) names.add(key);
    // Keep the identifier and nested fields accessible, after short scalars.
    const rank = key => {
      if (key === '_id') return 2;
      const row = rows.find(item => own(item, key));
      return ['Object','Array','Binary'].includes(bsonType(row[key])) ? 1 : 0;
    };
    return [...names].map(key => [key, rank(key)]).sort((a,b) => a[1] - b[1]).map(pair => pair[0]);
  }

  function csv(rows, fields) {
    const cell = value => {
      const text = value === undefined ? '' : display(value, 'en');
      const guarded = typeof value === 'string' && /^[\s\u0000-\u001f]*[=+\-@＝＋－＠]|^[\t\r\n]/u.test(text)
        ? "'" + text : text;
      return '"' + guarded.replace(/"/g,'""') + '"';
    };
    return [fields.map(cell).join(','), ...rows.map(row =>
      fields.map(f => cell(own(row,f) ? row[f] : undefined)).join(','))].join('\r\n');
  }

  function checkSort(sort, index = false, unique = false) {
    return object(sort) && (!index || Object.keys(sort).length > 0) &&
      Object.entries(sort).every(([key, dir]) => key.trim() && !key.startsWith('$') && !key.includes('\0') &&
        (dir === 1 || dir === -1 || (index && !unique && ['text','hashed','2dsphere'].includes(dir))));
  }

  function pageRange(page, limit, total) {
    const last = Math.max(0, Math.ceil(total / limit) - 1);
    const index = Math.max(0, Math.min(last, page));
    const first = Math.max(0, Math.min(index - 1, last - 2));
    return {
      index, last, start: total ? index * limit + 1 : 0, end: Math.min(total, (index + 1) * limit),
      buttons: [...new Set([0,first,first+1,first+2,last])].filter(i => i <= last)
    };
  }

  function fresh() {
    return {
      filter: '{}', draft: '{}', sort: {}, recent: [], page: 0, limit: 16,
      data: null, fields: null, layout: 'table', inspector: null, json: false, selected: 0
    };
  }

  let state = fresh();

  function node(tag, cls, ...children) {
    const el = document.createElement(tag);
    if (cls) el.className = cls;
    for (const child of children) if (child != null) el.append(child);
    return el;
  }

  function mount(root, api) {
    const s = state;
    const { t, icon } = api;
    const { mode, collection, config, views, database } = api.state;
    const canWrite = config?.readOnly === false && !views?.includes(collection);
    const locale = t('en-US', 'ru-RU');
    const fmt = n => Number(n).toLocaleString(locale);
    const active = () => s === state && root.isConnected && api.state.mode === mode &&
      api.state.collection === collection && api.state.database === database && pane.parentNode === root;
    const pane = node('div', 'nd-pane');
    // On a narrow editor the inspector floats over the list. Open it on selection.
    const inspectorOpen = () => s.inspector ?? root.clientWidth > 930;
    const wrap = (...items) => node('div','nd-row',...items);
    const fill = () => node('span','nd-spacer');
    const note = text => node('p','nd-note',text);
    const attr = (el, text) => { el.title = text; el.setAttribute('aria-label', text); return el; };
    const close = () => api.close();
    const cancel = () => btn(t('Cancel','Отмена'), '', close);
    const report = err => { if (active()) api.error(err); };
    const actions = (...items) => node('div','nd-actions',...items);
    const fail = message => { throw new Error(message); };
    let pending = false;
    let field, body, grid, details, columns;

    function btn(label, glyph, click, cls = '', onlyIcon = false) {
      const el = node('button', 'nd-button ' + cls, glyph ? icon(glyph) : null,
        onlyIcon ? null : node('span', '', label));
      el.type = 'button';
      if (onlyIcon) { el.classList.add('nd-square'); attr(el,label); }
      el.addEventListener('click', event => {
        if (!active()) return;
        try { Promise.resolve(click(event)).catch(report); } catch (error) { report(error); }
      });
      return el;
    }
    const tool = (label,glyph,click) => btn(label,glyph,click,'',true);
    function segment(items,key,change) {
      const bar = node('div','nd-segment');
      for (const [id,label,glyph] of items) {
        const button = btn(label,glyph,() => change(id));
        attr(button,label);
        button.setAttribute('aria-pressed',String(id === key));
        bar.append(button);
      }
      return bar;
    }
    function menu(title,buttons) {
      const content = node('div','nd-menu');
      for (const [label,glyph,action,style] of buttons) {
        content.append(btn(label,glyph,() => { close(); return action(); },style || ''));
      }
      api.modal(title,content,actions(cancel()));
    }
    function empty(symbol,title,text,action) {
      const msg = node('div','nd-empty',icon(symbol,32),node('h3','',title),note(text),action);
      msg.setAttribute('role','status');
      return msg;
    }
    function objectText(text) {
      const obj = global.NexusParser.value(text.trim() || '{}');
      if (!object(obj)) fail('invalid_query');
      return obj;
    }
    function editable(label,value) {
      const edit = node('textarea','nd-editor');
      edit.spellcheck = false;
      edit.value = value;
      return attr(edit,label);
    }

    async function read(op, args, draw) {
      if (pending || !active()) return;
      pending = true;
      const target = op === 'find' ? body : pane;
      target.setAttribute('aria-busy','true');
      target.inert = true;
      if (!target.childElementCount) target.append(empty('database', t('Loading…','Загрузка…'), collection));
      try {
        const result = await api.rpc(op,args);
        if (active()) draw(result);
      } catch (error) {
        if (!active()) return;
        const retry = wrap(btn(t('Try again','Повторить'),'refresh',() => read(op,args,draw)));
        if (op === 'find' && args.limit > 1 && error.message === 'limit_exceeded') {
          retry.append(btn(t('Load one at a time','По одному документу'),'list-flat',() =>
            fetchPage(args.skip,{filter:JSON.stringify(args.filter),sort:args.sort,limit:1})));
        }
        target.replaceChildren(empty('warning', t('Could not load data','Не удалось получить данные'),
          api.message(error), retry));
      } finally {
        pending = false;
        target.inert = false;
        target.removeAttribute('aria-busy');
      }
    }

    function fetchPage(index = s.page, options = {}) {
      if (pending || !active()) return;
      const filter = options.filter ?? s.filter;
      const sort = options.sort ?? s.sort;
      const limit = options.limit ?? s.limit;
      const args = {filter:objectText(filter),sort,skip:index*limit,limit};
      return read('find', args, result => {
        const page = pageRange(index,limit,result.total).index;
        if (index > 0 && !result.rows.length) {
          // A delete can invalidate the last page. Never walk every skipped page.
          queueMicrotask(() => { if (active()) fetchPage(page < index ? page : 0, options); });
          return;
        }
        if (options.filter != null) {
          s.draft = field.value = filter;
          if (filter !== '{}' && filter.length < 4096) {
            s.recent = [filter,...s.recent.filter(item => item !== filter)].slice(0,12);
          }
        }
        if (options.reset) s.fields = null;
        Object.assign(s,{page:index,filter,sort,limit,data:result,selected:0});
        showPage();
      });
    }


    function filterBar() {
      field = node('input','nd-filter-value');
      field.type = 'text';
      field.placeholder = t('Filter documents','Фильтр документов');
      attr(field,field.placeholder);
      field.value = s.draft;
      field.spellcheck = false;
      const submit = () => fetchPage(0,{filter:field.value.trim() || '{}'});
      field.addEventListener('input', () => { s.draft = field.value; });
      field.addEventListener('keydown', event => {
        if (event.key === 'Enter' && !event.isComposing) {
          try { submit(); } catch (error) { report(error); }
        }
        if (event.key === 'Escape') field.value = s.draft = s.filter;
      });
      const recentLabel = t('Recent filters','Последние фильтры');
      const recent = () => {
        if (!s.recent.length) return api.notice(t('No recent filters yet','Недавних фильтров пока нет'));
        menu(recentLabel,s.recent.map(item => [short(item), 'filter', () => {
          field.value = s.draft = item;
          field.focus();
        }]));
      };
      const box = node('div','nd-filter',icon('filter',17),field,
        tool(t('Clear input','Очистить поле'),'close',() => {
          field.value = s.draft = ''; field.focus();
        }),node('span','nd-divider'),tool(recentLabel,'history',recent));
      return node('div','nd-search',box,btn(t('Find','Найти'),'search',submit,'primary'),
        btn(t('Reset','Сбросить'),'',() => fetchPage(0,{filter:'{}',sort:{},reset:true})));
    }

    function sortDialog() {
      const title = t('Sort documents','Сортировка документов');
      const editor = editable(title,pretty(s.sort));
      const feedback = note('');
      const apply = () => {
        let sort;
        try { sort = objectText(editor.value); } catch { sort = null; }
        if (!checkSort(sort)) {
          feedback.textContent = t('Use 1 for ascending and -1 for descending.','Для сортировки по возрастанию укажите 1, по убыванию — -1.');
          return;
        }
        close();
        return fetchPage(0,{sort});
      };
      api.modal(title,node('div','nd-form',note(t('Example: { createdAt: -1, total: 1 }','Пример: { createdAt: -1, total: 1 }')),editor,feedback),
        actions(btn(t('Clear','Очистить'),'',() => {editor.value = '{}';}),cancel(),
          btn(t('Apply','Применить'),'check',apply,'primary')));
      editor.focus();
    }

    function fieldsDialog() {
      const chosen = new Set(columns);
      const names = [...new Set([...columns,...columnNames(s.data.rows)])];
      const list = node('div','nd-choices');
      const search = attr(node('input',''),t('Find a field','Найти поле'));
      search.placeholder = search.title;
      const count = note('');
      const update = () => { count.textContent = t('Columns','Столбцы') + ' · ' + chosen.size + ' / ' + maxColumns; };
      const draw = () => {
        list.replaceChildren();
        const q = search.value.toLowerCase();
        const visible = names.filter(key => key.toLowerCase().includes(q));
        let offset = 0;
        function appendBatch() {
          for (const key of visible.slice(offset,offset+80)) {
            const checkbox = node('input','');
            checkbox.type = 'checkbox';
            checkbox.checked = chosen.has(key);
            checkbox.addEventListener('change',() => {
              if (checkbox.checked && chosen.size >= maxColumns) {
                checkbox.checked = false;
                api.notice(t('Choose up to 40 columns','Можно выбрать до 40 столбцов'));
                return;
              }
              if (checkbox.checked) chosen.add(key);
              else chosen.delete(key);
              update();
            });
            list.append(node('label','nd-check',checkbox,node('code','',key)));
          }
          offset += 80;
          if (offset < visible.length) list.append(btn(t('Show more','Показать ещё'),'chevron-down',ev => {
            ev.currentTarget.remove(); appendBatch();
          }));
          if (!visible.length) list.append(note(t('No matching fields','Нет подходящих полей')));
        }
        appendBatch();
        update();
      };
      search.addEventListener('input',draw);
      draw();
      api.modal(t('Visible fields','Видимые поля'),node('div','nd-form',search,list,count),actions(
        btn(t('Default','По умолчанию'),'',() => { s.fields = null; close(); showPage(); }),
        cancel(),btn(t('Apply','Применить'),'check',() => {
          if (!chosen.size) return api.notice(t('Select at least one field','Выберите хотя бы одно поле'));
          s.fields = [...chosen];
          close();
          showPage();
        },'primary')));
    }

    function download() {
      const name = collection.replace(/[\\/:?*"<>|]/g,'_').slice(0,70) + '-' + (s.page+1);
      const {rows} = s.data;
      menu(t('Export current page','Экспорт текущей страницы'),[
        [t('Extended JSON · all fields','Extended JSON · все поля'),'code',
          () => api.export(name+'.json',JSON.stringify(rows))],
        [t('CSV · visible columns','CSV · видимые столбцы'),'table',
          () => api.export(name+'.csv',csv(rows,columns))]
      ]);
    }

    function pageTools() {
      const controls = segment([
        ['table', t('Table','Таблица'),'table'],['tree',t('Tree','Дерево'),'list-tree'],['json','JSON','code']
      ],s.layout,layout => { s.layout = layout; showPage(); });
      const sorting = btn(t('Sort','Сортировка'),'sort-precedence',sortDialog,
        Object.keys(s.sort).length ? 'nd-lit' : '');
      const fields = btn(t('Fields','Поля'),'settings',fieldsDialog,s.fields ? 'nd-lit' : '');
      for (const cmd of [sorting,fields]) {
        attr(cmd,cmd.textContent);
        cmd.append(icon('chevron-down',12));
        cmd.classList.add('nd-responsive');
      }
      const more = () => menu(t('Documents','Документы'),[
        [t('Reload page','Обновить страницу'),'refresh',() => fetchPage()],
        [inspectorOpen() ? t('Hide inspector','Скрыть инспектор') : t('Show inspector','Показать инспектор'),
          'bracket-dot',() => { s.inspector = !inspectorOpen(); inspector(); }],
        [t('Copy filter','Скопировать фильтр'),'copy',() => api.copy(s.filter)]
      ]);
      return node('div','nd-tools',controls,fill(),sorting,fields,node('span','nd-divider'),
        canWrite ? tool(t('Insert document','Добавить документ'),'add',() => editDocument()) : null,
        tool(t('Export current page','Экспорт текущей страницы'),'cloud-download',download),
        tool(t('More actions','Другие действия'),'ellipsis',more));
    }

    function pagination() {
      // The collection can change between the server count and the actual page read.
      const {more,rows} = s.data;
      const seen = s.page*s.limit+rows.length;
      const total = more ? Math.max(s.data.total,seen+1) : seen;
      const range = pageRange(s.page,s.limit,total);
      const size = attr(node('select','nd-size'),t('Page size','Размер страницы'));
      for (const amount of [1,5,10,16,25,50,100]) {
        const opt = node('option','',t(amount + ' per page','По ' + amount));
        opt.value = String(amount);
        opt.selected = amount === s.limit;
        size.append(opt);
      }
      size.addEventListener('change',() => fetchPage(0,{limit:Number(size.value)}));
      const skip = dir => {
        const button = tool(dir<0?t('Previous page','Предыдущая страница'):t('Next page','Следующая страница'),
          dir<0?'chevron-left':'chevron-right',() => fetchPage(s.page+dir));
        button.disabled = dir < 0 ? !s.page : !more;
        return button;
      };
      const area = node('div','nd-pager',
        node('span','nd-page-text',node('b','',fmt(range.start)+'–'+fmt(range.end)),t(' of ',' из '),fmt(total)),
        node('span','nd-divider'),size,fill(),skip(-1));
      let prev = -1;
      for (const i of range.buttons) {
        if (i - prev > 1) area.append(node('span','nd-ellipsis','…'));
        const control = btn(String(i+1),'',() => fetchPage(i),'nd-page');
        if (i === s.page) control.setAttribute('aria-current','page');
        area.append(control);
        prev = i;
      }
      area.append(skip(1));
      return area;
    }

    function select(row, focus = false) {
      if (row < 0 || row >= s.data.rows.length) return;
      const last = grid.querySelector('[data-index="'+s.selected+'"]');
      const next = grid.querySelector('[data-index="'+row+'"]');
      if (last) { last.setAttribute('aria-selected','false'); last.tabIndex = -1; }
      s.selected = row;
      s.inspector = true;
      if (next) {
        next.setAttribute('aria-selected','true');
        next.tabIndex = 0;
        if (focus) next.focus({preventScroll:true});
        const rect = next.getBoundingClientRect();
        const viewport = grid.getBoundingClientRect();
        const header = grid.querySelector('thead')?.offsetHeight || 0;
        if (rect.top < viewport.top + header) grid.scrollTop += rect.top - viewport.top - header;
        else if (rect.bottom > viewport.bottom) grid.scrollTop += rect.bottom - viewport.bottom;
      }
      inspector();
    }
    function selectable(el,index) {
      el.dataset.index = String(index);
      el.tabIndex = index === s.selected ? 0 : -1;
      el.setAttribute('aria-selected',String(index === s.selected));
      el.addEventListener('click',() => select(index));
      el.addEventListener('keydown',e => {
        if (e.target !== el || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
        const to = {ArrowDown:index+1,ArrowUp:index-1,Home:0,End:s.data.rows.length-1,Enter:index,' ':index};
        if (own(to,e.key)) {
          e.preventDefault();
          select(to[e.key],true);
        }
      });
      return el;
    }


    function table() {
      const row = node('tr','',node('th','','#'));
      for (const key of columns) {
        const sorted = own(s.sort,key) && s.sort[key];
        const control = btn(key, '', () => {
          if (!key || key.startsWith('$')) return api.notice(t('Use the sort editor for this field.','Настройте это поле через редактор сортировки.'));
          return fetchPage(0,{sort:sorted === -1 ? {} : {[key]:sorted === 1 ? -1 : 1}});
        },'nd-col');
        control.title = key;
        if (sorted) control.append(icon(sorted === 1?'arrow-up':'arrow-down',13));
        const cell = node('th','',control);
        if (sorted) cell.setAttribute('aria-sort',sorted === 1?'ascending':'descending');
        row.append(cell);
      }
      const list = node('tbody','');
      for (const [i,record] of s.data.rows.entries()) {
        const tr = selectable(node('tr','',node('td','nd-number',String(s.page*s.limit+i+1))),i);
        for (const key of columns) {
          const value = own(record,key) ? record[key] : undefined;
          const type = bsonType(value);
          const text = display(value,locale,true);
          const td = node('td','nd-value');
          td.dataset.bson = type;
          if (key === 'status' && typeof value === 'string') {
            const colors = new Map([
              ['paid','mint'],['active','mint'],['shipped','blue'],['pending','amber'],
              ['failed','red'],['canceled','red'],['cancelled','red']
            ]);
            td.classList.add('nd-status', 'nd-'+(colors.get(value) || 'neutral'));
            td.append(node('span','nd-status-dot'));
          }
          td.append(short(text));
          td.title = type + (type === 'Missing' ? '' : ' · '+short(text,240));
          tr.append(td);
        }
        list.append(tr);
      }
      const result = node('table','nd-table',node('thead','',row),list);
      result.setAttribute('aria-label',collection);
      return result;
    }

    const glyphs = {
      ObjectId: 'key', Date: 'calendar', Boolean: 'symbol-boolean',
      Array: 'symbol-array', Object: 'symbol-namespace', String: 'symbol-string',
      Int32: 'symbol-numeric', Int64: 'symbol-numeric', Double: 'symbol-numeric',
      Decimal128: 'symbol-numeric', Number: 'symbol-numeric'
    };
    function tree(record,depth = 0) {
      const list = node('div','nd-branches');
      const keys = Object.keys(record);
      let offset = 0;
      function batch() {
        for (const key of keys.slice(offset,offset+40)) {
          const value = record[key];
          const type = bsonType(value);
          const symbol = node('span','nd-type',icon(glyphs[type] || 'symbol-misc',15));
          symbol.title = type;
          const branch = type === 'Array' || type === 'Object';
          const summary = branch ? display(value,locale,true) :
            type === 'String' ? JSON.stringify(value) : display(value,locale,false);
          const title = node('span','nd-member',symbol,node('span','nd-key',key+':'),
            node('span','nd-content',summary));
          title.dataset.bson = type;
          if (branch) {
            const head = node('summary','',icon('chevron-right',13),title);
            const child = node('details','nd-object',head);
            let loaded = false;
            const reveal = () => {
              if (child.open && !loaded) {
                child.append(tree(value,depth+1));
                loaded = true;
              }
            };
            child.addEventListener('toggle',reveal);
            if (depth < 2 && keys.length <= 18 && Object.keys(value).length <= 6) {
              child.open = true;
              reveal();
            }
            list.append(child);
          } else {
            list.append(node('div','nd-leaf',title));
          }
        }
        offset += 40;
        if (offset < keys.length) {
          list.append(btn(t('Show more','Показать ещё'),'chevron-down',ev => {
            ev.currentTarget.remove();
            batch();
          }));
        }
      }
      batch();
      return list;
    }

    function documentTitle(row, i) {
      if (own(row,'orderNo')) return '#' + short(display(row.orderNo,locale,true),32);
      if (own(row,'_id')) {
        const id = display(row._id,locale,true);
        return id.length > 16 ? '…' + id.slice(-12) : id;
      }
      return '#' + (i+1+s.page*s.limit);
    }
    function jsonView(text) {
      const pre = node('pre','nd-json');
      // Avoid creating thousands of token spans for a large BSON document.
      if (text.length > 24000) return node('pre','nd-json',text);
      let end = 0, tokens = 0;
      for (const match of text.matchAll(/"(?:[^"\\]|\\.)*"|true|false|null|-?\d+(?:\.\d+)?(?:e[+\-]?\d+)?/gi)) {
        if (++tokens > 900) return node('pre','nd-json',text);
        const value = match[0];
        pre.append(text.slice(end,match.index));
        end = match.index + value.length;
        const cls = value[0] !== '"' ? 'nd-literal' : text[end] === ':' ? 'nd-field' : 'nd-string';
        pre.append(node('span',cls,value));
      }
      pre.append(text.slice(end));
      return pre;
    }

    function alternate() {
      const listing = node('div','nd-doclist');
      for (const [i,record] of s.data.rows.entries()) {
        const row = selectable(node('article','nd-doc'),i);
        const title = documentTitle(record,i);
        row.setAttribute('aria-label',title);
        const head = node('summary','',icon('chevron-right',14),title);
        const box = node('details','nd-fold',head);
        box.addEventListener('toggle',() => {
          if (box.open && box.childElementCount === 1) {
            box.append(s.layout === 'json' ? jsonView(pretty(record)) : tree(record));
          }
        });
        row.append(box);
        listing.append(row);
        if (i === s.selected) box.open = true;
      }
      return listing;
    }

    function inspector() {
      const row = s.data.rows[s.selected];
      if (!row || !inspectorOpen()) {
        details.hidden = true;
        details.replaceChildren();
        return;
      }
      const title = t('Document ','Документ ') + documentTitle(row,s.selected);
      const json = pretty(row);
      const copy = () => api.copy(json);
      const remove = () => { s.inspector = false; inspector(); };
      const hasId = own(row,'_id');
      const actions = [
        [t('Show JSON','Показать JSON'),'code',() => { s.json = true; inspector(); }],
        [t('Export document','Экспорт документа'),'cloud-download',() => api.export('document.json',JSON.stringify(row))]
      ];
      if (canWrite) {
        if (hasId) actions.push([t('Edit document','Изменить документ'),'edit',() => editDocument(row)]);
        actions.push([t('Duplicate document','Создать копию'),'copy',() => {
          const copy = {...row};
          delete copy._id;
          editDocument(null,pretty(copy));
        }]);
        if (hasId) actions.push([t('Delete document','Удалить документ'),'trash',() => review('delete',{before:row}),'danger']);
      }
      const heading = attr(node('h2','nd-title',title),title);
      const head = node('div','nd-right-head',icon('bracket-dot',19),heading,fill(),
        canWrite && hasId ? tool(t('Edit document','Изменить документ'),'edit',() => editDocument(row)) : null,
        tool(t('Copy JSON','Скопировать JSON'),'copy',copy),
        tool(t('Document actions','Действия с документом'),'ellipsis',() => menu(title,actions)),
        tool(t('Close inspector','Закрыть инспектор'),'close',remove));
      const count = Object.keys(row).length;
      const size = new TextEncoder().encode(JSON.stringify(row)).length;
      const meta = node('div','nd-meta',segment([['fields',t('Fields','Поля')],['json','JSON']],s.json?'json':'fields',
        tab => { s.json = tab === 'json'; inspector(); }),fill(),
        node('span','',t('Fields','Поля')+' · '+count+'  ·  '+fmt(size)+t(' B',' Б')));
      const prev = tool(t('Previous document','Предыдущий документ'),'chevron-up',() => select(s.selected-1));
      const next = tool(t('Next document','Следующий документ'),'chevron-down',() => select(s.selected+1));
      prev.disabled = !s.selected;
      next.disabled = s.selected+1 >= s.data.rows.length;
      const foot = node('div','nd-right-footer',prev,next,node('span','',String(s.selected+1)+t(' of ',' из ')+s.data.rows.length),
        fill(),btn(t('Copy JSON','Скопировать JSON'),'copy',copy,'nd-copy'));
      details.hidden = false;
      details.replaceChildren(head,meta,
        node('div','nd-inspect-content',s.json ? jsonView(json) : tree(row)),foot);
    }

    function showPage() {
      const {rows} = s.data;
      if (!rows.length) {
        body.replaceChildren(empty('bracket-dot',t('No matching documents','Документы не найдены'),
          t('Change your filter or reload this collection.','Измените фильтр или обновите коллекцию.'),
          wrap(btn(t('Refresh','Обновить'),'refresh',() => fetchPage(0)),
            canWrite ? btn(t('Insert document','Добавить документ'),'add',() => editDocument(),'primary') : null)));
        return;
      }
      columns = s.fields || columnNames(rows).slice(0,maxColumns);
      grid = node('div','nd-grid',s.layout === 'table' ? table() : alternate());
      details = node('div','nd-inspector');
      body.replaceChildren(node('div','nd-main',pageTools(),grid,pagination()), details);
      inspector();
    }

    async function review(op,args,restore) {
      if (!canWrite || !active()) return;
      if (pending) throw new Error('session_busy');
      let saved;
      try {
        saved = await api.review(op,args);
      } catch (error) {
        if (active() && restore && !['write_uncertain','conflict'].includes(error.message)) restore();
        throw error;
      }
      if (saved) s.data = null;
      if (!active()) return;
      if (!saved) { if (restore) restore(); return; }
      if (mode === 'documents') return fetchPage();
      return auxiliary();
    }

    function editDocument(before, text) {
      const op = before ? 'replace' : 'insert';
      const title = before ? t('Edit document','Изменить документ') : t('Insert document','Добавить документ');
      const editor = editable(title,text ?? (before ? pretty(before) : '{\n  \n}'));
      const feedback = note('');
      editor.classList.add('nd-document-input');
      const submit = () => {
        let doc;
        try {
          if (!editor.value.trim()) fail('invalid_document');
          doc = objectText(editor.value);
        } catch {
          feedback.textContent = t('Enter one valid Extended JSON object.','Введите один объект в формате Extended JSON.');
          return;
        }
        if (before && JSON.stringify(doc._id) !== JSON.stringify(before._id)) {
          feedback.textContent = t('Keep the original _id.','Сохраните исходное значение _id.');
          return;
        }
        close();
        return review(op,before ? {before,document:doc} : {document:doc},() => editDocument(before,editor.value));
      };
      api.modal(title,node('div','nd-form',note(t('Use Extended JSON to keep BSON types.','Для сохранения типов BSON используйте Extended JSON.')),editor,feedback),
        actions(cancel(),btn(t('Review changes','Проверить изменения'),'check',submit,'primary')));
      editor.focus();
      if (!before && !text) editor.setSelectionRange(4,4);
    }


    function createIndex(text = '{\n  \n}', unique = false) {
      const title = t('Create index','Создать индекс');
      const editor = editable(t('Index keys','Ключи индекса'),text);
      const box = node('input','');
      box.type = 'checkbox';
      box.checked = unique;
      const feedback = note('');
      const submit = () => {
        let key;
        try { key = objectText(editor.value); } catch { key = null; }
        if (!checkSort(key,true,box.checked)) {
          feedback.textContent = t('Provide keys. Unique indexes accept only 1 and -1.',
            'Укажите ключи. Для уникальных индексов допустимы только 1 и -1.');
          return;
        }
        close();
        return review('create_index',{key,unique:box.checked},() => createIndex(editor.value,box.checked));
      };
      api.modal(title,node('div','nd-form',note(t('Example: { city: 1, total: -1 }','Пример: { city: 1, total: -1 }')),
        editor,note('1, -1, "text", "hashed", "2dsphere"'),
        node('label','nd-check',box,t('Unique index','Уникальный индекс')),feedback),
      actions(cancel(),btn(t('Review changes','Проверить изменения'),'check',submit,'primary')));
      editor.focus();
    }

    function dataTable(title,labels,records,render) {
      const head = node('thead','',node('tr','',...labels.map(label => node('th','',label))));
      const tbody = node('tbody','');
      const result = node('table','nd-info-table',head,tbody);
      result.setAttribute('aria-label',title);
      const listing = node('div','nd-info-grid',result);
      let offset = 0;
      const batch = () => {
        for (const record of records.slice(offset,offset+100)) {
          tbody.append(node('tr','',...render(record).map(v => node('td','',v))));
        }
        offset += 100;
        if (offset < records.length) listing.append(btn(t('Show more','Показать ещё'),'chevron-down',ev => {
          ev.currentTarget.remove(); batch();
        }));
      };
      batch();
      if (!records.length) listing.append(note(t('No entries','Нет данных')));
      return listing;
    }

    function auxiliary() {
      const [title,glyph] = {
        indexes:[t('Indexes','Индексы'),'list-flat'],
        schema:[t('Schema','Схема'),'symbol-structure'],
        stats:[t('Collection statistics','Статистика коллекции'),'pulse']
      }[mode];
      return read(mode,{},result => {
        const bar = node('div','nd-info-head',icon(glyph,20),node('h2','',title),fill(),
          tool(t('Refresh','Обновить'),'refresh',auxiliary),
          tool(t('Export JSON','Экспорт JSON'),'cloud-download',() => api.export(mode+'.json',JSON.stringify(result))));
        if (mode === 'indexes') {
          if (canWrite) bar.append(btn(t('Create index','Создать индекс'),'add',() => createIndex(),'primary'));
          const table = dataTable(title,[t('Name','Название'),t('Keys','Ключи'),t('Unique','Уникальный'),t('Actions','Действия')],
            result.indexes,entry => [
              node('code','',entry.name),node('code','',JSON.stringify(entry.key)),
              entry.unique || entry.name === '_id_' ? t('Yes','Да') : t('No','Нет'),
              wrap(tool(t('Index details','Свойства индекса'),'eye',() =>
                api.modal(entry.name,jsonView(pretty(entry)),actions(btn(t('Close','Закрыть'),'',close)))),
              canWrite && entry.name !== '_id_' ? tool(t('Drop index','Удалить индекс'),'trash',
                () => review('drop_index',{name:entry.name})) : null)
            ]);
          pane.replaceChildren(bar,table);
        } else if (mode === 'schema') {
          const info = t('Documents sampled: ','Документов в выборке: ') + fmt(result.sampled);
          const table = dataTable(title,[t('Field','Поле'),t('Types','Типы'),t('Documents','Документы'),t('Presence','Заполненность')],
            result.fields,entry => {
              const presence = Math.min(1,entry.count / Math.max(1,result.sampled));
              const progress = node('meter','');
              progress.value = presence;
              progress.setAttribute('aria-label',entry.name);
              return [node('code','',entry.name),entry.types.join(', '),fmt(entry.count),
                wrap(progress,presence.toLocaleString(locale,{style:'percent',maximumFractionDigits:1}))];
            });
          pane.replaceChildren(bar,node('div','nd-sample',info),table);
        } else {
          const captions = new Map([
            ['count',t('Documents','Документы')],['size',t('Logical size','Размер данных')],
            ['storageSize',t('Disk space','На диске')],['totalIndexSize',t('Index size','Размер индексов')],
            ['nindexes',t('Indexes','Индексы')],['avgObjSize',t('Average document size','Средний размер документа')],
            ['totalSize',t('Total size','Общий размер')],['ns',t('Namespace','Пространство имён')],
            ['capped',t('Capped collection','Ограниченная коллекция')]
          ]);
          const bytes = new Set(['size','storageSize','totalIndexSize','avgObjSize','totalSize']);
          const table = dataTable(title,[t('Metric','Показатель'),t('Value','Значение')],
            Object.entries(result.stats),([key,raw]) => {
              let value = display(raw,locale);
              if (Number.isFinite(raw)) value = fmt(raw) + (bytes.has(key) ? t(' B',' Б') : '');
              return [captions.get(key) || key,node('code','',value)];
            });
          pane.replaceChildren(bar,table);
        }
      });
    }

    root.replaceChildren(pane);
    if (mode !== 'documents') return auxiliary();
    body = node('div','nd-body');
    pane.append(filterBar(),body);
    if (s.data) showPage();
    else return fetchPage();
  }

  if (typeof module !== 'undefined' && module.exports) {
    module.exports = {bsonType,display,columnNames,csv,checkSort,pageRange};
  } else {
    global.NexusDocuments = {mount,reset:() => { state = fresh(); }};
  }
})(globalThis);
