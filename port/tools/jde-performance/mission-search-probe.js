// Installed before Mission's unmodified panel scripts by mission-search.cjs.
(() => {
  'use strict';
  const {size, repeats} = window.missionRun;
  const send = payload => window.webkit.messageHandlers.missionProbe.postMessage(JSON.stringify(payload));
  const fail = error => send({error: String(error?.stack || error)});
  window.addEventListener('error', event => fail(event.error || event.message));
  window.addEventListener('unhandledrejection', event => fail(event.reason));
  window.acquireVsCodeApi = () => ({
    postMessage(message) {
      if (message.action === 'ready') setTimeout(() => run().catch(fail), 0);
      else if (message.action !== 'mission_navigator') fail('Unexpected host operation: ' + message.action);
    },
  });

  const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
  const dispatch = data => window.dispatchEvent(new MessageEvent('message', {data}));
  const check = (condition, message) => { if (!condition) throw Error(message); };
  const target = 'Щит ФАКЕЛ', other = 'Щит БУЙ';

  function fixture() {
    // Only the two markers contain щ or ф. Expected hits are independent of
    // Mission's tokenizer, cache and sort. Every 25th description is over 1k.
    const text = 'Проверить повторный запуск при отказе сети. Сохранить очередь правок на диске и показать статус после перезапуска при медленном доступе к серверу. ';
    const tasks = [], shields = [], torches = [], buoys = [];
    for (let id = 1; id <= size; ++id) {
      if (id % 17 === 0) {
        shields.push(id);
        if (id % 11 === 0) torches.push(id);
        if (id % 11 === 1) buoys.push(id);
      }
      const marker = id % 11 === 0 ? 'Факел' : id % 11 === 1 ? 'Буй' : 'Связь';
      tasks.push({
        id, title: marker + ' ' + id, status: 'todo', sprint: 0, priority: 1, estimate: 0,
        description: text.repeat(id % 25 ? 1 : 8) + id + (id % 17 === 0 ? ' ЩИТ' : ''),
        favorite: false, archived: false, labels: [], steps: [], due: '', completed: 0,
        created: 1700000000, updated: 1700000000, files: [], branch: '', commits: [],
        blockedBy: [], related: [], comments: [], resources: [],
      });
    }
    const json = JSON.stringify({schema: 1, name: 'Atlas', prefix: 'ATL', nextId: size + 1,
      labels: [], activeSprint: 0, sprints: [], tasks, activity: [], views: []});
    const bytes = new TextEncoder().encode(json);
    check(bytes.length <= 8 * 1024 * 1024, 'Snapshot exceeds Mission storage limit');
    // Match the native publisher's UTF-8 envelope without measuring fixture generation.
    const decoder = new TextDecoder(), chunks = [];
    for (let start = 0; start < bytes.length;) {
      let end = Math.min(start + 160 * 1024, bytes.length);
      while ((bytes[end] & 0xc0) === 0x80) --end;
      chunks.push(decoder.decode(bytes.subarray(start, end)));
      start = end;
    }
    return {bytes: bytes.length, chunks, shields, torches, buoys};
  }

  function verify(expected, before, query) {
    const root = document.querySelector('#results');
    check(root.firstElementChild !== before, 'Stale results for ' + query);
    const rows = [...root.querySelectorAll('[data-select]')];
    check(rows.length === Math.min(80, expected.length) &&
      rows.every((row, i) => Number(row.dataset.select) === expected[i]), 'Wrong IDs for ' + query);
    if (!expected.length) {
      check(root.querySelector('.no-match'), 'Missing empty state');
      return;
    }
    const count = root.querySelector('.bulk > span')?.textContent;
    check(parseInt(count, 10) === expected.length && count.includes('задач'), 'Wrong total for ' + query);
    const row = root.querySelector('.task-row .line'), rect = row.getBoundingClientRect();
    check(rect.width > 0 && rect.height > 0 && row.contains(document.elementFromPoint(
      rect.left + rect.width / 2, rect.top + rect.height / 2)), 'First row is obscured for ' + query);
  }

  async function run() {
    const data = fixture();
    await frame();
    const start = performance.now();
    data.chunks.forEach((text, index) => dispatch({kind: 'chunk', index, text}));
    dispatch({kind: 'state', locale: 'ru', revision: 1, missionNavigator: 1, chunks: data.chunks.length});
    document.querySelector('#toolbar [data-do="search"]').click();
    const input = document.querySelector('#find');
    check(input && document.documentElement.lang === 'ru', 'Russian search field missing');
    await document.fonts.ready;
    await frame();
    await frame();
    const setupMs = performance.now() - start;
    const idleGaps = [], samples = [];
    let previous = await frame();
    for (let i = 0; i < 10; ++i) {
      const now = await frame();
      idleGaps.push(now - previous);
      previous = now;
    }

    async function search(kind, query, expected) {
      const before = document.querySelector('#results').firstElementChild;
      const typed = kind === 'typing' ? query.slice(-1) : query;
      const event = new InputEvent('input', {bubbles: true, inputType: 'insertText', data: typed});
      const origin = await frame();
      const sent = performance.now();
      input.value = query;
      input.dispatchEvent(event);
      // Mission queues results() in rAF. Register after dispatch so that the
      // callback for this frame follows Mission's DOM write.
      const first = await frame();
      const domMs = performance.now() - sent;
      check(document.querySelector('#results').firstElementChild !== before, 'Missed first rAF for ' + query);
      const second = await frame();
      const nextFrameMs = performance.now() - sent;
      check(!document.hidden && document.hasFocus(), 'Keep the WebKit test window in front');
      verify(expected, before, query);
      samples.push({kind, query, hits: expected.length, domMs, nextFrameMs, gaps: [first - origin, second - first]});
    }
    await search('cold', target, data.torches);
    for (let i = 0; i < repeats; ++i) {
      await search('alternate', other, data.buoys);
      await search('repeat', target, data.torches);
    }
    await search('empty', 'Щит ПРИЧАЛ', []);
    for (let i = 1; i <= target.length; ++i) {
      const query = target.slice(0, i);
      await search('typing', query, query.includes('Ф') ? data.torches : data.shields);
    }
    send({userAgent: navigator.userAgent, viewport: [innerWidth, innerHeight, devicePixelRatio],
      setupMs, snapshotBytes: data.bytes, idleGaps, samples});
  }
})();
