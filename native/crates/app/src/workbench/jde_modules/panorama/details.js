function demo(i) {
  const d = items[i], route = '<b class="verb">GET</b> <span class="mono">/api/v1/planets</span>';
  const code = (s) => '<div class="mono mc">' + s + '</div>';
  const tick = I('check', 15),
    dot = '<span class="dot lit mint"></span>',
    blue = (s) => '<span class="sky">' + s + '</span>',
    purple = (s) => '<span class="violet">' + s + '</span>',
    green = (s) => '<span class="mint">' + s + '</span>';
  const screens = [
    '<div class="route">' + route + gap + '<span class="send">' + I('play', 14) + ' ' +
    tr('Send', 'Отправить') + '</span></div><div class="result"><span class="mint">200 OK</span> &nbsp; 42 ' +
    tr('ms', 'мс') + ' &nbsp; · &nbsp; 1,2 ' + tr('KB', 'КБ') + '</div>' +
    code(
      '{ ' + purple('"name"') + ' : ' + green('"Saturn"') + ', ' + purple('"id"') +
        ' : <span class="peach">6</span> }',
    ),
    '<svg class="treeGraph" width="70" height="129" viewBox="0 0 70 129"><path d="M16 0V129M16 14C16 35 49 26 49 45V68Q49 86 16 92" stroke="#ee9a7e" stroke-width="2.6" fill="none"/><path d="M16 0V129" stroke="#a4e9da" stroke-width="2.6"/><circle cx="16" cy="14" r="6" fill="#a4e9da"/><circle cx="49" cy="45" r="6" fill="#ee9a7e"/><circle cx="49" cy="70" r="6" fill="#ee9a7e"/><circle cx="16" cy="92" r="6" fill="#a4e9da"/><path class="trace" d="M16 92Q49 86 49 68V45C49 26 16 35 16 14" stroke="#fff" stroke-width="3" fill="none" stroke-dasharray="16 120"/></svg><div class="commits"><div><b class="branch">main</b> ' +
    tr('Merge branch', 'Объединить ветку') + '</div><div><b class="branch coral">orbit</b> ' +
    tr('Add rings', 'Добавить кольца') + '</div><div>' + tr('Adjust orbit', 'Уточнить орбиту') + '</div><div>' +
    tr('Update scene', 'Обновить сцену') + '</div></div>',
    code(purple('SELECT') + ' name, moons ' + purple('FROM') + ' planets') +
    '<div class="table"><div>#</div><b>name</b><b>moons</b><span>1</span><span>Mercury</span><span>0</span><span>2</span><span>Earth</span><span>1</span><span>3</span><span>Mars</span><span>2</span></div>',
    '<div class="route">' + I('database', 16, 'mint') + ' atlas ' + I('chevron-right', 12) +
    ' <b>planets</b></div>' +
    code(
      ' {<br> &nbsp; ' + blue('"name"') + ': ' + green('"Venus"') + ',<br> &nbsp; ' + blue('"rings"') + ': ' +
        purple('false') + '<br> }',
    ),
    '<div class="route">' + dot + ' atlas.dev ' + gap + 'SSH &nbsp;·&nbsp; 22</div>' +
    code(
      green('atlas') + ' ~ ' + purple('❯') + ' ls -la<br>' + blue('docs/&nbsp;&nbsp; src/&nbsp;&nbsp; tests/') +
        '<br>' + green('atlas') + ' ~ ' + purple('❯') + ' cargo run<span class="caret"></span>',
    ),
    '<div class="route">' + I('layers', 17, 'sky') + ' <b>atlas</b>' + gap +
    green('3 ' + tr('running', 'запущено')) + '</div>' +
    ['web', 'api', 'redis'].map((a, n) =>
      '<div class="svc">' + dot + a + gap + '<div class="sparkbar">' + Array.from({ length: 20 }, (_, j) =>
        '<em style="height:' + (2 + Math.abs(Math.sin(j * .34 + n * 4) * Math.cos(.8 * j)) * 14) +
        'px;animation-delay:-' + j * .1 + 's"></em>').join('') +
      '</div><code>' + [5173, 8080, 6379][n] + '</code></div>'
    ).join(''),
    '<div class="board">' +
    [tr('In progress', 'В работе'), tr('Review', 'Проверка'), tr('Done', 'Готово')].map((x, k) =>
      '<div>' + x + '<div class="issue">' +
      [tr('Orbits', 'Орбиты'), tr('Search', 'Поиск'), tr('Scene', 'Сцена')][k] + '<br>' +
      I(k === 2 ? 'check' : 'circle-filled', 13, k === 2 ? 'mint' : 'peach') + ' <small>AT–' + [12, 9, 8][k] +
      '</small></div></div>'
    ).join('') + '</div>',
    '<div class="route">' + I('lock', 14) + ' localhost:5173' + gap + I('refresh', 14) +
    '</div><div class="browserhero" style="background-image:linear-gradient(90deg,#141938,transparent),url(' +
    items[2].demo + ')">Atlas <sup>✧</sup><p>Explore our solar system</p><b>Start exploring →</b></div>',
    '<div class="book"><div style="background-image:url(' + items[8].demo + ')"><small>' +
    tr('ATLAS', 'АТЛАС') + ' &nbsp;·&nbsp; ' + tr('PLANETS', 'ПЛАНЕТЫ') + '</small><div>' +
    tr('Saturn', 'Сатурн') + '</div></div><div><b>' + tr('The rings of Saturn', 'Кольца Сатурна') + '</b><p>' +
    tr('The rings consist of ice and dust', 'Кольца состоят из частиц льда и пыли') + '. ' +
    tr('Even a small telescope can reveal them', 'Их можно увидеть даже в небольшой телескоп') +
    '.</p></div></div>',
  ];
  return '<div class="demoart ex' + i +
    '" aria-hidden="true"><div class="contours"></div><div class="snippet"><div class="demohead">' + d.icon +
    [
      tr('Collection', 'Коллекция') + ' API',
      tr('Change history', 'История изменений'),
      tr('Editor', 'Редактор') + ' SQL',
      tr('Collection', 'Коллекция') + ' MongoDB',
      tr('Terminal', 'Терминал') + ' SSH',
      tr('Compose services', 'Сервисы') + ' Compose',
      tr('Sprint', 'Спринт') + ' 03',
      tr('Local server', 'Локальный сервер'),
      tr('Atlas of Saturn', 'Атлас Сатурна') + '.pdf',
    ][i] + gap + '<span>•••</span></div><div class="illustration">' + screens[i] +
    '</div></div><div class="answer">' + tick +
    [
      '200 OK  ·  42 ' + tr('ms', 'мс'),
      tr('Branches merged', 'Ветки объединены'),
      '3 ' + tr('rows', 'строки'),
      '1 ' + tr('document', 'документ'),
      tr('Connected', 'Подключено'),
      '3 ' + tr('services', 'сервиса'),
      tr('Task closed', 'Задача закрыта'),
      tr('Page open', 'Сайт открыт'),
      tr('Bookmark saved', 'Закладка добавлена'),
    ][i] + '</div></div>';
}
function emblem(i) {
  const d = items[i];
  return '<div class="emblem" aria-hidden="true"><div class="object">' +
    Array.from({ length: 9 }, (_, j) => '<div style="--z:' + j + '">' + d.icon + '</div>').join('') +
    '</div></div>';
}
