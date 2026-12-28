// Main frame, isolated WKContentWorld. Expose only fixed read operations,
// selection and temporary presentation edits. Never evaluate page code, open
// files, read storage values or forward browser commands supplied by the site.
(() => {
  'use strict';
  const bridge = window.webkit?.messageHandlers?.horizonProbe;
  if (!bridge || window !== window.top) return;
  const documentId = String(performance.timeOrigin || Date.now());
  let enabled = false, picking = false, sequence = 0;
  const text = (s, n = 128) => typeof s === 'string'
    ? s.slice(0, n).replace(/[\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069\ud800-\udfff]/gu, ' ').trim() : '';
  const max = (v, cap = 1e9) => Number.isFinite(v) ? Math.min(cap, Math.max(0, Math.round(v))) : 0;
  function url(raw) {
    if (!raw || typeof raw !== 'string' || raw.length > 4096) return '';
    try {
      const u = new URL(raw, location.href);
      return /^https?:$/.test(u.protocol) ? text(u.origin + u.pathname, 320) : '';
    } catch { return ''; }
  }
  function send(type, data) {
    if (!enabled) return;
    const packet = {type, documentId, ...data};
    // Also bounded in native code. JS strings may contain multi-byte text.
    if (new TextEncoder().encode(JSON.stringify(packet)).byteLength < 46000) bridge.postMessage(packet);
  }

  // Keep small rings so opening tools after loading the page still works.
  // Only the inspector receives telemetry and only while tools are open.
  const logs = [], resources = [];
  let flushTimer, cursor = 0, logBudget = 48, logStart = performance.now();
  function flush() {
    clearTimeout(flushTimer);
    flushTimer = 0;
    if (!enabled) return;
    for (const [type, list, size] of [['network', resources, 18], ['console', logs, 9]]) {
      const fresh = list.filter(x => x.seq > cursor);
      for (let i = 0; i < fresh.length; i += size) send(type, {entries:fresh.slice(i, i + size)});
    }
    cursor = sequence;
  }
  function enqueue(list, entry, limit) {
    entry.seq = ++sequence;
    list.push(entry);
    if (list.length > limit) list.splice(0, list.length - limit);
    if (enabled && !flushTimer) flushTimer = setTimeout(flush, 160);
  }
  function log(level, message, source, line, column) {
    if (performance.now() - logStart > 1000) { logBudget = 48; logStart = performance.now(); }
    if (logBudget-- <= 0) return;
    const clean = text(message, 768)
      .replace(/https?:\/\/[^\s"']+/ig, raw => url(raw))
      .replace(/\b(Bearer|token|password|secret|api[_-]?key|authorization|cookie)[\s:=]+[^\s,;]+/ig, '$1 …');
    if (!clean) return;
    enqueue(logs, {level, text:clean, time:Date.now(), url:url(source), line:max(line), column:max(column)}, 108);
  }
  addEventListener('jde-horizon-console', e => {
    if (typeof e.detail !== 'string' || e.detail.length > 4096) return;
    try {
      const record = JSON.parse(e.detail);
      if (['debug','log','info','warn','error'].includes(record?.level)) log(record.level, record.text);
    } catch { /* Malformed page event. */ }
  });
  addEventListener('error', e => {
    if (e.target === window) log('error', e.message, e.filename, e.lineno, e.colno);
    else {
      const src = url(e.target?.currentSrc || e.target?.src || e.target?.href);
      if (src) log('error', '⚠ ' + src, src);
    }
  }, true);
  addEventListener('unhandledrejection', e => {
    let message;
    try {
      const reason = e.reason;
      message = typeof reason === 'string' ? reason : text(reason?.message);
    } catch { /* Page-defined errors may not be readable across worlds. */ }
    log('error', message || 'Unhandled Promise rejection');
  });

  const timing = e => {
    const name = url(e.name);
    if (!name) return;
    enqueue(resources, {
      url:name, kind:e.entryType === 'navigation' ? 'document' : text(e.initiatorType, 24),
      status:max(e.responseStatus, 599), bytes:max(e.transferSize || e.encodedBodySize, 1e12),
      start:max(e.startTime), duration:max(e.duration), protocol:text(e.nextHopProtocol, 24)
    }, 180);
  };
  try {
    const observer = new PerformanceObserver(list => list.getEntries().slice(-180).forEach(timing));
    observer.observe({entryTypes:['resource','navigation']});
  } catch {
    addEventListener('load', () => {
      for (const kind of ['navigation','resource']) performance.getEntriesByType(kind).slice(-180).forEach(timing);
    }, {once:true});
  }

  function storage() {
    const stores = {};
    for (const name of ['localStorage','sessionStorage']) {
      try {
        const store = window[name], keys = [];
        for (let i = 0; i < Math.min(32,store.length); i++) {
          const key = text(store.key(i), 72);
          keys.push(/[:@?=]|[a-z\d]{30,}/i.test(key) ? '••••' : key);
        }
        stores[name] = {keys, count:store.length};
      } catch { stores[name] = null; }
    }
    send('storage', {stores});
  }

  // Numeric paths are inert, independent of page-controlled id/class strings,
  // and work for selecting the matching element in the second viewport.
  const pathPattern = /^0(?:\.\d{1,6}){0,48}$/;
  let overlay, border, badge, selected, hovering, frame, treeTimer;
  function resolve(path) {
    if (typeof path !== 'string' || path.length > 200 || !pathPattern.test(path)) return null;
    let el = document.documentElement;
    for (const part of path.split('.').slice(1)) el = el?.children[Number(part)];
    return el && el !== overlay ? el : null;
  }
  function pathOf(el) {
    const parts = [];
    let budget = 8192;
    while (el && el !== document.documentElement && parts.length < 48) {
      const parent = el.parentElement;
      if (!parent) return '';
      let index = 0;
      for (let prev = el.previousElementSibling; prev; prev = prev.previousElementSibling) {
        if (--budget < 0) return '';
        index++;
      }
      parts.unshift(index);
      el = parent;
    }
    return el === document.documentElement ? ['0',...parts].join('.') : '';
  }
  function label(el) {
    const id = text(el.id, 32);
    const cls = text(el.classList.item(0), 32);
    return text(el.localName, 25) + (id ? '#' + id : cls ? '.' + cls : '');
  }
  function snapshot() {
    if (!enabled || !document.documentElement) return;
    const tree = [];
    function walk(el, path, depth) {
      if (el === overlay || tree.length >= 116 || path.length > 116) return;
      const branch = depth < 18 && !/^(head|script|style|svg|noscript)$/.test(el.localName) && el.childElementCount > 0;
      tree.push({path, label:label(el), branch});
      if (!branch) return;
      for (let i = 0; i < 116 && i < el.childElementCount && tree.length < 116; i++) {
        walk(el.children[i], path + '.' + i, depth + 1);
      }
    }
    walk(document.documentElement, '0', 0);
    send('tree', {tree});
  }
  function draw() {
    frame = 0;
    const el = hovering || selected;
    if (!enabled || !el?.isConnected || !document.documentElement) {
      overlay?.remove();
      return;
    }
    if (!overlay) {
      overlay = document.createElement('div');
      overlay.setAttribute('aria-hidden', 'true');
      const root = overlay.attachShadow({mode:'closed'});
      border = document.createElement('div');
      badge = document.createElement('span');
      root.append(border, badge);
      for (const [name,value] of Object.entries({all:'initial',position:'fixed',inset:'0','z-index':'2147483647','pointer-events':'none',display:'block'})) {
        overlay.style.setProperty(name, value, 'important');
      }
      Object.assign(border.style,{position:'absolute',outline:'2px solid #84caff',background:'#69b3fa42',pointerEvents:'none'});
      Object.assign(badge.style,{position:'absolute',background:'#bce1ff',color:'#14293e',font:'13px/1.3 ui-monospace,monospace',padding:'5px 8px',borderRadius:'6px',whiteSpace:'nowrap',overflow:'hidden',textOverflow:'ellipsis',maxWidth:'90vw',pointerEvents:'none'});
    }
    if (!overlay.isConnected) document.documentElement.append(overlay);
    const rect = el.getBoundingClientRect();
    const hidden = rect.width <= 0 || rect.height <= 0 || rect.bottom < 0 || rect.top > innerHeight || rect.right < 0 || rect.left > innerWidth;
    border.hidden = badge.hidden = hidden;
    if (hidden) return;
    Object.assign(border.style,{left:rect.left+'px',top:rect.top+'px',width:rect.width+'px',height:rect.height+'px'});
    badge.textContent = label(el) + ' · ' + max(rect.width) + ' × ' + max(rect.height);
    badge.style.left = Math.max(4, Math.min(innerWidth - badge.offsetWidth - 4, rect.left))+'px';
    badge.style.top = Math.max(4, Math.min(innerHeight - 34, rect.top - 35))+'px';
  }
  function schedule() {
    if (enabled && !frame && (selected || hovering || overlay?.isConnected)) frame = requestAnimationFrame(draw);
  }

  function origin(el) {
    // Source annotations emitted by local dev servers can point to components.
    // The UI and workbench independently validate every user-initiated jump.
    const marker = el.closest('[data-source-file],[data-source],[data-inspector-file]');
    if (marker) {
      const raw = text(marker.dataset.sourceFile || marker.dataset.source || marker.dataset.inspectorFile, 320);
      const parts = raw.match(/^(.+?)(?::(\d+))?(?::(\d+))?$/);
      const href = url(parts?.[1]);
      if (href && new URL(href).origin === location.origin) return {
        url:href, line:max(Number(parts[2] || marker.dataset.sourceLine || marker.dataset.inspectorLine)),
        column:max(Number(parts[3] || marker.dataset.sourceColumn || marker.dataset.inspectorColumn))
      };
    }
    return {url:url(location.href),line:0,column:0};
  }
  function styleSource(el) {
    let budget = 350;
    for (let i = document.styleSheets.length - 1; i >= 0 && budget > 0; i--) {
      const sheet = document.styleSheets[i];
      budget--;
      const href = url(sheet.href || sheet.ownerNode?.getAttribute('data-vite-dev-id'));
      if (!href || new URL(href).origin !== location.origin) continue;
      try {
        const rules = sheet.cssRules;
        for (let j = rules.length - 1; j >= 0 && budget-- > 0; j--) {
          const s = rules[j].selectorText;
          if (s && s.length < 200 && el.matches(s)) return href;
        }
      } catch { /* Cross-origin or unsupported rule. */ }
    }
    return '';
  }
  const properties = ['color','background-color','font-size','font-weight','line-height','letter-spacing','padding','margin','border-radius'];
  const edits = new Map();
  function edit(el, key, value) {
    if (!el?.style || !properties.includes(key)) return;
    const old = edits.get(el) || new Map();
    if (value === null) {
      const prior = old.get(key);
      if (prior && el.style.getPropertyValue(key) === prior.written) el.style.setProperty(key, prior.value, prior.priority);
      old.delete(key);
      if (!old.size) edits.delete(el);
      return;
    }
    if (typeof value !== 'string' || value.length > 64 || !CSS.supports(key,value)) return;
    const valid = key.endsWith('color')
      ? /^(#[0-9a-f]{3,8}|[a-z]+|(?:rgb|hsl)a?\([\d.,% /]+\))$/i
      : /^(-?[\d.]+(px|%|em|rem|vw|vh)?|normal|bold|auto)( (-?[\d.]+(px|%|em|rem|vw|vh)?|auto)){0,3}$/i;
    if (!valid.test(value) || (!edits.has(el) && edits.size >= 64)) return;
    if (!old.has(key)) old.set(key,{value:el.style.getPropertyValue(key),priority:el.style.getPropertyPriority(key)});
    el.style.setProperty(key, value, 'important');
    old.get(key).written = el.style.getPropertyValue(key);
    edits.set(el, old);
  }
  function select(el, reason) {
    const path = pathOf(el);
    if (!path || el === overlay) {
      if (reason === 'pick') send('cancel',{});
      return;
    }
    selected = el;
    hovering = null;
    if (reason === 'select') el.scrollIntoView({block:'nearest',inline:'nearest',behavior:'instant'});
    const style = getComputedStyle(el), rect = el.getBoundingClientRect();
    send('selected', {
      reason,path,label:label(el),width:max(rect.width),height:max(rect.height),
      source:origin(el),styleSource:styleSource(el),
      styles:Object.fromEntries(['font-family',...properties].map(k=>[k,text(style.getPropertyValue(k), 80)]))
    });
    schedule();
  }
  function cancelPick() {
    picking = false;
    hovering = null;
    schedule();
  }
  addEventListener('pointermove', e => {
    if (!picking || !e.isTrusted || !(e.target instanceof Element)) return;
    hovering = e.target;
    schedule();
  }, true);
  addEventListener('click', e => {
    if (!picking || !e.isTrusted || !(e.target instanceof Element)) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    cancelPick();
    select(e.target, 'pick');
  }, true);
  addEventListener('keydown', e => {
    if (!picking || !e.isTrusted || e.key !== 'Escape') return;
    e.preventDefault();
    e.stopImmediatePropagation();
    cancelPick();
    send('cancel', {});
  }, true);
  addEventListener('resize', schedule, {passive:true});
  addEventListener('scroll', schedule, {capture:true,passive:true});

  const changes = new MutationObserver(() => {
    if (!enabled || treeTimer) return;
    treeTimer = setTimeout(() => {
      treeTimer = 0;
      if (!enabled) return;
      snapshot();
      if (selected && !selected.isConnected) {
        selected = null;
        send('deselected',{});
      }
      schedule();
    }, 500);
  });
  function disable() {
    enabled = false;
    cancelPick();
    selected = null;
    changes.disconnect();
    clearTimeout(treeTimer);
    clearTimeout(flushTimer);
    cancelAnimationFrame(frame);
    frame = flushTimer = treeTimer = 0;
    overlay?.remove();
    for (const [el, map] of edits) for (const key of map.keys()) edit(el,key,null);
    edits.clear();
  }
  addEventListener('pagehide', disable);
  window.__jdeHorizonProbe = command => {
    if (!command || typeof command !== 'object') return;
    if (command.op === 'disable') { disable(); return; }
    if (command.op === 'enable') {
      if (!enabled) {
        enabled = true;
        cursor = 0;
        changes.observe(document,{subtree:true, childList:true});
      }
      snapshot();
      flush();
      storage();
      return;
    }
    if (!enabled) return;
    if (command.op === 'snapshot') { snapshot(); storage(); flush(); }
    if (command.op === 'storage') storage();
    if (command.op === 'pick') {
      cancelPick();
      picking = command.enabled === true;
    }
    if (command.op === 'select' || command.op === 'style') {
      const el = resolve(command.path);
      if (!el || (command.op === 'style' && el !== selected)) {
        selected = null;
        send('deselected',{});
        schedule();
        return;
      }
      if (command.op === 'style') edit(el,command.property,command.value);
      select(el,command.op);
    }
  };
})();
