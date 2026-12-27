// A tab owns its terminal, PTY and pending keystrokes across workbench view changes.
const remoteTerm = (() => {
  'use strict';
  const tabs = new Map(), active = new Map(), pending = new Set();
  const encoder = new TextEncoder();
  let selected, terminalRoot, fullPorts, portRevision = 0, serial = 0, collapsed = false;
  let modal, themeObserver;
  const text = (en, ru) => P.t(en, ru);
  const el = (...args) => P.el(...args);
  const button = (...args) => P.button(...args);
  const tool = (icon, title, run) => button(icon, '', title, run, 'tool');
  const same = token => !!token && token === P.token();
  const live = tab => !!tab && tabs.get(tab.id) === tab && same(tab.token) && !tab.exited;
  const fail = code => { throw new Error(code); };
  const requireSession = token => { if (!same(token)) fail('ssh_disconnected'); };
  const length = value => encoder.encode(value).length;
  const validText = (s, max) => !!s.trim() && length(s) <= max && !/[\u0000-\u001f\u007f-\u009f]/.test(s);
  const decode = data => Uint8Array.from(atob(data), c => c.charCodeAt(0));
  function packets(bytes) {
    const chunks = [];
    for (let i = 0; i < bytes.length; i += 16384) {
      chunks.push(btoa(String.fromCharCode(...bytes.subarray(i, i + 16384))));
    }
    return chunks;
  }
  function checkPaste(value) {
    if (!value || length(value) > 96 * 1024 || /[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]/.test(value)) return 'reject';
    return /[\r\n\u2028\u2029]/.test(value) ? 'review' : 'paste';
  }
  function localPort(v, auto = false) {
    return /^\d{1,5}$/.test(v) && Number(v) <= 65535 && (auto || Number(v) > 0);
  }
  function validForward(f) {
    return validText(f.name, 96) && /^[a-zA-Z0-9._:%-]{1,255}$/.test(f.host)
      && localPort(f.port) && localPort(f.localPort, true);
  }
  function fitDimensions(width, height, cellWidth, cellHeight) {
    if (!(width > 0 && height > 0 && cellWidth > 0 && cellHeight > 0)) return null;
    const dimension = (n, min) => Math.min(1024, Math.max(min, Math.floor(n)));
    return [dimension((width - 14) / cellWidth, 2), dimension(height / cellHeight, 1)];
  }
  if (typeof module !== 'undefined' && module.exports) {
    module.exports = {packets, decode, checkPaste, validForward, validText, fitDimensions};
  }

  // Serialize input. A delayed write from an old tab cannot reach the next server.
  async function send(tab, bytes) {
    if (!live(tab) || !tab.ready) return;
    const batch = packets(bytes);
    const size = batch.reduce((total, data) => total + data.length, 0);
    if (batch.length + tab.queue.length > 512 || tab.queuedBytes + size > 352 * 1024) fail('limit_exceeded');
    tab.queuedBytes += size;
    tab.queue.push(...batch);
    if (tab.writing) return;
    tab.writing = true;
    try {
      while (tab.queue.length && live(tab)) {
        const data = tab.queue.shift();
        tab.queuedBytes -= data.length;
        await P.call('shell_input', {id: tab.id, data});
      }
    } catch (error) {
      tab.queue.length = 0;
      tab.queuedBytes = 0;
      if (live(tab)) throw error;
    } finally {
      tab.writing = false;
    }
  }

  async function paste(tab, value) {
    if (!live(tab) || !tab.ready || tab.id !== selected) return;
    const policy = checkPaste(value);
    if (policy === 'reject') {
      P.toast(text('Paste blocked. Check control characters and size (96 KiB).',
        'Вставка заблокирована. Проверьте управляющие символы и размер (96 КиБ).'));
      return;
    }
    if (policy === 'review' && !(await P.confirm(
      text('Paste multiple lines into ', 'Вставить несколько строк на ') + tab.endpoint + '?',
      text('A line break may run a command.\n\n', 'Перенос строки может выполнить команду.\n\n') + value,
      text('Paste', 'Вставить'), true))) return;
    if (!live(tab) || selected !== tab.id || !tab.panel.isConnected) return;
    tab.term.paste(value);
    tab.term.focus();
  }

  function colors() {
    const styles = getComputedStyle(document.body);
    const color = (name, fallback) => styles.getPropertyValue('--' + name).trim() || fallback;
    return {
      background: color('well', '#222838'), foreground: color('ink', '#dde5f4'),
      cursor: color('mint', '#94efd2'), cursorAccent: color('well', '#222838'),
      selectionBackground: '#6799cf70', red: color('red', '#ff9ba9'), green: color('mint', '#94efd2'),
      yellow: color('amber', '#ffc66a'), blue: color('blue', '#86c5fa'), magenta: color('lavender', '#caa6fe'),
      cyan: color('blue', '#86c5fa')
    };
  }
  function fit(tab) {
    if (!live(tab) || selected !== tab.id || !tab.panel.isConnected) return;
    const {term, panel} = tab;
    const screen = panel.querySelector('.xterm-screen')?.getBoundingClientRect();
    if (!screen) return;
    // Use the actual xterm renderer cell metrics, including its font rounding.
    const size = fitDimensions(panel.clientWidth, panel.clientHeight, screen.width / term.cols, screen.height / term.rows);
    if (!size) return;
    const [cols, rows] = size;
    if (cols !== term.cols || rows !== term.rows) term.resize(cols, rows);
    if (!tab.ready || tab.size === size.join(',')) return;
    clearTimeout(tab.resize);
    tab.resize = setTimeout(async () => {
      if (!live(tab)) return;
      try {
        await P.call('shell_resize', {id: tab.id, cols: term.cols, rows: term.rows});
        tab.size = size.join(',');
      } catch (err) {
        if (live(tab)) P.error(err);
      }
    }, 90);
  }
  function configure(tab) {
    const {term, panel} = tab;
    // Never let a peer set the local clipboard or present executable hyperlinks.
    for (const code of [52, 8]) term.parser.registerOscHandler(code, () => true);
    panel.addEventListener('paste', e => {
      e.preventDefault();
      e.stopImmediatePropagation();
      const data = e.clipboardData?.getData('text/plain');
      if (data) paste(tab, data).catch(P.error);
    }, true);
    term.onData(data => send(tab, encoder.encode(data)).catch(P.error));
    term.onBinary(data => send(tab, Uint8Array.from(data, c => c.charCodeAt(0))).catch(P.error));
    term.open(panel);
    tab.observer = new ResizeObserver(() => fit(tab));
    tab.observer.observe(panel);
    if (!themeObserver) {
      themeObserver = new MutationObserver(() => {
        const theme = colors();
        for (const item of tabs.values()) item.term.options.theme = theme;
      });
      for (const node of [document.documentElement, document.body]) {
        themeObserver.observe(node, {attributes: true, attributeFilter: ['class', 'style', 'data-theme']});
      }
    }
    document.fonts?.ready.then(() => fit(tab));
  }

  function discard(tab) {
    tabs.delete(tab.id);
    tab.queue.length = 0;
    clearTimeout(tab.resize);
    tab.observer?.disconnect();
    tab.term.dispose();
    tab.panel.remove();
    if (tab.id === selected) selected = [...tabs.keys()].at(-1);
  }
  async function close(tab) {
    if (!tab.exited && !(await P.confirm(text('Close terminal?', 'Закрыть терминал?'),
      tab.endpoint + ' · ' + text('Running processes may stop.', 'Запущенные процессы могут завершиться.'),
      text('Close', 'Закрыть'), true))) return;
    if (live(tab)) await P.call('shell_close', {id: tab.id});
    if (tabs.has(tab.id)) discard(tab);
    drawTabs();
  }

  function drawTabs() {
    if (!terminalRoot?.isConnected) return;
    const rail = terminalRoot.querySelector('.pt-rail'), stage = terminalRoot.querySelector('.pt-stage');
    rail.replaceChildren();
    for (const tab of tabs.values()) {
      const choice = button('terminal', tab.name + (tab.exited ? text(' · Ended', ' · Завершён') : ''),
        tab.endpoint, () => { selected = tab.id; drawTabs(); }, 'pt-choice');
      choice.setAttribute('aria-pressed', String(selected === tab.id));
      rail.append(el('div', 'row pt-tab' + (tab.id === selected ? ' current' : ''),
        choice, tool('close', text('Close ', 'Закрыть ') + tab.name, () => close(tab))));
    }
    rail.append(tool('plus', text('New terminal', 'Новый терминал'), () => open()));
    const tab = tabs.get(selected);
    const bar = terminalRoot.querySelector('.pt-info');
    const os = P.stats()?.os;
    bar.replaceChildren(...[
      os ? el('span', 'muted pt-os', os) : null,
      el('strong', '', tab?.endpoint || P.host()?.user + '@' + P.host()?.host),
      tab?.cwd ? el('span', 'pt-cwd', tab.cwd) : null
    ].filter(Boolean));
    if (!tab) {
      stage.replaceChildren(el('div', 'pt-start', button('terminal', text('Open terminal', 'Открыть терминал'),
        '', () => open(), 'primary')));
      return;
    }
    if (stage.firstChild !== tab.panel) stage.replaceChildren(tab.panel);
    rail.querySelector('.current')?.scrollIntoView({block:'nearest', inline:'nearest'});
    if (tab.ready) {
      fit(tab);
      tab.term.focus();
    }
  }

  async function open(cwd = '') {
    const token = P.token();
    requireSession(token);
    const server = P.host();
    if (tabs.size >= 8) fail('limit_exceeded');
    const name = text('Terminal ', 'Терминал ') + ++serial;
    const term = new Terminal({
      cursorStyle:'block', cursorBlink:true, cursorInactiveStyle:'outline', fontSize:14, lineHeight:1.32,
      fontFamily:getComputedStyle(document.body).getPropertyValue('--mono').trim() || 'monospace',
      scrollback:5000, theme:colors(), cols:80, rows:24, logLevel:'off', disableStdin:true
    });
    const tab = {
      term, name, id:P.id(), token, cwd, endpoint:server.user + '@' + server.host,
      panel:el('div', 'pt-screen'), queue:[], queuedBytes:0, exited:false, ready:false
    };
    tabs.set(tab.id, tab);
    selected = tab.id;
    try {
      drawTabs();
      configure(tab);
      fit(tab);
      tab.size = [term.cols, term.rows].join(',');
      await P.call('shell_open', {id:tab.id, cwd, cols:term.cols, rows:term.rows});
      if (live(tab)) {
        tab.ready = true;
        term.options.disableStdin = false;
        fit(tab);
        if (selected === tab.id && tab.panel.isConnected) term.focus();
      }
      return tab;
    } catch (err) {
      if (tabs.has(tab.id)) discard(tab);
      drawTabs();
      throw err;
    }
  }

  function event(data) {
    const tab = tabs.get(data.id);
    if (!live(tab) || data.session !== tab.token) return;
    if (data.kind === 'output') tab.term.write(decode(data.data));
    if (data.kind === 'exit') {
      tab.exited = true;
      tab.term.options.disableStdin = true;
      drawTabs();
    }
  }
  async function favorite(item) {
    const token = P.token();
    requireSession(token);
    if (!validText(item.command, 2048)) fail('invalid_request');
    const command = item.command;
    const s = P.host();
    const run = await P.confirm(text('Run in a new terminal?', 'Выполнить в новом терминале?'),
      s.user + '@' + s.host + ':' + s.port + '\n\n' + command, text('Run', 'Выполнить'), true);
    if (!run) return;
    requireSession(token);
    P.view('terminal');
    const tab = await open();
    if (live(tab)) await send(tab, encoder.encode(command + '\r'));
  }

  function dismiss() {
    if (modal?.open) modal.close();
    modal?.remove();
    modal = null;
  }
  function dialog(title, body) {
    dismiss();
    const label = el('h2', 'grow', title);
    label.id = 'pt-modal-title';
    modal = el('dialog', 'pt-modal', el('div','row pt-modal-head', label,
      tool('close', text('Close', 'Закрыть'), dismiss)), body);
    modal.setAttribute('aria-labelledby', label.id);
    const element = modal;
    element.addEventListener('close', () => {
      if (element === modal) modal = null;
      element.remove();
    });
    document.body.append(element);
    element.showModal();
    (element.querySelector('input') || element.querySelector('button'))?.focus();
  }

  // Edits remain local to this form. A stale form can never patch a different server.
  function edit(kind, item) {
    const token = P.token(), server = P.host();
    requireSession(token);
    const isPort = kind === 'forwards';
    const title = isPort
      ? (item ? text('Edit port', 'Изменить порт') : text('Add port', 'Добавить порт'))
      : (item ? text('Edit command', 'Изменить команду') : text('Add command', 'Добавить команду'));
    const controls = {};
    function field(key, caption, value, max, min) {
      const input = el('input', '');
      input.value = String(value ?? '');
      input.required = true;
      input.autocomplete = 'off';
      input.spellcheck = false;
      input.maxLength = max;
      if (min !== undefined) {
        input.type = 'number';
        input.min = min;
        input.max = 65535;
      }
      controls[key] = input;
      return el('label', 'pt-field', caption, input);
    }
    const start = el('input', '');
    start.type = 'checkbox';
    start.checked = !item;
    const warning = el('span', 'pt-warning');
    warning.setAttribute('role','alert');
    const submit = el('button','primary', text('Save', 'Сохранить'));
    submit.type = 'submit';
    const cancel = button('', text('Cancel','Отмена'), '', dismiss);
    cancel.type = 'button';
    const form = el('form', 'pt-form',
      el('span','muted', server.user + '@' + server.host),
      field('name', text('Name', 'Название'), item?.name, isPort ? 96 : 100));
    if (isPort) {
      form.append(
        field('localPort', text('Local port · 0 for automatic', 'Локальный порт · 0 для автовыбора'), item?.localPort ?? 0, 5, 0),
        el('div','pt-target',
          field('host', text('Host from SSH server', 'Адрес со стороны сервера'), item?.host ?? '127.0.0.1', 255),
          field('port', text('Port', 'Порт'), item?.port, 5, 1)),
        el('label','row', start, text('Start after saving', 'Включить после сохранения')));
    } else {
      form.append(
        field('command', text('Command', 'Команда'), item?.command, 2048),
        el('small','muted', text('Saved as plain text. Never include passwords or keys.',
          'Команды хранятся открытым текстом. Не добавляйте пароли и ключи.')));
    }
    form.append(warning,el('div','row pt-actions', cancel,submit));
    form.addEventListener('submit', async e => {
      e.preventDefault();
      if (submit.disabled) return;
      submit.disabled = true;
      try {
        requireSession(token);
        const data = Object.fromEntries(Object.entries(controls).map(([k,i]) => [k, i.value.trim()]));
        if (isPort) {
          if (!validForward(data)) fail('invalid_request');
          data.id = item?.id || P.id();
          data.port = Number(data.port);
          data.localPort = Number(data.localPort);
        } else if (!validText(data.name, 100) || !validText(data.command, 2048)) {
          fail('invalid_request');
        }
        const list = [...P.host()[kind]];
        if (item) {
          const index = list.findIndex(x => isPort ? x.id === item.id : x.name === item.name && x.command === item.command);
          if (index < 0 || (isPort && active.has(item.id))) fail('invalid_request');
          list[index] = data;
        } else {
          if (list.length >= (isPort ? 16 : 24)) fail('limit_exceeded');
          list.push(data);
        }
        await P.save({[kind]:list});
        if (!same(token) || !form.isConnected) return;
        dismiss();
        if (!isPort) return favorites();
        drawPorts();
        if (start.checked) await toggle(data);
      } catch (err) {
        if (err.message === 'invalid_request' && form.isConnected) {
          warning.textContent = text('Check the values and their length.', 'Проверьте значения и длину полей.');
        } else P.error(err);
      } finally {
        submit.disabled = false;
      }
    });
    dialog(title, form);
  }

  async function remove(kind, index) {
    const token = P.token(), server = P.host();
    const item = server[kind][index];
    if (!item || (kind === 'forwards' && active.has(item.id))) return;
    if (!(await P.confirm(text('Remove preset?', 'Удалить запись?'), item.name,
      text('Remove', 'Удалить'), true))) return;
    requireSession(token);
    if (server !== P.host()) fail('invalid_request');
    await P.save({[kind]:server[kind].filter((_,i) => i !== index)});
    if (!same(token)) return;
    if (kind === 'forwards') drawPorts();
    else favorites();
  }

  function favorites() {
    const body = el('div','pt-saved');
    for (const [i,item] of P.host().favorites.entries()) {
      const play = button('play', item.name, item.command, () => { dismiss(); return favorite(item); }, 'pt-run');
      body.append(el('div','row pt-saved-item',
        el('div','grow',play,el('code','muted',item.command)),
        tool('edit',text('Edit command','Изменить команду'), () => edit('favorites',item)),
        tool('trash',text('Remove command','Удалить команду'), () => { dismiss(); return remove('favorites',i); })));
    }
    body.append(button('plus',text('Add command','Добавить команду'),'', () => edit('favorites'), 'pt-add'));
    dialog(text('Favorite commands','Избранные команды'),body);
  }

  async function toggle(item) {
    const token = P.token();
    requireSession(token);
    if (pending.has(item.id)) return;
    pending.add(item.id);
    portRevision++;
    drawPorts();
    try {
      if (active.has(item.id)) {
        await P.call('forward_stop', {id:item.id});
        if (same(token)) active.delete(item.id);
      } else {
        const result = await P.call('forward_start', item);
        if (same(token)) active.set(item.id, result);
      }
    } finally {
      if (same(token)) {
        pending.delete(item.id);
        drawPorts();
      }
    }
  }
  async function refreshPorts() {
    const token = P.token(), revision = ++portRevision;
    if (!token || pending.size) return;
    try {
      const running = await P.call('forwards');
      if (same(token) && revision === portRevision) {
        active.clear();
        for (const item of running) active.set(item.id,item);
        drawPorts();
      }
    } catch (err) {
      if (same(token)) P.error(err);
    }
  }
  function portRow(item, index, compact) {
    const running = active.get(item.id), busy = pending.has(item.id);
    const port = running?.localPort || item.localPort;
    const origin = '127.0.0.1:' + (port || text('auto','авто'));
    const target = (item.host.includes(':') ? '[' + item.host + ']' : item.host) + ':' + item.port;
    const state = button('', '', item.name, () => toggle(item), 'pt-switch');
    state.dataset.port = item.id;
    state.setAttribute('role','switch');
    state.setAttribute('aria-checked', String(!!running));
    state.setAttribute('aria-label', item.name);
    state.setAttribute('aria-disabled', String(busy));
    state.setAttribute('aria-busy', String(busy));
    const copy = button('', text('Copy', 'Копировать'), text('Copy local address', 'Копировать локальный адрес'),
      () => P.copy(origin), 'pt-copy');
    copy.disabled = !running || busy;
    const name = el('strong','pt-port-name',item.name);
    name.title = item.name;
    const line = el('div','pt-forward',
      el('div','row pt-port-title',state,name),
      el('div','row pt-route',el('code','',origin),P.icon('arrow-right'),el('code','',target)),copy);
    if (!compact) {
      const modify = tool('edit',text('Edit port', 'Изменить порт'), () => edit('forwards',item));
      const erase = tool('trash',text('Remove port', 'Удалить порт'), () => remove('forwards',index));
      if (running || busy) {
        modify.disabled = erase.disabled = true;
        modify.title = erase.title = text('Stop forwarding first', 'Сначала отключите проброс');
      }
      line.append(el('div','row',modify,erase));
    }
    return line;
  }
  function drawPorts() {
    const host = P.host();
    if (!host) return;
    const compactRoot = terminalRoot?.querySelector('.pt-dock');
    for (const root of [compactRoot, fullPorts]) {
      if (!root?.isConnected) continue;
      const focused = root.contains(document.activeElement) ? document.activeElement?.dataset?.port : '';
      const top = root.querySelector('.pt-port-list')?.scrollTop || 0;
      const compact = root === compactRoot;
      const title = text('Port forwarding','Проброс портов');
      const caption = compact ? button(collapsed ? 'chevron-right' : 'chevron-down',
        title, '', () => { collapsed = !collapsed; drawPorts(); }, 'pt-fold') : el('h2','',title);
      if (compact) caption.setAttribute('aria-expanded',String(!collapsed));
      const head = el('div','row pt-port-head',caption,el('span','grow'));
      if (compact) head.append(tool('link', text('Manage ports','Управление портами'), () => P.view('ports')));
      head.append(button('plus',text('Add port','Добавить порт'),'', () => edit('forwards'),'pt-add'));
      const rows = el('div','pt-port-list');
      for (const [i,fwd] of host.forwards.entries()) rows.append(portRow(fwd,i,compact));
      if (!compact && !host.forwards.length) rows.append(el('div','pt-port-empty',
        P.icon('link'), el('span','',text('Forward the first port to access a remote service from this Mac.',
          'Добавьте порт, чтобы открыть удалённый сервис на этом Mac.'))));
      if (compact) {
        root.replaceChildren(head);
        if (!collapsed && host.forwards.length) root.append(rows);
      } else {
        root.replaceChildren(head,el('div','row muted pt-server', P.icon('server'),
          host.user + '@' + host.host,' · ',text('Local listeners bind to 127.0.0.1 only.', 'Локальные порты доступны только на 127.0.0.1.')),rows);
      }
      rows.scrollTop = top;
      if (focused) [...rows.querySelectorAll('.pt-switch')].find(s => s.dataset.port === focused)?.focus({preventScroll:true});
    }
  }
  function render(root) {
    const title = text('Favorite commands', 'Избранные команды');
    terminalRoot = el('div','pt-terminal',
      el('div','row pt-toolbar',el('div','row grow pt-rail'),tool('star', title, favorites)),
      el('div','row pt-info'), el('div','pt-stage'),el('div','pt-dock'));
    root.replaceChildren(terminalRoot);
    drawTabs();
    drawPorts();
    refreshPorts();
  }
  function ports(root) {
    fullPorts = el('div','pt-ports');
    root.replaceChildren(fullPorts);
    drawPorts();
    refreshPorts();
  }
  function reset() {
    dismiss();
    for (const tab of tabs.values()) discard(tab);
    active.clear();
    pending.clear();
    themeObserver?.disconnect();
    themeObserver = null;
    portRevision++;
    serial = 0;
    terminalRoot = fullPorts = selected = null;
  }
  return {render, ports, open, event, favorite, reset, count:() => tabs.size};
})();
