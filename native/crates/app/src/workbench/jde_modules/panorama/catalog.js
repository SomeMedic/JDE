const glyphs = {
  'chevron-left': '',
  'chevron-right': '',
  'cloud-download': '',
  'sparkle': '',
  'check': '',
  'play': '',
  'database': '',
  'layers': '',
  'lock': '',
  'refresh': '',
  'search': '',
  'close': '',
  'circle-filled': '',
  'settings-gear': '',
  'pin': '',
  'pinned': '',
  'unpin': '',
  'ellipsis': '',
};
const info = [
  [
    '#88eed6',
    '#197e87',
    'Запросы к API',
    'REST, GraphQL, WebSocket и gRPC',
    'Отправляйте запросы, проверяйте ответы и сохраняйте коллекции рядом с кодом.',
  ],
  [
    '#ffaf8b',
    '#a54b39',
    'Git и GitHub',
    'Ветки, коммиты и сравнение версий',
    'Сравнивайте изменения, переключайте ветки и отправляйте коммиты на GitHub.',
  ],
  [
    '#c5acff',
    '#6341a9',
    'Базы данных SQL',
    'Запросы, таблицы и схемы связей',
    'Пишите SQL, изучайте связи между таблицами и проверяйте план запроса.',
  ],
  [
    '#f8aade',
    '#a03e87',
    'MongoDB и Redis',
    'Документы, коллекции и ключи',
    'Просматривайте коллекции MongoDB и редактируйте ключи Redis в одном месте.',
  ],
  [
    '#ffbf90',
    '#a35748',
    'Удалённые серверы',
    'SSH, SFTP и проброс портов',
    'Открывайте терминалы SSH, передавайте файлы и управляйте туннелями.',
  ],
  [
    '#90caff',
    '#2a69ab',
    'Контейнеры Docker',
    'Образы, логи и Compose',
    'Запускайте контейнеры, следите за ресурсами и читайте логи сервисов.',
  ],
  [
    '#ffda90',
    '#94601e',
    'Задачи и проекты',
    'Доски, циклы и приоритеты',
    'Планируйте работу на доске и связывайте задачи с изменениями в проекте.',
  ],
  [
    '#75e3fa',
    '#057994',
    'Встроенный браузер',
    'Сайты, адаптивность и инспектор',
    'Откройте сайт рядом с кодом и проверьте, как он выглядит на разных экранах.',
  ],
  [
    '#ffce97',
    '#92654c',
    'Просмотр документов',
    'PDF, DOC, DOCX и ODT',
    'Читайте PDF, DOC, DOCX и ODT рядом с кодом. Ищите по тексту и сохраняйте закладки.',
  ],
];
const nextIcon =
  '<svg viewBox="0 0 16 16" width="15" height="15" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" fill="none"><path d="M3 13L12.5 3.5M4 3.5H12.5V12"/></svg>';
const ru = document.documentElement.lang === 'ru';
const tr = (en, russian) => ru ? russian : en;
const english = [
  [
    'API requests',
    'REST, GraphQL, WebSocket and gRPC',
    'Send requests, inspect responses and keep your collections alongside your code.',
  ],
  [
    'Git and GitHub',
    'Branches, commits and diffs',
    'Compare changes, switch branches and push commits to GitHub.',
  ],
  [
    'SQL databases',
    'Queries, tables and relationships',
    'Write SQL, explore table relationships and inspect query plans.',
  ],
  [
    'MongoDB and Redis',
    'Documents, collections and keys',
    'Browse MongoDB collections and edit Redis keys in one place.',
  ],
  ['Remote servers', 'SSH, SFTP and port forwarding', 'Open SSH terminals, transfer files and manage tunnels.'],
  [
    'Docker containers',
    'Images, logs and Compose',
    'Run containers, track resources and inspect service logs.',
  ],
  [
    'Tasks and projects',
    'Boards, cycles and priorities',
    'Plan work on a board and link tasks to changes in your project.',
  ],
  [
    'Built-in browser',
    'Websites, responsive design and inspector',
    'Open a site alongside your code and test it at different screen sizes.',
  ],
  [
    'Document viewer',
    'PDF, DOC, DOCX and ODT',
    'Read PDF, DOC, DOCX and ODT alongside your code. Search text and bookmark pages.',
  ],
];
const items = art.map((assets, i) => {
  const [hue, base, ...russian] = info[i];
  const [role, list, desc] = tr(english[i], russian);
  return { ...assets, i, hue, base, role, list, desc };
});
const q = (s) => document.querySelector(s), qa = (s) => [...document.querySelectorAll(s)];
const I = (key, size = 20, cls = '') =>
  '<i aria-hidden="true" style="--size:' + size + 'px" class="ico ' + cls + '">' + glyphs[key] + '</i>';
