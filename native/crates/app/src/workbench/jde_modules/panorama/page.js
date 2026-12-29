const host = acquireVsCodeApi();
const low = matchMedia('(prefers-reduced-motion: reduce)');
const still = () => low.matches || document.body.classList.contains('vscode-reduce-motion');
let reduced = still(), now = 0, last = 0, chosenAt = 0, previous = null, direction = 1;
let hover = -1, enteredAt = 0, dragX = 0, dragY = 0, mouseX = 0, mouseY = 0, dialog = null, sceneTime = 0;
let inventory, active = false, busy = false, filter = 0, selected = 8, started = false, ready = false;
let heroInView = true, frame = 0, prevTime = 0, awakeUntil = 0, idleTimer;
const main = q('main');
const post = (action, index) => host.postMessage({ action, index, inventory });

function layout(reset = false) {
  const query = q('input').value.trim().toLowerCase();
  const grid = q('.grid'), width = grid.clientWidth;
  const columns = width >= 935 ? 3 : width >= 580 ? 2 : 1, gutter = Math.min(18, width * .015);
  // Reserve three complete rows in a laptop window. Keep the same card scale
  // while filtering and allow scrolling once the controls would get cramped.
  const w = (width - gutter * (columns - 1)) / columns;
  const room = main.clientHeight - grid.offsetTop - parseFloat(getComputedStyle(main).paddingBottom);
  const fit = columns === 3 ? Math.floor((room - 2 * gutter - 1) / 3) : Infinity;
  const h = Math.max(125, Math.min(fit, Math.max(138, Math.min(179, w * .39))));
  let n = 0, first;
  over(-1);
  for (const a of cards) {
    const d = items[a.i];
    const visible = (!filter || d.installed === (filter === 1)) &&
      [d.name, d.role, d.list, d.desc, ...english[d.i], ...info[d.i].slice(2)].join(' ').toLowerCase().includes(
        query,
      );
    const X = visible ? (w + gutter) * (n % columns) : a.x,
      Y = visible ? (h + gutter) * Math.floor(n / columns) : a.y;
    a.el.inert = !visible;
    a.visible = visible;
    a.el.style.width = w + 'px';
    a.el.style.height = h + 'px';
    a.el.style.setProperty('--unit', Math.min(1, w / 445, h / 158));
    a.shift = {
      t: now - (reset ? 2 : 0),
      x: a.x,
      y: a.y,
      alpha: a.alpha,
      toX: X,
      toY: Y,
      toA: visible ? 1 : 0,
    };
    if (visible) {
      first ??= a.i;
      n++;
    }
  }
  grid.style.height = (n ? Math.ceil(n / columns) * (h + gutter) - gutter : 180) + 'px';
  q('.nothing').hidden = !!n;
  q('.nothing h2').textContent = query
    ? tr('No matching modules', 'Модуль не найден')
    : filter === 1
    ? tr('No installed modules', 'Нет установленных модулей')
    : tr('All modules installed', 'Все модули установлены');
  const count = items.filter((d) => d.installed).length;
  qa('[data-filter]').forEach((b, i) => {
    b.classList.toggle('sel', filter === i);
    b.setAttribute('aria-pressed', filter === i);
    b.querySelector('.counter').textContent = [items.length, count, items.length - count][i];
  });
  q('[data-clear]').hidden = !q('input').value;
  q('.shortcut').hidden = !!q('input').value;
  if (n && !cards[selected].visible) feature(first);
  q('.pager').hidden = n < 2;
  q('.pager span').innerHTML = pageNumber(selected);
  wake();
}
function showInfo(i) {
  if (dialog) return;
  over(-1);
  feature(i);
  const d = items[i], v = q('#veil');
  dialog = { i, start: now, closing: null, from: document.activeElement };
  v.hidden = false;
  v.innerHTML = '<section id="sheet" role="dialog" aria-modal="true" aria-label="' + d.name + '" ' + sty(d) +
    '>' + demo(i) + '<div class="inside"><div class="title">' + d.icon + '<h2>' + d.name +
    '</h2><small></small></div><p>' + d.desc + '</p><div class="row actions"><button id="replay">' +
    I('refresh', 16) + tr('Replay', 'Повторить') + '</button>' + gap +
    '<button id="pin"></button><button id="manage" aria-label="' + labels.manage + '" title="' + labels.manage +
    '">' + I('settings-gear', 19) + '</button>' + cta(d) + '</div></div><button class="close" aria-label="' +
    tr('Close', 'Закрыть') + '">' + I('close', 20) + '</button></section>';
  main.inert = true;
  updateDetails();
  q('.close').focus({ preventScroll: true });
  wake();
}
function updateDetails() {
  if (!dialog) return;
  const d = items[dialog.i];
  q('#sheet .title small').textContent = d.version ? 'v' + d.version : '';
  const pin = q('#pin');
  pin.hidden = q('#manage').hidden = d.action !== 'open';
  pin.setAttribute('aria-pressed', !!d.pinned);
  pin.innerHTML = I(d.pinned ? 'pinned' : 'pin', 17) +
    (d.pinned ? tr('Unpin', 'Открепить') : tr('Pin', 'Закрепить'));
}
function hideInfo(instant = false) {
  if (!dialog) return;
  if (dialog.closing === null) dialog.closing = now;
  if (instant || reduced || now - dialog.closing > .44) {
    q('#veil').hidden = true;
    q('#veil').replaceChildren();
    main.inert = false;
    const from = dialog.from;
    dialog = null;
    if (from?.isConnected) from.focus({ preventScroll: true });
  }
  wake();
}

