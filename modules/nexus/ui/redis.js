// Redis keys live in an invocation. Neither their contents nor edits enter profile storage.
(() => {
  'use strict';

  const TYPES = ['string', 'hash', 'list', 'set', 'zset'];
  const MAX_TTL = 315360000000;
  const PAGE = 24;
  const byteLength = text => new TextEncoder().encode(text).length;
  const paired = type => type === 'hash' || type === 'zset';

  function display(text) {
    if (!text || text.trim() !== text || /[\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]/u.test(text)) {
      return JSON.stringify(text).replace(/[\x7f-\x9f\u202a-\u202e\u2066-\u2069]/gu,
        c => '\\u' + c.charCodeAt(0).toString(16).padStart(4, '0'));
    }
    return text;
  }

  // Keep the original reply, including its absolute expiration, distinct from editable data.
  function rowsOf(type, value) {
    switch (type) {
      case 'hash': return Object.entries(value);
      case 'zset': return value.map(({ member, score }) => [member, String(score)]);
      case 'stream': return value.map(({ id, fields }) => [id, JSON.stringify(fields, null, 2)]);
      case 'list':
      case 'set': return value.map(item => [item]);
      default: return [[value]];
    }
  }

  function valueOf(type, rows) {
    if (!TYPES.includes(type) || !rows.length || rows.length > 1024) throw Error('invalid_value');
    const first = rows.map(row => row[0]);
    if (type !== 'list' && new Set(first).size !== first.length) throw Error('duplicate_member');
    switch (type) {
      case 'string': return first[0];
      case 'hash': return Object.fromEntries(rows);
      case 'zset':
        return rows.map(([member, raw]) => {
          if (!/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$/i.test(raw) || !Number.isFinite(Number(raw))) {
            throw Error('invalid_score');
          }
          return { member, score: Number(raw) };
        });
      default: return first;
    }
  }

  function newDraft(before, ttlOnly = false) {
    const type = before ? before.type : 'string';
    const rows = before ? rowsOf(type, before.value) : [['']];
    return {
      before, ttlOnly, type, key: before ? before.key : '', rows, page: 0,
      variants: new Map([[type, rows]]),
      expiry: ttlOnly ? 'expire' : before ? 'keep' : 'persist', amount: '', unit: 1000
    };
  }

  function mutation(draft) {
    const { before, ttlOnly, type, key, rows, expiry, amount, unit } = draft;
    if (!key || byteLength(key) > 1024) throw Error('invalid_key');
    if (!TYPES.includes(type) || (before && (before.type !== type || before.key !== key))) {
      throw Error('invalid_value');
    }
    const args = { key, before };
    if (expiry === 'expire') {
      const ttl = Number(amount) * unit;
      if (!/^\d+$/.test(amount) || !Number.isSafeInteger(ttl) || ttl < 1 || ttl > MAX_TTL) {
        throw Error('invalid_ttl');
      }
      args.ttlMs = ttl;
    } else if (expiry === 'persist') {
      args.ttlMs = -1;
    } else if (expiry !== 'keep' || !before || ttlOnly) {
      throw Error('invalid_ttl');
    }
    if (!ttlOnly) {
      args.type = type;
      args.value = valueOf(type, rows);
    }
    return { operation: ttlOnly ? 'redis_ttl' : 'redis_set', args };
  }

  function reviewValues({before, after}, t) {
    const expires = before?.expiresAtMs;
    const original = expires > 0
      ? new Date(expires).toLocaleString(t('en-US', 'ru-RU'))
      : duration(-1, t);
    const snapshot = (type, value, expiry) => ({
      [t('Type', 'Тип')]: type,
      [t('Value', 'Значение')]: value,
      [t('Expiration', 'Срок действия')]: expiry
    });
    const next = after?.ttlMs == null
      ? original
      : after.ttlMs < 0 ? duration(-1, t) : duration(after.ttlMs, t) + t(' after saving', ' после записи');
    return [
      before && snapshot(before.type, before.value, original),
      after && snapshot(after.type ?? before?.type, after.value ?? before?.value, next)
    ];
  }

  function duration(ms, t) {
    if (ms < 0) return t('Persistent', 'Без срока');
    if (ms < 1000) return Math.ceil(ms) + t(' ms', ' мс');
    const seconds = Math.floor(ms / 1000);
    const hms = [Math.floor(seconds / 3600) % 24, Math.floor(seconds / 60) % 60, seconds % 60];
    const days = Math.floor(seconds / 86400);
    return (days ? days + t(' d ', ' д ') : '') + hms.map(v => String(v).padStart(2, '0')).join(':');
  }

  function initialState() {
    return {
      pattern: '*', search: '*', limit: 32, batches: [], batch: 0, number: 0, next: '0',
      keys: null, key: null, item: null, draft: null, page: 0,
      deadline: null, raw: false, stats: null, updated: null
    };
  }

  // Redis can return more keys than COUNT. Driver overflow tokens are single-use;
  // revisit recent batches in memory without replaying an already spent cursor.
  function remember(s, result, fresh) {
    if (fresh) {
      s.batches.length = 0;
      s.number = 0;
    }
    s.batches.push([...new Set(result.keys)]);
    if (s.batches.length > 16) s.batches.shift();
    s.batch = s.batches.length - 1;
    s.number++;
    s.next = result.cursor;
    s.keys = s.batches[s.batch];
  }

  let state = initialState();
  let generation = 0;
  let timer;

  function reset() {
    ++generation;
    clearTimeout(timer);
    state = initialState();
  }

  function element(tag, cls, ...children) {
    const el = document.createElement(tag);
    if (cls) el.className = cls;
    el.append(...children);
    return el;
  }
  const box = (cls, ...children) => element('div', cls, ...children);
  const text = (value, cls = '') => element('span', cls, String(value));
  const space = () => box('grow');

  function button(label, content, action, cls = '') {
    const el = element('button', cls, content);
    el.type = 'button';
    el.title = label;
    el.setAttribute('aria-label', label);
    el.onclick = action;
    return el;
  }

  function select(label, options, value, change) {
    const el = element('select');
    for (const [id, title] of options) el.add(new Option(title, String(id)));
    el.setAttribute('aria-label', label);
    el.value = String(value);
    el.onchange = () => change(el.value);
    return el;
  }

  function field(tag, label, value, change) {
    const input = element(tag);
    input.autocomplete = 'off';
    input.spellcheck = false;
    input.setAttribute('aria-label', label);
    input.value = value;
    input.oninput = () => change(input.value);
    return input;
  }

  function mount(root, api) {
    clearTimeout(timer);
    const session = ++generation;
    const s = state;
    const { t, icon } = api;
    const alive = () => root.isConnected && generation === session;
    const writable = () => api.state.config?.readOnly === false;
    const statsMode = api.state.mode === 'redis_stats';
    const section = box('nx-redis');
    const list = box('rx-list');
    const pane = box('rx-pane');
    const tools = box('rx-tools');
    let busy = false;
    const tool = (id, label, action, cls = '') => button(label, icon(id), action, 'rx-tool ' + cls);
    const action = (id, label, click, cls = '') => button(label, box('rx-line', icon(id), label), click, cls);
    const status = (name, label) => {
      const msg = box('rx-status', icon(name, 26), text(label));
      msg.setAttribute('role', 'status');
      return msg;
    };
    const readOnly = () => box('rx-line rx-readonly', icon('lock', 14), t('Read only', 'Только чтение'));

    async function run(work, fail) {
      if (busy || !alive()) return;
      busy = true;
      section.inert = true;
      section.setAttribute('aria-busy', 'true');
      try {
        await work();
      } catch (error) {
        if (alive()) {
          if (fail) fail(error);
          else api.error(error);
        }
      } finally {
        busy = false;
        section.inert = false;
        section.removeAttribute('aria-busy');
      }
    }

    function showFailure(target, error, retry) {
      const msg = status('warning', api.message(error));
      msg.append(action('refresh', t('Retry', 'Повторить'), retry));
      target.replaceChildren(msg);
    }

    function controls() {
      const pattern = field('input', t('Key pattern', 'Шаблон ключа'), s.search, value => s.search = value);
      pattern.placeholder = t('Pattern, e.g. user:*', 'Шаблон, например user:*');
      pattern.title = t('Redis MATCH pattern. * matches all keys.', 'Шаблон MATCH. * соответствует всем ключам.');
      pattern.className = 'rx-filter';
      const go = () => scan('0', s.search || '*', s.limit);
      const search = element('form', 'rx-search', icon('search', 16), pattern,
        tool('close', t('Clear filter', 'Сбросить фильтр'), () => {
          s.search = '*';
          go();
        }));
      search.onsubmit = event => { event.preventDefault(); go(); };
      tools.replaceChildren(search, action('search', t('Find', 'Найти'), go, 'primary'),
        tool('refresh', t('Refresh keys', 'Обновить ключи'), () => scan('0')));
      if (writable()) {
        tools.append(action('add', t('New key', 'Новый ключ'), () => edit(null), 'rx-add-key'));
      } else {
        tools.append(readOnly());
      }
    }

    // SCAN may legally return no keys and a nonzero continuation cursor. Keep Next available.
    function scan(cursor, pattern = s.pattern, limit = s.limit) {
      if (s.draft) return;
      if (byteLength(pattern) > 1024) return api.error(Error('invalid_pattern'));
      return run(async () => {
        const page = await api.rpc('scan', { pattern, cursor, limit });
        if (!alive()) return;
        remember(s, page, cursor === '0');
        Object.assign(s, { pattern, search: pattern, limit, key: null, item: null, page: 0 });
        controls();
        renderList();
        inspect();
      }, error => {
        if (s.keys === null) showFailure(list, error, () => scan(cursor, pattern, limit));
        else {
          controls();
          renderList();
          api.error(error);
        }
      });
    }

    function renderList() {
      function turn(step) {
        if (s.draft || busy) return;
        if (s.batch + step >= s.batches.length) return scan(s.next);
        s.batch += step;
        s.keys = s.batches[s.batch];
        selectKey(null);
        renderList();
        inspect();
      }
      const next = tool('chevron-right', t('Next batch', 'Следующая порция'),
        () => turn(1));
      next.disabled = s.next === '0' && s.batch === s.batches.length - 1;
      const previous = tool('chevron-left', t('Previous batch', 'Предыдущая порция'),
        () => turn(-1));
      previous.disabled = s.batch === 0;
      const count = select(t('SCAN batch hint', 'Ориентир числа ключей для SCAN'),
        [16, 32, 64, 100].map(n => [n, '≈ ' + n]), s.limit, value => scan('0', s.pattern, Number(value)));
      const entries = box('rx-entries');
      if (s.keys === null) {
        list.replaceChildren(status('search', t('Loading keys…', 'Загрузка ключей…')));
        return;
      }
      for (const key of s.keys) {
        const name = display(key);
        const row = button(name, icon('key', 15), () => openKey(key), 'rx-key');
        row.append(text(name));
        row.setAttribute('aria-pressed', String(key === s.key));
        entries.append(row);
      }
      if (!s.keys.length) {
        entries.append(status('search', !next.disabled
          ? t('No matches in this batch. Continue with the next one.', 'В этой порции совпадений нет. Перейдите к следующей.')
          : t('No keys in this batch.', 'В этой порции ключей нет.')));
      }
      entries.onkeydown = event => {
        if (!['ArrowDown', 'ArrowUp'].includes(event.key)) return;
        const row = event.target.closest('.rx-key');
        if (!row) return;
        event.preventDefault();
        (event.key === 'ArrowDown' ? row.nextElementSibling : row.previousElementSibling)?.focus();
      };
      const footer = box('rx-foot', count, space(), previous, text(s.number - s.batches.length + s.batch + 1), next);
      list.replaceChildren(box('rx-head', element('strong', '', t('Keys', 'Ключи')),
        text(s.keys.length, 'rx-badge'), space(), text('SCAN', 'rx-mono rx-sub')), entries, footer);
    }

    function selectKey(key) {
      s.key = key;
      s.item = null;
      s.raw = false;
      s.page = 0;
      clearTimeout(timer);
      list.querySelectorAll('.rx-key').forEach((el, i) => {
        el.setAttribute('aria-pressed', String(key === s.keys[i]));
      });
      section.classList.toggle('rx-selected', key !== null);
    }

    function openKey(key) {
      if (s.draft || busy) return;
      selectKey(key);
      pane.replaceChildren(back(), status('key', t('Reading key…', 'Чтение ключа…')));
      return run(() => loadKey(key), error => keyFailure(key, error));
    }

    function keyFailure(key, error) {
      showFailure(pane, error, () => openKey(key));
      pane.prepend(back());
    }

    async function loadKey(key) {
      const result = await api.rpc('redis_get', { key });
      if (!alive()) return;
      s.item = result;
      s.deadline = result.ttlMs >= 0 ? performance.now() + result.ttlMs : null;
      inspect();
    }

    function back() {
      return action('chevron-left', t('Keys', 'Ключи'), () => {
        selectKey(null);
        inspect();
      }, 'rx-back');
    }

    function inspect() {
      clearTimeout(timer);
      const item = s.item;
      section.classList.toggle('rx-selected', s.key !== null || !!s.draft);
      tools.inert = list.inert = Boolean(s.draft);
      if (s.draft) return renderDraft();
      if (!item || item.ttlMs === -2) {
        pane.replaceChildren(back(), status('key', item
          ? t('The key expired or was deleted.', 'Срок ключа истёк или ключ удалён.')
          : t('Select a key to inspect its value and lifetime.', 'Выберите ключ для просмотра значения и срока действия.')));
        return;
      }
      const structured = item.type !== 'string';
      const content = () => structured ? JSON.stringify(item.value, null, 2) : item.value;
      const name = text(display(item.key), 'rx-keyname');
      name.title = name.textContent;
      const header = box('rx-head', back(), icon('key', 16), name, space(),
        tool('copy', t('Copy key', 'Копировать ключ'), () => api.copy(item.key)),
        tool('refresh', t('Reload key', 'Перечитать ключ'), () => openKey(item.key)));
      const editable = writable() && TYPES.includes(item.type);
      const clock = text('', 'rx-mono');
      const meta = box('rx-meta', text(item.type, 'rx-badge'), icon('history', 15), 'TTL', clock);
      const actions = box('rx-line');
      if (editable) {
        actions.append(tool('edit', t('Edit expiration', 'Изменить срок действия'), () => edit(item, true)),
          action('edit', t('Edit', 'Изменить'), () => edit(item), 'rx-edit'),
          tool('trash', t('Delete key', 'Удалить ключ'), () => review('redis_delete', { key: item.key, before: item }), 'rx-delete'));
        meta.append(actions);
      } else {
        meta.append(space(), readOnly());
      }
      function tick() {
        if (!alive() || !clock.isConnected) return;
        if (s.deadline === null) {
          clock.textContent = duration(-1, t);
          return;
        }
        const remaining = s.deadline - performance.now();
        if (remaining <= 0) {
          clock.textContent = t('Expired · reload', 'Истёк · обновите');
          clock.classList.add('rx-alert');
          for (const btn of actions.querySelectorAll('button')) btn.disabled = true;
        } else {
          clock.textContent = duration(remaining, t);
          timer = setTimeout(tick, Math.min(1000, Math.ceil(remaining)));
        }
      }
      const bar = box('rx-bar');
      if (structured) {
        for (const [raw, id, label] of [[false, 'table', t('Table', 'Таблица')], [true, 'code', 'JSON']]) {
          const btn = action(id, label, () => { s.raw = raw; inspect(); });
          btn.setAttribute('aria-pressed', String(s.raw === raw));
          bar.append(btn);
        }
      } else {
        bar.append(element('strong', '', t('Value', 'Значение')));
      }
      bar.append(space(),
        tool('copy', t('Copy value', 'Копировать значение'), () => api.copy(content())),
        tool('cloud-download', t('Export JSON', 'Экспорт JSON'), () => api.export('redis.json', JSON.stringify(item.value, null, 2))));
      pane.replaceChildren(header, meta, bar);
      if (structured && !s.raw) {
        const rows = rowsOf(item.type, item.value);
        pane.append(values(item.type, rows, s.page), pager(s, rows.length, inspect));
      } else {
        const pre = element('pre', 'rx-raw', content());
        pre.tabIndex = 0;
        if (!structured && item.value === '') pre.append(text(t('Empty string', 'Пустая строка'), 'rx-sub'));
        pane.append(pre, box('rx-foot', text(byteLength(content()) + t(' bytes', ' байт'), 'rx-sub')));
      }
      tick();
    }

    function pager(target, size, render) {
      const start = target.page * PAGE;
      const previous = tool('chevron-left', t('Previous', 'Назад'), () => { target.page--; render(); });
      const next = tool('chevron-right', t('Next', 'Далее'), () => { target.page++; render(); });
      previous.disabled = start === 0;
      next.disabled = start + PAGE >= size;
      return box('rx-foot', text((size ? start + 1 : 0) + '–' + Math.min(size, start + PAGE) + t(' of ', ' из ') + size),
        space(), previous, next);
    }

    function columns(type) {
      if (type === 'hash') return [t('Field', 'Поле'), t('Value', 'Значение')];
      if (type === 'zset') return [t('Member', 'Элемент'), t('Score', 'Вес')];
      if (type === 'stream') return ['ID', t('Fields', 'Поля')];
      return [t('Value', 'Значение')];
    }

    function values(type, rows, page) {
      const table = element('table', 'rx-data');
      const heading = element('tr');
      for (const label of ['#', ...columns(type)]) heading.append(element('th', '', label));
      const body = element('tbody');
      const start = page * PAGE;
      for (const [i, row] of rows.slice(start, start + PAGE).entries()) {
        const tr = element('tr', '', element('td', 'rx-sub', String(start + i + (type === 'list' ? 0 : 1))));
        for (const value of row) tr.append(element('td', '', value || text('""', 'rx-sub')));
        body.append(tr);
      }
      table.append(element('thead', '', heading), body);
      return box('rx-scroll', table);
    }

    function edit(before, ttlOnly) {
      if (!writable() || s.draft || (before && !TYPES.includes(before.type))) return;
      s.draft = newDraft(before, ttlOnly);
      inspect();
      pane.querySelector('input, textarea, select')?.focus();
    }

    function ttlFields(draft) {
      const options = [['persist', t('No expiration', 'Без срока')], ['expire', t('Expire after', 'Удалить через')]];
      if (draft.before && !draft.ttlOnly) options.unshift(['keep', t('Keep current TTL', 'Сохранить текущий TTL')]);
      const durationFields = box('rx-duration');
      const choice = select(t('Expiration', 'Срок действия'), options, draft.expiry, value => {
        draft.expiry = value;
        durationFields.hidden = value !== 'expire';
      });
      const amount = field('input', t('Duration', 'Интервал'), draft.amount, value => draft.amount = value);
      amount.inputMode = 'numeric';
      amount.placeholder = '60';
      const unit = select(t('Unit', 'Единица измерения'), [
        [1, t('ms', 'мс')], [1000, t('sec', 'сек')], [60000, t('min', 'мин')], [3600000, t('h', 'ч')], [86400000, t('d', 'дн')]
      ], draft.unit, value => draft.unit = Number(value));
      durationFields.append(amount, unit);
      durationFields.hidden = draft.expiry !== 'expire';
      return box('rx-ttl', text('TTL'), choice, durationFields);
    }

    function renderDraft() {
      const d = s.draft;
      const creating = d.before === null;
      const title = creating ? t('New key', 'Новый ключ') : d.ttlOnly ? t('Expiration', 'Срок действия') : t('Edit key', 'Изменить ключ');
      const cancel = () => { s.draft = null; inspect(); };
      const body = box('rx-form');
      if (creating) {
        const label = t('Key name', 'Имя ключа');
        const name = field('input', label, d.key, value => d.key = value);
        name.placeholder = label;
        body.append(box('rx-line', name, select(t('Type', 'Тип'), TYPES.map(tp => [tp, tp]), d.type, type => {
          d.type = type;
          if (!d.variants.has(type)) d.variants.set(type, [paired(type) ? ['', type === 'zset' ? '0' : ''] : ['']]);
          d.rows = d.variants.get(type);
          d.page = 0;
          renderDraft();
        })));
      } else {
        body.append(box('rx-line', text(d.type, 'rx-badge'), text(display(d.key), 'rx-keyname')));
      }
      body.append(ttlFields(d));
      if (!d.ttlOnly) {
        if (d.type === 'string') {
          const label = t('Value', 'Значение');
          const value = field('textarea', label, d.rows[0][0], v => d.rows[0][0] = v);
          value.className = 'rx-string';
          body.append(element('label', 'rx-string-label', label, value));
        } else {
          body.append(rowEditor(d));
        }
      }
      const error = box('rx-error');
      error.setAttribute('role', 'alert');
      const submit = () => {
        try {
          const { operation, args } = mutation(d);
          error.textContent = '';
          review(operation, args);
        } catch (e) {
          const errors = {
            invalid_key: t('Enter a key of 1–1,024 UTF-8 bytes.', 'Введите ключ длиной от 1 до 1024 байт UTF-8.'),
            invalid_ttl: t('Enter a positive integer duration up to 3,650 days.', 'Укажите целый положительный интервал до 3650 дней.'),
            invalid_score: t('Each score must be a finite number.', 'Вес каждого элемента должен быть конечным числом.'),
            duplicate_member: t('Duplicate fields or members are not allowed.', 'Поля и элементы не должны повторяться.')
          };
          error.textContent = errors[e.message] || api.message(e);
        }
      };
      pane.replaceChildren(box('rx-head', icon('key'), element('strong', '', title), space(),
        tool('close', t('Cancel', 'Отмена'), cancel)), body, error,
        box('rx-foot', space(), button(t('Cancel', 'Отмена'), t('Cancel', 'Отмена'), cancel),
          action('check', t('Review changes', 'Проверить изменения'), submit, 'primary')));
    }

    function rowEditor(d) {
      const labels = columns(d.type);
      const head = box('rx-cells', text('#'), ...labels.map(v => text(v)));
      const editor = box('rx-editor' + (paired(d.type) ? ' rx-paired' : ''), head);
      const start = d.page * PAGE;
      for (const [i, row] of d.rows.slice(start, start + PAGE).entries()) {
        const idx = start + i;
        const number = idx + (d.type === 'list' ? 0 : 1);
        const line = box('rx-cells', text(number, 'rx-sub'));
        row.forEach((value, col) => {
          const input = field(d.type === 'zset' && col === 1 ? 'input' : 'textarea',
            labels[col] + ' ' + number, value, v => row[col] = v);
          line.append(input);
        });
        const remove = tool('trash', t('Remove item', 'Удалить элемент') + ' ' + number, () => {
          d.rows.splice(idx, 1);
          d.page = Math.min(d.page, Math.floor((d.rows.length - 1) / PAGE));
          renderDraft();
        });
        remove.disabled = d.rows.length === 1;
        line.append(remove);
        editor.append(line);
      }
      const add = action('add', t('Add item', 'Добавить элемент'), () => {
        d.rows.push(paired(d.type) ? ['', d.type === 'zset' ? '0' : ''] : ['']);
        d.page = Math.floor((d.rows.length - 1) / PAGE);
        renderDraft();
        pane.querySelector('.rx-cells:last-of-type textarea')?.focus();
      });
      add.disabled = d.rows.length >= 1024;
      const foot = pager(d, d.rows.length, renderDraft);
      foot.prepend(add);
      return box('rx-editrows', editor, foot);
    }

    async function review(operation, args) {
      if (!writable()) return;
      await run(async () => {
        if (!await api.review(operation, args) || !alive()) return;
        s.draft = null;
        const deleted = operation === 'redis_delete';
        selectKey(deleted ? null : args.key);
        if (deleted) {
          s.batches = s.batches.map(batch => batch.filter(key => key !== args.key));
          s.keys = s.batches[s.batch] || [];
          renderList();
          inspect();
          return;
        }
        inspect();
        if (!args.before) {
          // A new key may fall outside the active SCAN pattern or batch. Do not invent a row.
          api.notice(t('Key created. Refresh to rescan this batch.', 'Ключ создан. Обновите список для повторного поиска.'));
        }
        try {
          await loadKey(args.key);
        } catch (error) {
          if (alive()) keyFailure(args.key, error);
        }
      });
    }

    function renderStats() {
      const refresh = () => run(async () => {
        const result = await api.rpc('redis_stats');
        if (!alive()) return;
        s.stats = result.stats;
        s.updated = new Date();
        renderStats();
      }, error => {
        if (!s.stats) showFailure(section, error, refresh);
        else api.error(error);
      });
      if (!s.stats) {
        section.replaceChildren(status('pulse', t('Reading server metrics…', 'Чтение показателей сервера…')));
        refresh();
        return;
      }
      const labels = [
        ['version', t('Redis version', 'Версия Redis')],
        ['database', t('Database', 'База данных')],
        ['keys', t('Keys in database', 'Ключи в базе данных')],
        ['usedMemory', t('Server memory, bytes', 'Память сервера, байт')],
        ['connectedClients', t('Connected clients', 'Подключённые клиенты')],
        ['opsPerSecond', t('Operations per second', 'Операций в секунду')],
        ['uptimeSeconds', t('Server uptime', 'Время работы сервера')]
      ];
      const details = element('dl', 'rx-metrics');
      for (const [key, label] of labels) {
        const value = s.stats[key];
        const formatted = typeof value !== 'number' ? String(value ?? '—')
          : key === 'uptimeSeconds' ? duration(value * 1000, t) : value.toLocaleString(t('en-US', 'ru-RU'));
        details.append(element('dt', '', label), element('dd', '', formatted));
      }
      const title = box('rx-head', icon('pulse', 18), element('strong', '', t('Redis server', 'Сервер Redis')), space(),
        tool('refresh', t('Refresh metrics', 'Обновить показатели'), refresh),
        tool('cloud-download', t('Export JSON', 'Экспорт JSON'), () => api.export('redis-stats.json', JSON.stringify(s.stats, null, 2))));
      section.replaceChildren(title, box('rx-scroll', details),
        box('rx-foot', icon('history', 15), t('Updated', 'Обновлено'), s.updated.toLocaleTimeString()));
    }

    root.replaceChildren(section);
    if (statsMode) {
      renderStats();
      return;
    }
    section.append(tools, box('rx-split', list, pane));
    controls();
    renderList();
    inspect();
    if (!s.keys && !s.draft) scan('0');
  }

  if (typeof window !== 'undefined') window.NexusRedis = { mount, reset, reviewValues };
  if (typeof module !== 'undefined') {
    module.exports = { rowsOf, valueOf, newDraft, mutation, duration, display, remember, initialState, reviewValues };
  }
})();
