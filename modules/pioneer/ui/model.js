// Shared with tests. A revision addresses only the displayed set of rows.
const PioneerModel = (() => {
  function tree(servers, active, expanded, t, actions, mode) {
    const rows = [], groups = new Map();
    const add = (kind, label, level, run, menu, more) =>
      rows.push({ kind, label, level, run, menu, ...more });
    for (const server of servers) {
      const group = server.group || t('Servers', 'Серверы');
      if (!groups.has(group)) groups.set(group, []);
      groups.get(group).push(server);
    }
    function branch(id, name, render) {
      const open = expanded.get(id) !== false;
      add('group', name, 0, () => { expanded.set(id, !open); actions.redraw(); }, null, { expanded: open });
      if (open) render();
    }
    for (const [name, items] of groups) {
      branch('group:' + name, name, () => {
        for (const server of items) {
          const chosen = active?.id === server.id;
          add(server.platform || 'server', server.name, 1, () => actions.select(server),
            () => actions.manage(server), { selected: chosen, live: chosen && actions.live, locked: server.protected });
        }
      });
    }
    if (active && actions.live) {
      if (mode !== 'terminal' && active.projects.length)
        branch('bookmarks', t('Bookmarks', 'Закладки'), () => {
          for (const item of active.projects)
            add('bookmark', item.path, 1, () => actions.open(item.path), () => actions.forget(item.path));
        });
      if (mode === 'terminal' && active.favorites.length)
        branch('favorites', t('Favorite commands','Избранные команды'), () => {
          for (const f of active.favorites)
            add('bookmark', f.name, 1, () => actions.favorite(f));
        });
    }
    return rows;
  }
  function resolve(rows, revision, message) {
    if (message.revision !== revision || !Number.isInteger(message.row)) return;
    const row = rows[message.row];
    return message.menu ? row?.menu : row?.run;
  }
  function projectList(projects, path, at) {
    return [{ path, at }, ...projects.filter(p => p.path !== path)].slice(0, 32);
  }
  function tabTarget(key, current, count) {
    if (current < 0 || current >= count) return;
    switch (key) {
      case 'ArrowLeft': return (current + count - 1) % count;
      case 'ArrowRight': return (current + 1) % count;
      case 'Home': return 0;
      case 'End': return count - 1;
    }
  }
  function chart(samples, fixed) {
    const top = fixed || Math.max(1, ...samples);
    const y = v => 52 - 48 * Math.max(0, Math.min(1,v/top));
    if (!samples.length) return '';
    return samples.map((v,i) => (i ? 'L' : 'M') + ((i+30-samples.length)*300/29).toFixed(1) + ' ' + y(v).toFixed(1)).join(' ');
  }
  return { tree, resolve, projectList, tabTarget, chart };
})();
if (typeof module === 'object' && module.exports) module.exports = PioneerModel;
