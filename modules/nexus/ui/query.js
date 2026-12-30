// Hubble query UI. Only structured operations cross the host bridge.
// Data, code and errors go into text nodes, never through an HTML or script parser.
(() => {
  'use strict';
  const MAX_CODE = 32768, MAX_STAGES = 64;
  const bytes = text => new TextEncoder().encode(text).length;
  const pretty = value => JSON.stringify(value, null, 2);
  const object = item => item && typeof item === 'object' && !Array.isArray(item);
  const numericTypes = ['$numberInt', '$numberLong', '$numberDouble', '$numberDecimal'];
  const coll = name => /^[a-zA-Z_][\w]*$/.test(name) && name !== 'getCollection'
    ? 'db.' + name : 'db.getCollection(' + JSON.stringify(name) + ')';

  function formatted(query) {
    const {operation, collection, args} = query;
    const prefix = coll(collection) + '.';
    if (operation === 'aggregate') return prefix + 'aggregate(' + pretty(args.pipeline) + ')';
    if (operation === 'count') return prefix + 'countDocuments(' + pretty(args.filter || {}) + ')';
    if (operation !== 'find') throw new Error('unsupported_query');
    const has = doc => doc && Object.keys(doc).length > 0;
    let code = prefix + 'find(' + pretty(args.filter || {});
    if (has(args.projection)) code += ', ' + pretty(args.projection);
    code += ')';
    if (has(args.sort)) code += '\n  .sort(' + pretty(args.sort) + ')';
    if (args.skip) code += '\n  .skip(' + args.skip + ')';
    if (args.limit) code += '\n  .limit(' + args.limit + ')';
    return code;
  }

  function pageArgs(query, offset, pageSize) {
    const {operation, collection, args} = query;
    if (operation === 'count') return {...args, collection};
    const limit = args.limit ? Math.min(pageSize, args.limit - offset) : pageSize;
    const skip = (args.skip || 0) + offset;
    if (limit < 1 || limit > 100 || skip < 0 || !Number.isSafeInteger(skip)) throw new Error('invalid_query');
    return {...args, collection, skip, limit};
  }

  function nextPage(query, offset, response) {
    if (query.operation === 'count' || !response.rows?.length) return false;
    const next = offset + response.rows.length;
    return !!response.more && (!query.args.limit || next < query.args.limit);
  }

  // Canonical EJSON stays untouched for code, export and copy operations.
  function display(value) {
    if (value === undefined) return '—';
    if (!object(value)) return Array.isArray(value) ? JSON.stringify(value) : String(value);
    const keys = Object.keys(value);
    if (keys.length === 1) {
      const key = keys[0];
      if ([...numericTypes, '$oid'].includes(key) && typeof value[key] === 'string') return value[key];
      if (key === '$date') {
        const source = value[key];
        const date = new Date(object(source) ? Number(source.$numberLong) : source);
        if (!isNaN(date.valueOf())) return date.toISOString();
      }
    }
    return JSON.stringify(value);
  }

  function number(value) {
    if (typeof value === 'number') return Number.isFinite(value) ? value : null;
    if (!object(value)) return null;
    const keys = Object.keys(value);
    if (keys.length !== 1 || !numericTypes.includes(keys[0])) return null;
    const n = Number(value[keys[0]]);
    return Number.isFinite(n) ? n : null;
  }

  function columns(rows) {
    const fields = new Set();
    for (const row of rows) {
      for (const key of Object.keys(row)) fields.add(key);
    }
    return [...fields];
  }

  // Normalize before subtracting so opposite extremes cannot overflow.
  function chartScale(values) {
    const min = Math.min(0, ...values), max = Math.max(0, ...values);
    const largest = Math.max(-min, max) || 1;
    const range = (max / largest) - (min / largest) || 1;
    const position = value => (value / largest - min / largest) / range * 100;
    return {zero: position(0), bars: values.map(n => ({
      left: Math.min(position(0), position(n)), width: Math.abs(position(n) - position(0))
    }))};
  }

  function checkedPipeline(stages) {
    if (!Array.isArray(stages) || stages.length > MAX_STAGES) throw new Error('invalid_query');
    for (const stage of stages) {
      if (!object(stage) || Object.keys(stage).length !== 1) throw new Error('invalid_query');
      const [op] = Object.keys(stage);
      if (!op.startsWith('$') || ['$out', '$merge'].includes(op)) throw new Error('unsupported_query');
    }
    return stages;
  }

  function cappedEntries(entries, max, budget) {
    const result = [];
    let remaining = budget - 2;
    for (const entry of entries) {
      const cost = bytes(JSON.stringify(entry)) + 1;
      if (cost > remaining || result.length >= max) break;
      result.push(entry);
      remaining -= cost;
    }
    return result;
  }

  function emptyState() {
    return {result: null, display: 'both', pane: 'rows', field: '', category: '',
      error: '', running: false, modified: false, generation: 0, scroll: 0};
  }

  function stageRow(stage) {
    const [op] = Object.keys(stage);
    return {op, body: pretty(stage[op]), raw: false};
  }

  function stageValue(row, parse) {
    return row.rows ? formValue(row.op, row.rows, parse) : parse(row.body);
  }

  function pipelineValue(rows, parse) {
    return checkedPipeline(rows.map(row => ({[row.op]: stageValue(row, parse)})));
  }

  const matchOps = ['$eq', '$ne', '$gt', '$gte', '$lt', '$lte', '$in', '$nin', '$exists', '$regex'];
  const groupOps = ['$sum', '$avg', '$min', '$max', '$first', '$last', '$push', '$addToSet'];
  const simpleField = key => key.length && !key.startsWith('$') && !key.includes('\0');

  // Use the form only for structures it can reproduce exactly. All others
  // open in the stage JSON editor so imported expressions survive a round trip.
  function formRows(op, data) {
    if (op === '$limit' || op === '$skip') return Number.isSafeInteger(data) ? [data] : null;
    if (!object(data)) return null;
    if (op === '$sort') {
      return Object.entries(data).every(([key, n]) => simpleField(key) && [1,-1].includes(n))
        ? Object.entries(data) : null;
    }
    if (!['$match', '$group'].includes(op)) return null;
    const rows = [];
    if (op === '$group') {
      if (!Object.hasOwn(data, '_id')) return null;
      rows.push(JSON.stringify(data._id));
    }
    for (const [field, value] of Object.entries(data)) {
      if (op === '$group' && field === '_id') continue;
      if (!simpleField(field)) return null;
      const keys = object(value) ? Object.keys(value) : [];
      if (op === '$group') {
        if (keys.length !== 1 || !groupOps.includes(keys[0])) return null;
        rows.push([field, keys[0], JSON.stringify(value[keys[0]])]);
      } else if (keys.some(key => key.startsWith('$'))) {
        if (keys.length !== 1 || !matchOps.includes(keys[0])) return null;
        rows.push([field, keys[0], JSON.stringify(value[keys[0]])]);
      } else {
        rows.push([field, '=', JSON.stringify(value)]);
      }
    }
    return rows;
  }

  // The form accepts a bare field like city (or $city) in an expression,
  // plain strings in a filter, and JSON for dates, literal values and objects.
  function formAtom(text, parse, expression) {
    const raw = text.trim();
    if (!['true','false','null'].includes(raw) && /^\$?[\p{L}_][\p{L}\p{N}_.-]*$/u.test(raw)) {
      return expression && !raw.startsWith('$') ? '$' + raw : raw;
    }
    return parse(text);
  }

  function formValue(op, rows, parse) {
    if (op === '$limit' || op === '$skip') {
      const n = Number(rows[0]);
      if (!String(rows[0]).trim() || !Number.isSafeInteger(n) || n < (op === '$limit' ? 1 : 0)) throw new Error('invalid_query');
      return n;
    }
    const pairs = [], seen = new Set();
    if (op === '$group') {
      pairs.push(['_id', formAtom(rows[0], parse, true)]);
      seen.add('_id');
    }
    for (const [field, operator, raw] of rows.slice(op === '$group' ? 1 : 0)) {
      if (!simpleField(field) || seen.has(field)) throw new Error('invalid_query');
      seen.add(field);
      if (op === '$sort') {
        if (![1,-1].includes(Number(operator))) throw new Error('invalid_query');
        pairs.push([field, Number(operator)]);
      } else {
        const parsed = formAtom(raw, parse, op === '$group');
        if (operator === '=' && object(parsed) && Object.keys(parsed).some(k => k.startsWith('$'))) {
          throw new Error('invalid_query');
        }
        pairs.push([field, operator === '=' ? parsed : {[operator]: parsed}]);
      }
    }
    if (op === '$sort' && !pairs.length) throw new Error('invalid_query');
    return Object.fromEntries(pairs);
  }

  if (typeof module !== 'undefined' && module.exports && typeof window === 'undefined') {
    module.exports = {formatted, pageArgs, nextPage, display, number, columns, chartScale,
      checkedPipeline, cappedEntries, stageRow, pipelineValue, formRows, formValue};
    return;
  }


  const el = (tag, cls, ...children) => {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    node.append(...children);
    return node;
  };
  const box = (cls, ...children) => el('div', cls, ...children);
  const line = (...children) => box('nq-line', ...children);
  const space = () => box('grow');
  const rule = () => box('nq-rule');
  const caption = (node, txt) => {
    node.title = txt;
    node.setAttribute('aria-label', txt);
    return node;
  };
  const control = (label, value, change) => {
    const input = caption(el('input', 'nq-input'), label);
    input.value = value;
    input.placeholder = label;
    input.spellcheck = false;
    input.autocomplete = 'off';
    input.addEventListener('input', () => change(input.value));
    return input;
  };
  const select = (label, options, value, change) => {
    const node = caption(el('select', 'nq-select'), label);
    for (const option of options) {
      const [id, name] = Array.isArray(option) ? option : [option, option];
      node.append(new Option(name, id));
    }
    node.value = value;
    node.addEventListener('change', () => change(node.value));
    return node;
  };
  const lit = (cls, str) => el('span', cls, String(str));
  const short = (s, n = 140) => s.length > n ? s.slice(0, n) + '…' : s;
  function colorize(text) {
    const fragment = document.createDocumentFragment();
    const parts = /"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|\/\/[^\n]*|\$?[a-zA-Z_][\w$]*|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/g;
    let last = 0;
    for (const token of text.matchAll(parts)) {
      fragment.append(text.slice(last, token.index));
      const word = token[0];
      const cls = word.startsWith('//') ? 'nq-faint' : /^["']/.test(word)
        ? (/^\s*:/.test(text.slice(token.index + word.length, token.index + word.length + 48)) ? 'nq-blue' : 'nq-mint')
        : word.startsWith('$') ? 'nq-purple' : /^-?\d/.test(word) ? 'nq-red'
        : text[token.index + word.length] === '(' ? 'nq-amber' : 'nq-blue';
      fragment.append(lit(cls, word));
      last = token.index + word.length;
    }
    fragment.append(text.slice(last));
    return fragment;
  }

  // Keep only editing state when leaving a collection. Never retain rows,
  // mounted DOM, or callbacks across collections or database sessions.
  const drafts = new Map();
  let state, queued, location;
  function reset(keepDrafts = false) {
    if (!keepDrafts) drafts.clear();
    else if (state && (state.console.modified || state.builder.modified)) {
      const {title, code, cursor, top, left, modified} = state.console;
      const b = state.builder;
      drafts.set(location, {
        console: {title, code, cursor, top, left, modified},
        builder: {title:b.title, modified:b.modified, active:b.active, stages:b.stages}
      });
      if (drafts.size > 16) drafts.delete(drafts.keys().next().value);
    }
    state = null;
    queued = null;
  }

  function mount(root, api) {
    const parser = window.NexusParser;
    const {t, icon} = api, {database, collection, mode} = api.state;
    const builder = mode === 'builder';
    if (!state) {
      location = JSON.stringify([database, collection]);
      const draft = drafts.get(location);
      drafts.delete(location);
      state = {
        console: {...emptyState(), title: '', code: coll(collection) + '.find({})', cursor: 0, top: 0, left: 0, ...draft?.console},
        builder: {...emptyState(), title: '', display: 'json', active: 0,
          stages: [stageRow({$match: {}}), stageRow({$limit: 20})], ...draft?.builder}
      };
    }
    const view = state[mode], initial = queued;
    queued = null;
    const alive = () => root.isConnected && state?.[mode] === view;
    const wrap = box('nq-root' + (builder ? ' nq-build' : ' nq-console'));
    const tools = box('nq-tools'), body = box('nq-body'), output = box('nq-output');
    const pageSize = builder ? 3 : 16;
    const dataLabel = t('Results', 'Результаты');
    const parserError = error => api.message(error);
    function button(label, glyph, act, cls = '', only = false) {
      const node = caption(el('button', 'nq-button ' + cls + (only ? ' nq-icon' : '')), label);
      node.type = 'button';
      if (glyph) node.append(icon(glyph, 16));
      if (!only) node.append(label);
      node.addEventListener('click', event => {
        try {
          Promise.resolve(act(event)).catch(api.error);
        } catch (error) {
          api.error(error);
        }
      });
      return node;
    }
    const symbol = (name, glyph, fn, cls) => button(name, glyph, fn, cls, true);
    const cancelButton = () => button(t('Cancel', 'Отменить'), 'debug-stop', api.cancel, 'danger');
    function popup(title, contents, confirmLabel, action) {
      const footer = line(button(t('Cancel', 'Отмена'), '', api.close));
      if (action) footer.append(button(confirmLabel, '', action, 'primary'));
      api.modal(title, contents, footer);
    }
    function codeText(last = null) {
      if (!builder) return view.code;
      const subset = last === null ? view.stages : view.stages.slice(0, last + 1);
      const pipeline = pipelineValue(subset, parser.value);
      return formatted({operation: 'aggregate', collection, args: {pipeline}});
    }
    function validate(code) {
      if (bytes(code) > MAX_CODE) throw new Error('limit_exceeded');
      return parser.parse(code, collection);
    }
    function titleText() {
      return view.title || t('Untitled Query', 'Новый запрос');
    }
    function entryFor(code, name) {
      return {code, database, collection, at: Date.now(), name};
    }
    function addHistory(code, name) {
      const next = api.state.history.filter(x => !(x.database === database && x.collection === collection && x.code === code));
      next.unshift(entryFor(code, name || short(code.trim().split('\n')[0], 48)));
      api.state.history = cappedEntries(next, 30, 104 * 1024);
      api.persist();
    }
    function save() {
      const code = codeText();
      validate(code);
      const label = t('Query Name', 'Название запроса');
      const name = control(label, view.title, () => {});
      name.maxLength = 72;
      const content = box('nq-dialog', el('label', '', label, name));
      const help = el('p', 'nq-faint');
      content.append(help);
      const matches = () => api.state.saved.findIndex(e =>
        e.database === database && e.collection === collection && e.name === name.value.trim());
      function hint() {
        help.textContent = matches() < 0 ? database + ' / ' + collection :
          t('Saving replaces the existing query with this name.', 'Сохранение заменит запрос с таким именем.');
      }
      hint();
      name.addEventListener('input', hint);
      popup(t('Save Query', 'Сохранить запрос'), content, t('Save', 'Сохранить'), () => {
        const title = name.value.trim();
        if (!title) { name.focus(); return; }
        const idx = matches();
        const saved = api.state.saved.map(entry => ({...entry}));
        window.NexusNavigation.prepareQueries(saved);
        const entry = window.NexusNavigation.savedEntry(entryFor(code, title), saved[idx]);
        const all = [entry, ...saved.filter((_, n) => n !== idx)];
        if (cappedEntries(all, 32, 272 * 1024).length !== all.length) throw new Error('limit_exceeded');
        view.title = title;
        view.modified = false;
        api.state.saved = all;
        api.persist();
        api.close();
        renderTools();
        api.notice(t('Query saved', 'Запрос сохранён'));
      });
      name.focus();
      name.select();
    }
    function loadEntry(entry) {
      if (builder) {
        const query = validate(entry.code);
        if (query.operation !== 'aggregate' || query.collection !== collection) throw new Error('unsupported_query');
        view.stages = checkedPipeline(query.args.pipeline).map(stageRow);
        view.active = 0;
      } else {
        view.code = entry.code;
        view.cursor = view.left = view.top = 0;
      }
      view.generation++;
      view.title = entry.name;
      view.modified = false;
      view.result = null;
      view.error = '';
      view.pane = 'rows';
      view.scroll = 0;
    }

    function library(history) {
      const key = history ? 'history' : 'saved';
      const entries = api.state[key].filter(x => x.database === database && x.collection === collection);
      const title = history ? t('Query History', 'История запросов') : t('My Queries', 'Мои запросы');
      const list = box('nq-dialog nq-library', lit('nq-faint', database + ' / ' + collection));
      if (!entries.length) list.append(el('p', '', t('No queries in this collection yet.', 'У этой коллекции пока нет запросов.')));
      for (const entry of entries) {
        const open = button(entry.name, history ? 'history' : 'bookmark', () => {
          loadEntry(entry);
          api.close();
          draw();
        });
        open.title = short(entry.code, 512);
        const remove = symbol(t('Remove', 'Удалить'), 'trash', () => {
          popup(t('Remove Query?', 'Удалить запрос?'), box('nq-dialog', entry.name), t('Remove', 'Удалить'), () => {
            if (!history) window.NexusNavigation.prepareQueries(api.state.saved);
            api.state[key] = api.state[key].filter(x => x !== entry);
            api.persist();
            api.close();
            library(history);
          });
        });
        const link = window.jdeLinks && !history
          ? [symbol(t('Link to Mission', 'Связать с задачей Mission'), 'pin', () => api.linkQuery(entry))] : [];
        list.append(line(open, space(), el('small', 'nq-faint', new Date(entry.at).toLocaleString(document.documentElement.lang || 'en')), ...link, remove));
      }
      api.modal(title, list);
    }

    async function run({plan = false, offset = 0, source = null, stage = null} = {}) {
      if (view.running) return;
      let code;
      const generation = view.generation;
      try {
        code = source?.code ?? codeText(stage);
        const query = source?.query ?? validate(code);
        const args = pageArgs(query, offset, pageSize);
        if (plan && query.operation === 'count') {
          args.pipeline = [{$match: query.args.filter}, {$count: 'count'}];
          delete args.filter;
        }
        const operation = plan ? 'explain' : query.operation;
        const started = performance.now();
        view.running = true;
        view.error = '';
        renderTools();
        renderResults();
        const result = await api.rpc(operation, args);
        if (state?.[mode] !== view || view.generation !== generation) return;
        const elapsed = Math.round(performance.now() - started);
        const rows = operation === 'count' ? [{count: result.total}] : result.rows || [];
        view.result = {query, rows, elapsed, code, plan: result.plan, offset, operation,
          total: operation === 'find' && typeof result.total === 'number'
            ? Math.min(query.args.limit || Infinity, Math.max(0, result.total - (query.args.skip || 0))) : null,
          more: nextPage(query, offset, result), stage: source?.stage ?? stage};
        view.pane = plan ? 'plan' : 'rows';
        if (!source && stage === null && !plan) addHistory(code, view.title);
      } catch (err) {
        if (state?.[mode] !== view || view.generation !== generation) return;
        view.error = parserError(err);
        view.pane = 'messages';
        view.result = null;
      } finally {
        view.running = false;
        if (alive()) {
          renderTools();
          renderResults();
        } else if (state?.[mode] === view && view.redraw) {
          view.redraw();
        }
      }
    }


    function table(rows, fields, offset) {
      const shown = fields.slice(0, 64);
      const grid = el('table', 'nq-table');
      const header = el('tr', '', el('th', '', '#'));
      const numeric = new Set(shown.filter(field => rows.some(row => number(row[field]) !== null)));
      for (const field of shown) {
        const th = el('th', numeric.has(field) ? 'nq-numeric' : '', short(field, 200));
        th.title = field;
        header.append(th);
      }
      grid.append(el('thead', '', header));
      const body = el('tbody');
      rows.forEach((row, i) => {
        const tr = el('tr', '', el('td', '', String(i + 1 + offset)));
        for (const field of shown) {
          const raw = Object.hasOwn(row, field) ? display(row[field]) : '—';
          const value = numeric.has(field) ? raw.replace(/^(-?\d+)(?=\.|$)/, x => x.replace(/\B(?=(\d{3})+(?!\d))/g, ' ')) : raw;
          const td = el('td', numeric.has(field) ? 'nq-numeric' : '', short(value, 160));
          td.title = short(value, 512);
          tr.append(td);
        }
        body.append(tr);
      });
      grid.append(body);
      const scroll = box('nq-scroll', grid);
      if (shown.length < fields.length) scroll.prepend(el('p', 'nq-hint', t('First 64 fields shown. Switch to JSON for all fields.', 'Показаны первые 64 поля. Все поля доступны в JSON.')));
      return scroll;
    }

    function jsonCards(rows, offset) {
      const scroll = box('nq-json nq-scroll');
      rows.forEach((row, index) => {
        const code = pretty(row);
        const heading = row._id === undefined ? t('Document', 'Документ') : display(row._id);
        const details = el('details', 'nq-card');
        const summary = el('summary', 'nq-line',
          icon('chevron-down', 13), lit('nq-faint', '#' + String(index + 1 + offset).padStart(2, '0')),
          lit('nq-name', short(heading, 80)), space(),
          symbol(t('Copy Document', 'Скопировать документ'), 'copy', event => {
            event.preventDefault();
            api.copy(code);
          }));
        const codeNode = el('pre', 'nq-code');
        const fill = () => {
          if (!details.open || codeNode.childNodes.length) return;
          codeNode.append(code.length < MAX_CODE ? colorize(code) : document.createTextNode(code));
        };
        details.append(summary, codeNode);
        details.addEventListener('toggle', fill);
        details.open = index < 3;
        fill();
        scroll.append(details);
      });
      return scroll;
    }

    function graph(rows, fields) {
      const chart = box('nq-chart');
      const metrics = fields.filter(f => rows.some(row => number(row[f]) !== null));
      if (!metrics.length) return null;
      if (!metrics.includes(view.field)) view.field = metrics.at(-1);
      if (!fields.includes(view.category)) view.category = fields.includes('_id') ? '_id' : fields[0];
      const redraw = () => renderResults();
      const metric = select(t('Value', 'Значение'), metrics, view.field, key => { view.field = key; redraw(); });
      const category = select(t('Labels', 'Подписи'), fields, view.category, key => { view.category = key; redraw(); });
      const wide = view.display === 'graph';
      const heading = line(icon('graph', 17), lit('nq-name', titleText()), space(), category, metric,
        symbol(wide ? t('Show Table', 'Показать таблицу') : t('Expand', 'Развернуть'),
          wide ? 'layout-sidebar-right' : 'screen-full', () => { view.display = wide ? 'both' : 'graph'; redraw(); }));
      const tracks = box('nq-tracks nq-scroll');
      const values = rows.map(row => number(row[view.field]));
      const scale = chartScale(values.map(value => value ?? 0));
      rows.forEach((row, index) => {
        const name = display(row[view.category]);
        const value = display(row[view.field]);
        const label = lit('nq-name', short(name, 70));
        const track = box('nq-track');
        const baseline = box('nq-axis');
        baseline.style.left = scale.zero + '%';
        track.append(baseline);
        if (values[index] === null) {
          track.append(lit('nq-faint', '—'));
        } else {
          const bar = box('nq-bar' + (values[index] < 0 ? ' negative' : ''));
          bar.style.left = scale.bars[index].left + '%';
          bar.style.width = scale.bars[index].width + '%';
          track.append(bar);
        }
        const item = caption(box('nq-graph-row', label, track, lit('nq-value', short(value, 32))), short(name, 120) + ' · ' + short(value, 80));
        tracks.append(item);
      });
      chart.append(heading, tracks);
      return chart;
    }

    function switcher(variants, active, change) {
      const group = box('nq-segments');
      for (const [key, name, glyph] of variants) {
        const btn = button(name, glyph, () => change(key), active === key ? 'active' : '');
        btn.setAttribute('aria-pressed', String(active === key));
        group.append(btn);
      }
      return group;
    }

    function renderResults() {
      const result = view.result;
      output.replaceChildren();
      const pane = view.pane;
      const tools = box('nq-results-head');
      const content = box('nq-content');
      output.append(tools, content);
      const data = result?.plan || result?.rows;
      const canQuery = !!api.state.collection && !view.running;
      if (builder) {
        tools.append(icon('eye', 18), el('h3', '', t('Result', 'Результат')), space(),
          switcher([['table', t('Table', 'Таблица'), 'table'], ['json','JSON', 'code']], view.display,
            key => { view.display = key; renderResults(); }));
      } else {
        const views = [
          ['rows', dataLabel, 'table'], ['messages', t('Messages', 'Сообщения'), 'output'],
          ['plan', t('Query Plan', 'План выполнения'), 'type-hierarchy']
        ];
        for (const [key, label, glyph] of views) {
          const toggle = button(label, glyph, () => {
            if (key === 'plan' && !result?.plan) return run({plan: true});
            view.pane = key;
            renderResults();
          }, pane === key ? 'active' : '');
          toggle.disabled = key === 'plan' && !result?.plan && !canQuery;
          tools.append(toggle);
        }
        tools.append(space());
      }
      const elapsedText = result ? result.elapsed + t(' ms', ' мс') : '';
      const progress = result && line(icon('pass-filled', 15), lit('nq-faint', t('Documents', 'Документов') + ' · ' + result.rows.length),
        lit('nq-mint', elapsedText));
      if (!builder && result && !result.plan) tools.append(progress);
      if (data) {
        tools.append(rule(), button(t('Export Page', 'Экспорт страницы'), 'cloud-download', () =>
          api.export('hubble-' + (result.plan ? 'plan' : 'results') + '.json', pretty(data)), '', builder));
      }
      if (view.running) {
        content.append(box('nq-placeholder', t('Running…', 'Выполнение…'), cancelButton()));
        return;
      }
      if (view.error && (pane === 'messages' || builder)) {
        const error = box('nq-placeholder nq-red', view.error);
        error.setAttribute('role', 'alert');
        content.append(error);
        return;
      }
      if (!result) {
        content.append(box('nq-placeholder', icon(builder ? 'type-hierarchy' : 'play', 26),
          t('Run the query to see results here.', 'Выполните запрос, чтобы увидеть результат.')));
        return;
      }
      if (pane === 'messages') {
        content.append(box('nq-scroll nq-messages', line(icon('check', 18),
          t('Query completed', 'Запрос выполнен'), elapsedText), el('pre', 'nq-code', result.code)));
        return;
      }
      if (pane === 'plan') {
        const pre = el('pre', 'nq-scroll nq-code nq-plan');
        const source = pretty(result.plan);
        pre.append(source.length <= MAX_CODE ? colorize(source) : document.createTextNode(source));
        content.append(pre);
        return;
      }
      if (result.plan) {
        content.append(box('nq-placeholder', t('Run without Explain to load documents.', 'Выполните запрос без плана, чтобы загрузить документы.')));
        return;
      }

      const {rows, offset, more, total} = result;
      if (builder) {
        const stage = result.stage;
        const stageName = stage == null ? t('All stages', 'Все этапы') + ' · ' + result.query.args.pipeline.length :
          t('Through stage ', 'До этапа ') + (stage + 1);
        const scope = line(lit('nq-mint', stageName), space(), progress);
        scope.classList.add('nq-scope');
        output.insertBefore(scope, content);
      }
      const fields = columns(rows);
      const chart = !builder && rows.length ? graph(rows, fields.slice(0, 64)) : null;
      if (!rows.length) {
        content.append(box('nq-placeholder', t('No matching documents.', 'Подходящих документов нет.')));
      } else if (view.display === 'json') {
        content.append(jsonCards(rows, offset));
      } else {
        if (view.display !== 'graph' || !chart) content.append(table(rows, fields, offset));
        if (chart && ['graph','both'].includes(view.display)) content.append(chart);
      }
      const first = rows.length ? offset + 1 : 0;
      const range = first + '–' + (offset + rows.length) + (total === null ? '' : t(' of ', ' из ') + total);
      const prev = symbol(t('Previous Page', 'Предыдущая страница'), 'chevron-left',
        () => run({offset: Math.max(offset - pageSize, 0), source: result}));
      const next = symbol(t('Next Page', 'Следующая страница'), 'chevron-right',
        () => run({offset: offset + rows.length, source: result}));
      prev.disabled = offset === 0;
      next.disabled = !more;
      const footer = box('nq-footer', lit('nq-faint', range), prev, next, space());
      if (!builder) {
        const modes = [['table', t('Table', 'Таблица'), 'table'], ['json', 'JSON', 'code']];
        if (chart) modes.push(['graph',t('Chart', 'График'),'graph'], ['both',t('Both','Вместе'),'layout-sidebar-right']);
        const selected = !chart && ['graph','both'].includes(view.display) ? 'table' : view.display;
        footer.append(switcher(modes, selected, key => { view.display = key; renderResults(); }));
      }
      output.append(footer);
    }


    let editor, repaint;
    function openInOtherMode() {
      const title = view.title;
      const code = codeText();
      const query = validate(code);
      if (query.operation !== 'aggregate' || query.collection !== collection) throw new Error('unsupported_query');
      const target = builder ? 'console' : 'builder';
      function transfer() {
        queued = entryFor(code, title);
        api.switchMode(target);
      }
      if (state[target].modified) {
        popup(t('Replace Unsaved Draft?', 'Заменить несохранённый запрос?'),
          box('nq-dialog', t('The other view has local edits.', 'В другом режиме есть несохранённые изменения.')),
          t('Replace', 'Заменить'), () => { api.close(); transfer(); });
      } else transfer();
    }
    function renderTools() {
      const runBtn = button(t('Run', 'Выполнить'), 'play', () => run(), 'primary');
      runBtn.append(el('kbd', '', '⌘ ↵'));
      runBtn.disabled = view.running || !collection;
      const saveBtn = symbol(t('Save Query', 'Сохранить запрос'), 'save', save);
      const history = symbol(t('History', 'История'), 'history', () => library(true));
      const saved = button(titleText(), builder ? 'type-hierarchy' : 'bookmark', () => library(false), 'nq-title');
      saved.append(icon('chevron-down', 13));
      const copy = symbol(t('Copy Query', 'Скопировать запрос'), 'copy', () => api.copy(codeText()));
      if (builder) {
        tools.replaceChildren(saved, rule(), line(icon('settings', 15), t('Builder', 'Конструктор')),
          button(t('Code', 'Код'), 'code', openInOtherMode), space(), saveBtn, history, copy, rule(), runBtn);
      } else {
        const plan = button(t('Explain', 'План'), 'type-hierarchy', () => run({plan:true}));
        plan.disabled = view.running || !collection;
        const stop = symbol(t('Cancel', 'Отменить'), 'debug-stop', api.cancel);
        stop.disabled = !view.running;
        const format = button(t('Format', 'Форматировать'), 'indent', () => {
          const value = formatted(validate(view.code));
          validate(value);
          view.code = editor.value = value;
          view.modified = true;
          editor.focus();
          repaint();
        });
        tools.replaceChildren(runBtn, stop, rule(), plan, format,
          symbol(t('Open Aggregation in Builder', 'Открыть агрегацию в конструкторе'), 'layers', openInOtherMode),
          rule(), saved, space(), history, saveBtn, copy);
      }
    }

    function renderEditor() {
      const area = box('nq-editor');
      const lineNumbers = el('pre', 'nq-numbers');
      const source = el('pre', 'nq-highlight');
      const selected = box('nq-cursor-line');
      editor = caption(el('textarea', 'nq-text'), t('MongoDB Query', 'Запрос MongoDB'));
      editor.spellcheck = false;
      editor.wrap = 'off';
      editor.setAttribute('autocorrect', 'off');
      editor.setAttribute('autocapitalize', 'none');
      editor.maxLength = MAX_CODE;
      editor.value = view.code;
      editor.setSelectionRange(view.cursor, view.cursor);
      for (const layer of [lineNumbers, source, selected]) layer.setAttribute('aria-hidden', 'true');
      function cursor() {
        view.cursor = editor.selectionStart;
        const index = editor.value.slice(0, view.cursor).split('\n').length - 1;
        selected.style.transform = 'translateY(' + (index * parseFloat(getComputedStyle(editor).lineHeight) - editor.scrollTop) + 'px)';
      }
      function scroll() {
        view.left = editor.scrollLeft;
        view.top = editor.scrollTop;
        source.style.transform = 'translate(' + (-view.left) + 'px,' + (-view.top) + 'px)';
        lineNumbers.style.transform = 'translateY(' + (-view.top) + 'px)';
        cursor();
      }
      repaint = () => {
        source.replaceChildren(colorize(editor.value + '\n'));
        lineNumbers.textContent = editor.value.split('\n').map((_, i) => i + 1).join('\n');
        scroll();
      };
      editor.addEventListener('input', () => {
        view.code = editor.value;
        view.modified = true;
        repaint();
      });
      editor.addEventListener('scroll', scroll);
      for (const name of ['click', 'select', 'keyup', 'focus']) editor.addEventListener(name, cursor);
      const gutter = box('nq-gutter', lineNumbers);
      const surface = box('nq-source', source, editor);
      area.append(selected, gutter, surface);
      const splitter = caption(box('nq-splitter'), t('Resize Query Editor', 'Изменить высоту редактора'));
      splitter.tabIndex = 0;
      splitter.setAttribute('role', 'separator');
      splitter.setAttribute('aria-orientation', 'horizontal');
      function ratio(percent) {
        view.ratio = Math.max(20, Math.min(75, percent));
        area.style.flexBasis = view.ratio + '%';
        splitter.setAttribute('aria-valuenow', String(Math.round(view.ratio)));
      }
      splitter.setAttribute('aria-valuemin', '20');
      splitter.setAttribute('aria-valuemax', '75');
      splitter.addEventListener('pointerdown', event => splitter.setPointerCapture(event.pointerId));
      splitter.addEventListener('pointermove', event => {
        if (!splitter.hasPointerCapture(event.pointerId)) return;
        const bounds = body.getBoundingClientRect();
        ratio(100 * (event.clientY - bounds.top) / bounds.height);
      });
      splitter.addEventListener('keydown', event => {
        if (['ArrowDown','ArrowUp'].includes(event.key)) {
          event.preventDefault();
          ratio(view.ratio + (event.key === 'ArrowDown' ? 5 : -5));
        }
      });
      ratio(view.ratio || 44);
      body.replaceChildren(area, splitter, output);
      editor.scrollTop = view.top;
      editor.scrollLeft = view.left;
      repaint();
      editor.focus({preventScroll: true});
    }


    const stages = [
      ['$match', t('Filter', 'Фильтрация'), 'filter', 'blue', {}],
      ['$group', t('Group', 'Группировка'), 'layers', 'purple', {_id:null, count:{$sum:1}}],
      ['$sort', t('Sort', 'Сортировка'), 'sort-precedence', 'amber', {_id:1}],
      ['$limit', t('Limit', 'Ограничение'), 'list-flat', 'mint', 10],
      ['$skip', t('Skip', 'Пропуск'), 'arrow-right', 'blue', 0],
      ['$project', t('Project', 'Проекция'), 'table', 'purple', {_id:1}],
      ['$unwind', t('Unwind', 'Развёртка массива'), 'list-tree', 'mint', '$items'],
      ['$set', t('Compute Fields', 'Вычислить поля'), 'edit', 'amber', {}],
      ['$lookup', t('Lookup', 'Объединение'), 'layers', 'blue', {from:'',localField:'',foreignField:'_id',as:'related'}],
      ['$count', t('Count', 'Подсчёт'), 'list-flat', 'purple', 'count'],
      ['$facet', t('Facets', 'Параллельные ветви'), 'type-hierarchy', 'mint', {results:[], count:[{$count:'total'}]}]
    ];
    function changed() {
      view.generation++;
      view.modified = true;
      if (view.result) {
        view.result = null;
        renderResults();
      }
    }

    function stageForm(stage) {
      const area = box('nq-stage-form');
      const {op} = stage;
      if (stage.rows === undefined) stage.rows = formRows(op, parser.value(stage.body));
      function applyBody() {
        if (stage.rows) stage.body = pretty(formValue(op, stage.rows, parser.value));
      }
      const rawMode = !stage.rows;
      if (rawMode) {
        const input = caption(el('textarea','nq-raw'), op + ' JSON');
        input.value = stage.body;
        input.rows = Math.max(3, Math.min(12, stage.body.split('\n').length));
        input.maxLength = MAX_CODE;
        input.spellcheck = false;
        input.addEventListener('input', () => { changed(); stage.body = input.value; });
        area.append(input);
        if (['$match','$group','$sort','$limit','$skip'].includes(op)) {
          area.append(button(t('Form', 'Поля'), 'settings', () => {
            const rows = formRows(op, parser.value(stage.body));
            if (!rows) throw new Error('unsupported_query');
            stage.rows = rows;
            refreshFlow();
          }));
        }
        return area;
      }
      const rows = stage.rows;
      const raw = symbol(t('Edit JSON', 'Изменить JSON'), 'code', () => {
        applyBody();
        stage.rows = null;
        refreshFlow();
      });
      const edit = (index, col) => value => {
        if (col === null) rows[index] = value;
        else rows[index][col] = value;
        changed();
      };
      if (op === '$limit' || op === '$skip') {
        area.append(line(lit('nq-label',t('Documents', 'Документов')), control(op, rows[0], edit(0, null)), raw));
        return area;
      }
      const group = op === '$group', sort = op === '$sort';
      const field = t('Field', 'Поле');
      const operation = t('Operation','Операция'), val = t('Value', 'Значение');
      if (group) {
        const label = t('Group by', 'Группировать по');
        const by = control(label, rows[0], edit(0, null));
        by.placeholder = 'city';
        by.title = t('Field path, null or JSON expression', 'Путь к полю, null или JSON-выражение');
        area.append(line(lit('nq-label', label), by, raw));
      }
      const labels = box('nq-config nq-faint' + (sort ? ' nq-sort' : ''), lit('', group ? t('Output Field', 'Имя поля') : field),
        lit('', sort ? t('Order', 'Порядок') : operation));
      if (!sort) labels.append(lit('', val));
      if (!group) labels.append(raw);
      area.append(labels);
      for (let i = group ? 1 : 0; i < rows.length; i++) {
        const row = rows[i];
        const node = box('nq-config' + (sort ? ' nq-sort' : ''));
        const options = group ? groupOps : sort
          ? [['1', t('Ascending', 'По возрастанию')], ['-1', t('Descending', 'По убыванию')]]
          : ['=', ...matchOps];
        node.append(control(field, row[0], edit(i, 0)), select(operation, options, row[1], edit(i, 1)));
        if (!sort) {
          const value = control(val, row[2], edit(i, 2));
          value.placeholder = group ? '$field' : t('Value or JSON', 'Значение или JSON');
          value.title = group
            ? t('Field path, number or JSON expression', 'Путь к полю, число или JSON-выражение')
            : t('Quote strings with spaces. Use JSON for objects and arrays.', 'Строки с пробелами заключайте в кавычки. Для объектов и массивов используйте JSON.');
          node.append(value);
        }
        node.append(symbol(t('Remove Field', 'Удалить поле'), 'close', () => {
          rows.splice(i, 1);
          changed();
          refreshFlow();
        }));
        area.append(node);
      }
      area.append(button(t('Add Field', 'Добавить поле'), 'add', () => {
        rows.push(group ? ['', '$sum', '1'] : sort ? ['', '1'] : ['', '=', '""']);
        changed();
        refreshFlow();
        flow.querySelector('.nq-step.chosen .nq-config:last-of-type input')?.focus();
      }, 'nq-mint'));
      return area;
    }

    let flow;
    function move(index, target) {
      if (index === target || target < 0 || target >= view.stages.length) return;
      const [current] = view.stages.splice(index, 1);
      view.stages.splice(target, 0, current);
      view.active = target;
      changed();
      refreshFlow(true);
    }
    function addStage() {
      if (view.stages.length >= MAX_STAGES) throw new Error('limit_exceeded');
      const list = box('nq-dialog nq-types');
      function appendStage(stage) {
        view.stages.push(stageRow(stage));
        view.active = view.stages.length - 1;
        api.close();
        changed();
        refreshFlow(true);
      }
      for (const [op, name, glyph, color, initial] of stages) {
        const option = button(name, glyph, () => appendStage({[op]: initial}));
        option.append(space(), el('code', 'nq-' + color, op));
        list.append(option);
      }
      const custom = control(t('Custom Stage', 'Свой этап'), '', () => {});
      custom.placeholder = '{ "$sample": { "size": 5 } }';
      list.append(line(custom, symbol(t('Add Stage', 'Добавить этап'),'add', () => {
        const item = parser.value(custom.value);
        appendStage(checkedPipeline([item])[0]);
      })));
      api.modal(t('Add Stage', 'Добавить этап'), list);
    }

    function refreshFlow(focus = false) {
      const previous = flow.scrollTop;
      flow.replaceChildren();
      let dragged = null;
      view.stages.forEach((stage, index) => {
        const {op} = stage, active = index === view.active;
        const [,name, glyph, color] = stages.find(row => row[0] === op) || [op, t('Stage', 'Этап'), 'code', 'blue'];
        const card = box('nq-step' + (active ? ' chosen' : ''));
        const handle = caption(box('nq-grip', icon('grabber', 14)), t('Drag to Reorder', 'Перетащите для перемещения'));
        handle.draggable = true;
        handle.addEventListener('dragstart', event => {
          dragged = index;
          event.dataTransfer.effectAllowed = 'move';
          event.dataTransfer.setData('text/plain', op);
        });
        handle.addEventListener('dragend', () => { dragged = null; });
        card.addEventListener('dragover', event => { if (dragged !== null) event.preventDefault(); });
        card.addEventListener('drop', event => {
          if (dragged !== null) { event.preventDefault(); move(dragged, index); dragged = null; }
        });
        const toggle = button(name, glyph, () => {
          view.active = active ? -1 : index;
          refreshFlow();
        }, 'nq-toggle');
        toggle.setAttribute('aria-expanded', String(active));
        toggle.append(el('code', 'nq-' + color, op), icon(active ? 'chevron-up' : 'chevron-down', 13));
        const up = symbol(t('Move Up', 'Переместить выше'), 'arrow-up', () => move(index, index - 1));
        const down = symbol(t('Move Down', 'Переместить ниже'), 'arrow-down', () => move(index, index + 1));
        up.disabled = index === 0;
        down.disabled = index + 1 === view.stages.length;
        const preview = symbol(t('Run Through This Stage', 'Выполнить до этого этапа'), 'eye', () => run({stage: index}));
        const remove = symbol(t('Remove Stage', 'Удалить этап'), 'trash', () => {
          view.stages.splice(index, 1);
          view.active = Math.min(index, view.stages.length - 1);
          changed();
          refreshFlow();
        });
        const head = box('nq-stage-head', handle, toggle, space(), up, down, preview, remove);
        card.append(lit('nq-badge',index + 1), head);
        if (active) card.append(stageForm(stage));
        else {
          const summary = el('code', 'nq-summary');
          try { summary.append(colorize(short(JSON.stringify(stageValue(stage, parser.value)), 180))); }
          catch { summary.append(lit('nq-red', t('Invalid expression', 'Ошибка в выражении'))); }
          card.append(summary);
        }
        flow.append(card);
      });
      flow.append(button(t('Add Stage', 'Добавить этап'), 'add', addStage, 'active nq-add'));
      flow.scrollTop = previous;
      if (focus) flow.querySelector('.chosen')?.scrollIntoView({block:'nearest'});
    }

    function draw() {
      renderTools();
      if (builder) {
        flow = box('nq-flow');
        body.replaceChildren(flow, output);
        refreshFlow();
        flow.scrollTop = view.scroll;
        flow.addEventListener('scroll', () => { view.scroll = flow.scrollTop; });
      } else renderEditor();
      renderResults();
    }
    if (initial) {
      try { loadEntry(initial); }
      catch (err) {
        if (builder) {
          queued = initial;
          api.switchMode('console');
          return;
        }
        api.error(err);
      }
    }
    root.replaceChildren(wrap);
    wrap.append(tools, body);
    wrap.addEventListener('keydown', event => {
      if (!(event.metaKey || event.ctrlKey) || event.isComposing) return;
      if (event.key === 'Enter' || event.key.toLowerCase() === 's') {
        event.preventDefault();
        event.stopPropagation();
        if (event.key === 'Enter') run();
        else { try { save(); } catch (error) { api.error(error); } }
      }
    });
    view.redraw = () => { if (alive()) { renderTools(); renderResults(); } };
    draw();
  }
  window.NexusQuery = {mount, reset, open(entry) { queued = entry; },
    hasDraft() { return !!state?.console.modified || (!state && drafts.size > 0); }};
})();