function events() {
  q('input').addEventListener('input', () => layout());
  for (const a of cards) {
    const enter = () => {
      if (a.visible && !dialog) {
        over(a.i);
        if (reduced) feature(a.i);
        wake();
      }
    };
    a.el.addEventListener('pointerenter', enter);
    a.el.addEventListener('pointerleave', () => {
      if (hover === a.i) over(-1);
      wake();
    });
    a.el.addEventListener('focusin', enter);
    a.el.addEventListener('focusout', () => {
      if (hover === a.i) over(-1);
    });
    a.el.addEventListener('pointermove', (e) => {
      const r = a.el.getBoundingClientRect();
      a.tx = lim((e.clientX - r.left) / r.width);
      a.ty = lim((e.clientY - r.top) / r.height);
    });
  }
  main.addEventListener('pointermove', (e) => {
    mouseX = lim(e.clientX / Math.max(innerWidth, 1)) * 2 - 1;
    mouseY = lim(e.clientY / Math.max(innerHeight, 1)) * 2 - 1;
    wake();
  }, { passive: true });
  main.addEventListener('scroll', wake, { passive: true });
  document.addEventListener('click', (e) => {
    const b = e.target.closest('button');
    wake();
    if (b?.disabled) return;
    if (b?.hasAttribute('data-action')) {
      const d = items[+b.dataset.action];
      if (d.action === 'unavailable' || busy) return;
      hideInfo(true);
      post(d.action, d.i);
    } else if (dialog) {
      if (b?.id === 'replay') dialog.start = now;
      if (b?.id === 'pin') post('pin', dialog.i);
      if (b?.id === 'manage') {
        post('manage', dialog.i);
        hideInfo(true);
      }
      if (e.target === q('#veil') || b?.classList.contains('close')) hideInfo();
    } else if (b?.hasAttribute('data-settings')) post('settings');
    else if (b?.hasAttribute('data-filter')) {
      filter = +b.dataset.filter;
      layout();
    } else if (b?.hasAttribute('data-clear') || b?.hasAttribute('data-reset')) {
      if (b.hasAttribute('data-reset')) filter = 0;
      q('input').value = '';
      layout();
      q('input').focus();
    } else if (b?.hasAttribute('data-move')) browse(+b.dataset.move);
    else if (b?.hasAttribute('data-info')) showInfo(+b.dataset.info);
    else if (e.target.closest('[data-card]')) showInfo(+e.target.closest('[data-card]').dataset.card);
    else if (e.target.closest('.hero') && !e.target.closest('.pager')) showInfo(selected);
  });
  document.addEventListener('keydown', (e) => {
    wake();
    if (dialog) {
      if (e.key === 'Escape') {
        e.preventDefault();
        hideInfo();
      }
      if (e.key === 'Tab') {
        const buttons = qa('#sheet button:not([hidden]):not(:disabled)');
        const i = buttons.indexOf(document.activeElement);
        e.preventDefault();
        buttons[(i + (e.shiftKey ? -1 : 1) + buttons.length) % buttons.length].focus();
      }
      return;
    }
    if ((e.metaKey || e.ctrlKey) && e.code === 'KeyF') {
      e.preventDefault();
      q('input').focus();
      q('input').select();
      return;
    }
    if (e.key === 'Escape') {
      q('input').value = '';
      filter = 0;
      layout();
      q('input').blur();
    }
    if (e.target === q('input') || e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      e.preventDefault();
      browse(e.key === 'ArrowRight' ? 1 : -1);
      if (e.target.closest('#slides')) q('#slides .headline:last-child .more').focus({ preventScroll: true });
    }
  });
  function updateMotion() {
    if (reduced === still()) return;
    reduced = still();
    cards.forEach((a) => a.drawn = false);
    wake();
  }
  low.addEventListener('change', updateMotion);
  new MutationObserver(updateMotion).observe(document.body, { attributeFilter: ['class'] });
  document.addEventListener('visibilitychange', wake);
  new ResizeObserver(() => layout(true)).observe(main);
  const observer = new IntersectionObserver((entries) => {
    for (const e of entries) {
      if (e.target === hero) heroInView = e.isIntersecting;
      else cards[+e.target.dataset.card].inView = e.isIntersecting;
    }
    wake();
  });
  const hero = q('.hero');
  observer.observe(hero);
  cards.forEach((a) => observer.observe(a.el));
}
function wake() {
  if (!ready) return;
  if (!active || document.hidden) {
    cancelAnimationFrame(frame);
    clearTimeout(idleTimer);
    frame = prevTime = 0;
    return;
  }
  awakeUntil = performance.now() + 2000;
  if (!frame) {
    clearTimeout(idleTimer);
    frame = requestAnimationFrame(tick);
  }
}
function tick(time) {
  frame = 0;
  if (!active || document.hidden) return;
  const dt = prevTime ? Math.min(.12, (time - prevTime) / 1000) : 0;
  prevTime = time;
  step(now + dt);
  if (frame || reduced) return;
  if (time < awakeUntil) frame = requestAnimationFrame(tick);
  else {idleTimer = setTimeout(() => {
      frame = requestAnimationFrame(tick);
    }, 65);}
}
async function start() {
  started = true;
  main.innerHTML =
    '<div class="stage"><section class="hero"><canvas width="1820" height="350"></canvas><div id="slides"></div><div class="pager"><button data-move="-1" aria-label="' +
    tr('Previous', 'Назад') + '">' + I('chevron-left', 17) +
    '</button><span></span><button data-move="1" aria-label="' + tr('Next', 'Вперёд') + '">' +
    I('chevron-right', 17) + '</button></div></section></div>' + header() + '<div class="grid">' +
    items.map(card).join('') + '<div class="nothing" role="status" hidden>' + I('search', 38) +
    '<h2></h2><button data-reset>' + tr('Reset filters', 'Сбросить фильтры') + '</button></div></div>';
  cards = qa('.card').map((el, i) => ({
    el,
    i,
    cv: el.querySelector('canvas'),
    obj: el.querySelector('.object'),
    sweep: el.querySelector('.sweep'),
    x: 0,
    y: 0,
    alpha: 1,
    born: -100,
    v: 0,
    tx: .5,
    ty: .5,
    visible: true,
    inView: true,
    px: .5,
    py: .5,
    shift: null,
  }));
  feature(selected, 1, true);
  layout(true);
  events();
  await Promise.all([document.fonts.ready, prepareArt()]);
  ready = true;
  main.classList.add('ready');
  wake();
}
globalThis.addEventListener('message', ({ data }) => {
  if (data?.kind !== 'panorama' || data.entries?.length !== items.length) return;
  const changed = inventory !== data.inventory;
  inventory = data.inventory;
  active = data.active;
  busy = data.busy;
  data.entries.forEach((entry, i) => Object.assign(items[i], entry));
  if (!started) {
    start();
    return;
  }
  for (const b of qa('[data-action]')) {
    const d = items[+b.dataset.action];
    if (changed) b.outerHTML = cta(d, b.classList.contains('big'));
    else b.disabled = busy || d.action === 'unavailable';
  }
  updateDetails();
  if (changed) layout();
  wake();
});
post('ready');