const gap = '<span class="space"></span>';
const sty = (d) => 'style="--h:' + d.hue + ';--c:' + d.base + '"';
const labels = {
  open: tr('Open', 'Открыть'),
  install: tr('Install', 'Установить'),
  update: tr('Find Update', 'Найти обновление'),
  manage: tr('Manage', 'Управление'),
  unavailable: tr('Unavailable', 'Недоступно'),
};
function cta(d, large = false) {
  const on = d.action === 'open', unavailable = d.action === 'unavailable';
  const icon = d.action === 'install' ? I('cloud-download', 18) : '';
  const label = labels[d.action];
  return '<button data-action="' + d.i + '" class="cta ' + (on ? 'use' : 'get') + (large ? ' big' : '') +
    '" aria-label="' + label + ' ' + d.name + '" ' + (unavailable || busy ? 'disabled' : '') + '>' + icon +
    label + (on ? nextIcon : '') + '</button>';
}
function slide(i) {
  const d = items[i];
  return '<section class="headline" ' + sty(d) + '><div class="eyebrow">' + I('sparkle', 17) +
    tr('In the spotlight', 'В центре внимания') + '</div><div class="title">' + d.icon + '<h1>' + d.name +
    '</h1></div><p>' + d.desc + '</p><div class="row gap16">' + cta(d, true) +
    '<button class="more" data-info="' + i + '">' + tr('Details', 'Подробнее') + I('chevron-right', 16) +
    '</button></div></section>';
}
function card(d) {
  return '<article class="card" ' + sty(d) + ' data-card="' + d.i +
    '"><canvas width="590" height="224"></canvas><div class="sweep"></div>' + emblem(d.i) +
    '<div class="copy"><div class="title"><h2><button class="card-title" data-info="' + d.i + '" aria-label="' +
    d.name + ' · ' + tr('Details', 'Подробнее') + '">' + d.name + '</button></h2></div><p class="desc">' +
    d.role + '</p>' + cta(d) + '</div></article>';
}
function header() {
  const find = tr('Find a module', 'Найти модуль'), settings = tr('Manage Modules', 'Управление модулями');
  return '<div class="bar"><h1>' + tr('Modules', 'Модули') +
    '</h1><div class="filters" role="group" aria-label="' + tr('Show modules', 'Показать модули') + '">' +
    tr(['All', 'Installed', 'Available'], ['Все', 'Установлены', 'Доступны']).map((t, i) =>
      '<button data-filter="' + i + '">' + t + '<span class="counter"></span></button>'
    ).join('') + '</div>' + gap + '<div class="input">' + I('search', 18) + '<input aria-label="' + find +
    '" type="text" placeholder="' + find +
    '" autocomplete="off"><kbd class="shortcut">⌘ F</kbd><button data-clear aria-label="' +
    tr('Clear search', 'Сбросить поиск') + '" hidden>' + I('close', 18) +
    '</button></div><button data-settings aria-label="' + settings + '" title="' + settings + '">' +
    I('settings-gear', 21) + '</button></div>';
}
function pageNumber(i) {
  const visible = cards.filter((a) => a.visible);
  return String(visible.indexOf(cards[i]) + 1).padStart(2, '0') + ' <em>/</em> ' +
    String(visible.length).padStart(2, '0');
}
