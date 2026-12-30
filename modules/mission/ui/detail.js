// Focus and the shared editor. Only the application icon registry supplies SVG.
(() => {
  'use strict';
  const status = t => ({
    todo: t('To do', 'К выполнению'), doing: t('In progress', 'В работе'),
    review: t('In review', 'На проверке'), done: t('Done', 'Готово'),
    canceled: t('Canceled', 'Отменено'),
  });
  const priorities = t => [
    t('No priority', 'Без приоритета'), t('Low', 'Низкий'), t('Medium', 'Средний'),
    t('High', 'Высокий'), t('Urgent', 'Срочный'),
  ];
  const {bytes} = MissionModel;
  const lines = text => text.split(/\r?\n/).map(s => s.trim()).filter(Boolean);
  const unique = items => [...new Set(items)];
  const el = (type, cls, ...children) => {
    const node = document.createElement(type);
    if (cls) node.className = cls;
    node.append(...children.filter(child => child != null));
    return node;
  };
  function icon(api, name) {
    const box = el('span', 'md-ico');
    box.setAttribute('aria-hidden', 'true');
    box.innerHTML = api.icon(name);
    return box;
  }
  function button(label, run, ...children) {
    const b = el('button', 'md-button', ...children);
    b.type = 'button';
    b.title = label;
    b.setAttribute('aria-label', label);
    if (run) b.addEventListener('click', run);
    return b;
  }
  function tool(api, name, label, run) {
    const b = button(label, run, icon(api, name));
    b.classList.add('md-tool');
    return b;
  }
  function input(type, name, value, placeholder) {
    const field = el(type === 'textarea' ? 'textarea' : 'input', 'md-control');
    if (type !== 'textarea') field.type = type;
    field.name = name;
    field.value = value ?? '';
    if (placeholder) field.placeholder = placeholder;
    return field;
  }
  function select(name, label, values, current) {
    const field = el('select', 'md-control');
    field.name = name;
    field.setAttribute('aria-label', label);
    for (const [value, title] of Object.entries(values)) field.add(new Option(title, value));
    field.value = String(current);
    return field;
  }
  function field(text, node) {
    return el('label', 'md-field', el('span', '', text), node);
  }
  function section(title, ...actions) {
    return el('div', 'md-heading', el('h3', '', title), ...actions);
  }
  function labelChip(label) {
    const tag = el('span', 'md-label', label.name);
    if (/^#[0-9a-f]{6}$/i.test(label.color)) tag.style.setProperty('--md-tint', label.color);
    return tag;
  }
  function prettyDate(t, date) {
    if (!date) return t('Due date', 'Срок');
    const day = new Date(date + 'T12:00:00');
    const now = new Date();
    if (day.toDateString() === now.toDateString()) return t('Today', 'Сегодня');
    const options = {day:'numeric', month:'short'};
    if (day.getFullYear() !== now.getFullYear()) options.year = 'numeric';
    return day.toLocaleDateString(t('en-US', 'ru-RU'), options);
  }
  const drafts = new Map();

  // Keep text and line nodes bounded even for very long single-line project files.
  function sourceCode(api, content) {
    const src = el('pre', 'md-code');
    src.tabIndex = 0;
    const rows = content.slice(0, 65536).split('\n', 401);
    let truncated = rows.length > 400 || content.length > 65536;
    for (const [index, line] of rows.slice(0, 400).entries()) {
      const row = el('span', 'md-code-line');
      row.dataset.line = index + 1;
      const text = line.slice(0, 1200);
      if (line.length > text.length) truncated = true;
      let pos = 0;
      for (const part of text.matchAll(/\/\/.*|"(?:[^"\\]|\\.)*"|\b(?:async|await|fn|if|else|const|pub|export|function|return|struct|class|use|import|from|let|mut|match|for|in|impl|var|loop|def|try|catch|true|false|None|[0-9]+|[A-Za-z_]\w*(?=\())\b/g)) {
        const token = part[0];
        const style = token.startsWith('//') ? 'note' : token[0] === '"' ? 'string'
          : /^\d/.test(token) ? 'number' : text[part.index + token.length] === '(' ? 'call' : 'kw';
        row.append(text.slice(pos, part.index), el('span', 'md-code-' + style, token));
        pos = part.index + token.length;
      }
      row.append(text.slice(pos) || (text.length ? '' : ' '));
      src.append(row);
    }
    if (truncated) src.append(el('span', 'md-code-more', api.t('Open the file to see all lines.', 'Откройте файл, чтобы увидеть весь код.')));
    return src;
  }
  function preview(api, task, path, changed) {
    const {t} = api;
    const panel = el('section', 'md-preview');
    const files = select('preview', t('File preview', 'Предпросмотр файла'),
      Object.fromEntries(task.files.map(file => [file, file])), path);
    const open = tool(api, 'external', t('Open in editor', 'Открыть в редакторе'), () => api.openFile(files.value));
    const body = el('div', 'md-preview-body');
    let current = 0;
    async function read() {
      const ticket = ++current;
      const message = el('div', 'md-preview-message', t('Loading…', 'Загрузка…'));
      body.replaceChildren(message);
      try {
        const text = await api.readFile(files.value);
        if (ticket !== current || !panel.isConnected) return;
        if (typeof text !== 'string') throw new Error('missing_source');
        body.replaceChildren(sourceCode(api, text));
      } catch {
        if (ticket === current) message.replaceChildren(t('This file cannot be previewed. Open it in the editor.', 'Предпросмотр недоступен. Откройте файл в редакторе.'));
      }
    }
    files.onchange = () => { changed(files.value); read(); };
    panel.append(el('div','md-preview-top',icon(api, 'code'), files, tool(api, 'refresh',
      t('Reload from disk', 'Обновить с диска'), read), open), body);
    return {panel, files, read};
  }

  function picker(api, title, tasks, current) {
    const {t} = api;
    const byId = new Map(tasks.map(task => [task.id, task]));
    const ids = new Set(current);
    const query = input('search', '', '', t('Find by ID or title', 'Номер или название задачи'));
    query.setAttribute('aria-label', title);
    const chosen = el('div', 'md-selected');
    const hits = el('div', 'md-matches');
    const node = el('div', 'md-picker', el('div', 'md-caption', title), chosen, query, hits);
    function render() {
      chosen.replaceChildren();
      for (const id of ids) {
        const target = byId.get(id);
        if (!target) continue;
        const short = api.id(target);
        const remove = button(t('Remove ', 'Удалить ') + short, () => {
          ids.delete(id); render(); query.focus();
        }, short, icon(api, 'close'));
        remove.title = target.title;
        chosen.append(remove);
      }
      showMatches();
    }
    function showMatches() {
      hits.replaceChildren();
      const text = query.value.toLowerCase().trim();
      if (!text) return;
      for (const task of tasks) {
        if (ids.has(task.id) || task.archived) continue;
        const name = api.id(task) + ' · ' + task.title;
        if (!name.toLowerCase().includes(text)) continue;
        hits.append(button(name, () => {
          ids.add(task.id); query.value = ''; render(); query.focus();
        }, icon(api, 'plus'), el('span', '', name)));
        if (hits.childElementCount === 6) break;
      }
      if (!hits.childElementCount) hits.append(el('span', 'md-hint', t('No matching tasks', 'Нет подходящих задач')));
    }
    query.oninput = showMatches;
    query.onkeydown = event => {
      if (event.key === 'Enter' && !event.isComposing) {
        event.preventDefault();
        hits.querySelector('button')?.click();
      }
    };
    render();
    return {node, ids};
  }

  function checklist(api, steps) {
    const {t} = api;
    const list = el('div', 'md-editor-steps');
    function add(item = {text:'',done:false}) {
      const done = input('checkbox', '', '');
      const text = input('text', '', item.text, t('Subtask title', 'Название подзадачи'));
      done.checked = item.done;
      done.setAttribute('aria-label', t('Completed', 'Выполнено'));
      text.setAttribute('aria-label', t('Subtask', 'Подзадача'));
      const row = el('div', 'md-editor-step', done, text, tool(api, 'close', t('Remove subtask', 'Удалить подзадачу'), () => row.remove()));
      text.onkeydown = event => {
        if (event.key === 'Enter' && !event.isComposing && !event.metaKey && !event.ctrlKey) {
          event.preventDefault();
          if (text.value.trim()) add().focus();
        }
      };
      list.append(row);
      return text;
    }
    for (const step of steps) add(step);
    const addStep = button(t('Add subtask', 'Добавить подзадачу'), () => add().focus(), icon(api, 'plus'), t('Add subtask', 'Добавить подзадачу'));
    addStep.classList.add('md-insert');
    return {
      node: el('section', 'md-editor-section', list, addStep),
      add,
      value: () => [...list.children].map(row => ({
        done: row.children[0].checked, text: row.children[1].value.trim(),
      })).filter(item => item.text),
    };
  }

  function repositoryLinks(api, branch, commits) {
    const {t} = api;
    const list = el('div', 'md-git-results');
    const load = button(t('Read current repository', 'Загрузить из репозитория'), async () => {
      load.disabled = true;
      list.replaceChildren(el('span', 'md-hint', t('Loading…', 'Загрузка…')));
      try {
        const info = await api.gitInfo();
        if (!list.isConnected) return;
        list.replaceChildren();
        if (info.branch) {
          const name = t('Use branch ', 'Выбрать ветку ') + info.branch;
          list.append(button(name, () => {branch.value = info.branch;}, icon(api, 'branch'), el('span', '', name)));
        }
        for (const commit of info.commits.slice(0, 30)) {
          const name = commit.hash.slice(0, 8) + ' · ' + commit.subject;
          list.append(button(name, () => {
            commits.value = unique([...lines(commits.value), commit.hash]).join('\n');
          }, icon(api, 'commit'), el('span', '', name)));
        }
        if (!list.childElementCount) list.append(t('No commits yet', 'Пока нет коммитов'));
      } catch {
        list.replaceChildren(t('Repository unavailable. You can enter links manually.', 'Репозиторий недоступен. Связи можно ввести вручную.'));
      } finally { load.disabled = false; }
    }, icon(api, 'branch'), t('Read current repository', 'Загрузить из репозитория'));
    load.classList.add('md-insert');
    return el('div', 'md-editor-section', load, list);
  }

  function edit(api, task, defaults = {}) {
    if (document.querySelector('dialog.mission-edit[open]')) return;
    const {state, t} = api;
    const initial = task ?? defaults;
    const heading = task ? t('Edit ', 'Изменить ') + api.id(task) : t('New task', 'Новая задача');
    const modal = el('dialog', 'mission-edit');
    modal.setAttribute('aria-label', heading);
    const form = el('form', 'md-form');
    const title = input('text', 'title', initial.title, t('What needs to be done?', 'Что нужно сделать?'));
    title.required = true;
    title.setAttribute('aria-label', t('Title', 'Название'));
    title.classList.add('md-title-input');
    const description = input('textarea', 'description', initial.description, t('Context, goals and acceptance criteria', 'Контекст, цели и критерии готовности'));
    description.rows = 3;
    description.setAttribute('aria-label', t('Description', 'Описание'));
    const favorite = input('checkbox', 'favorite', '');
    favorite.checked = !!initial.favorite;
    const fav = el('label', 'md-favorite', favorite, icon(api, 'star'), icon(api, 'star-full'));
    fav.title = t('Favorite', 'Избранное');
    favorite.setAttribute('aria-label', fav.title);

    const sprintNames = {0: t('Backlog', 'Бэклог')};
    for (const s of state.sprints) if (!s.closed || s.id === task?.sprint) sprintNames[s.id] = s.name;
    const current = initial.sprint ?? state.activeSprint;
    const sprint = select('sprint', t('Sprint', 'Спринт'), sprintNames, Object.hasOwn(sprintNames, current) ? current : 0);
    const phase = select('status', t('Status', 'Статус'), status(t), initial.status ?? 'todo');
    const priority = select('priority', t('Priority', 'Приоритет'), priorities(t), initial.priority ?? 0);
    const due = input('date', 'due', initial.due);
    const estimate = input('number', 'estimate', initial.estimate ?? 0);
    estimate.min = 0;
    estimate.max = 100;
    const props = el('div', 'md-editor-props',
      field(t('Status', 'Статус'), phase), field(t('Priority', 'Приоритет'), priority),
      field(t('Sprint', 'Спринт'), sprint), field(t('Due date', 'Срок'), due),
      field(t('Points', 'Баллы'), estimate));

    const labels = el('div', 'md-edit-labels');
    for (const label of state.labels) {
      const toggle = input('checkbox', 'labels', label.id);
      toggle.checked = initial.labels?.includes(label.id) ?? false;
      labels.append(el('label', 'md-choice', toggle, labelChip(label)));
    }
    const checks = checklist(api, initial.steps ?? []);
    const files = input('textarea', 'files', initial.files?.join('\n'), 'src/main.rs');
    const branch = input('text', 'branch', initial.branch, 'feature/…');
    const commits = input('textarea', 'commits', initial.commits?.join('\n'), t('One Git hash per line', 'По одному хешу на строку'));
    files.rows = commits.rows = 2;
    const project = el('details','md-disclosure',
      el('summary', '', icon(api, 'chevron-right'), icon(api, 'code'), t('Files, branch and commits', 'Файлы, ветка и коммиты')),
      field(t('Project-relative paths, one per line', 'Пути от корня проекта, по одному на строку'), files),
      field(t('Branch', 'Ветка'), branch), field(t('Commits', 'Коммиты'), commits),
      repositoryLinks(api, branch, commits));
    const candidates = state.tasks.filter(other => other.id !== task?.id);
    const blocked = picker(api, t('Blocked by', 'Блокирующие задачи'), candidates, initial.blockedBy ?? []);
    const related = picker(api, t('Related to', 'Связанные задачи'), candidates, initial.related ?? []);
    const relations = el('details', 'md-disclosure',
      el('summary', '', icon(api, 'chevron-right'), icon(api, 'link'), t('Task dependencies', 'Зависимости задач')),
      el('div', 'md-editor-links', blocked.node, related.node));
    const body = el('div','md-form-body', title, description, props, labels, checks.node, project, relations);
    const error = el('div', 'md-form-error');
    error.setAttribute('role', 'alert');
    const saveTitle = task ? t('Save changes','Сохранить') : t('Create task','Создать задачу');
    const save = button(saveTitle, null, icon(api, task ? 'check' : 'plus'), saveTitle);
    save.type = 'submit';
    save.classList.add('primary');
    const cancelText = t('Cancel', 'Отмена');
    const cancel = button(cancelText, dismiss, cancelText);
    const actions = el('div', 'md-form-actions', cancel, save);
    const discardText = t('Discard', 'Сбросить');
    const keepText = t('Keep editing', 'Продолжить');
    const discard = el('div', 'md-form-actions md-discard',
      el('span', '', t('Discard unsaved changes?', 'Сбросить изменения?')),
      button(discardText, () => modal.close(), discardText), button(keepText, resume, keepText));
    discard.hidden = true;
    form.append(el('header', 'md-editor-header', el('h2', '', heading), fav, tool(api, 'close', t('Close','Закрыть'),dismiss)),
      body, error, actions, discard);
    modal.append(form);

    function values() {
      return {
        title: title.value.trim(), description: description.value, status: phase.value,
        priority: Number(priority.value), sprint: Number(sprint.value), due: due.value,
        estimate: Number(estimate.value), favorite: favorite.checked,
        labels: [...labels.querySelectorAll('input:checked')].map(ch => Number(ch.value)),
        steps: checks.value(), files: unique(lines(files.value)), branch: branch.value.trim(),
        commits: unique(lines(commits.value).map(hash => hash.toLowerCase())),
        blockedBy: [...blocked.ids], related: [...related.ids],
      };
    }
    const before = values();
    function resume() {
      actions.hidden = false;
      discard.hidden = true;
      body.inert = false;
      title.focus();
    }
    function dismiss() {
      if (form.inert) return;
      if (!discard.hidden) return resume();
      if (JSON.stringify(before) === JSON.stringify(values())) return modal.close();
      actions.hidden = true;
      discard.hidden = false;
      body.inert = true;
      discard.lastElementChild.focus();
    }
    modal.oncancel = event => {event.preventDefault(); dismiss();};
    modal.onclose = () => modal.remove();
    function fail(message, control) {
      error.textContent = message;
      if (control) {
        const details = control.closest('details');
        if (details) details.open = true;
        control.focus();
      }
    }
    form.onkeydown = event => {
      if (event.key === 'Enter' && !event.isComposing && (event.metaKey || event.ctrlKey)) {
        event.preventDefault();
        form.requestSubmit();
      }
    };
    form.onsubmit = async event => {
      event.preventDefault();
      if (form.inert || !discard.hidden) return;
      const v = values();
      if (!v.title || bytes(v.title) > 512) return fail(t('Enter a title up to 512 bytes.', 'Введите название до 512 байт.'),title);
      if (bytes(v.description) > 65536) return fail(t('Shorten the description to 64 KiB.', 'Сократите описание до 64 КиБ.'),description);
      if (v.steps.length > 256 || v.steps.some(s => bytes(s.text) > 1024))
        return fail(t('Use up to 256 subtasks of 1,024 bytes each.', 'Допустимо до 256 подзадач по 1024 байта.'));
      if (v.files.length > 64 || v.files.some(path => bytes(path) > 1024 || path.includes('\\') || path.split('/').some(part => ['', '.', '..', '.git'].includes(part.toLowerCase()))))
        return fail(t('Use up to 64 project-relative file paths.', 'Укажите до 64 путей от корня проекта.'),files);
      if (v.commits.length > 64 || v.commits.some(hash => !/^[a-f0-9]{7,64}$/.test(hash)))
        return fail(t('Use up to 64 commit hashes of 7–64 digits.', 'Укажите до 64 хешей коммитов длиной от 7 до 64 символов.'),commits);
      if (bytes(v.branch) > 255) return fail(t('Shorten the branch name to 255 bytes.', 'Сократите название ветки до 255 байт.'),branch);
      if (blocked.ids.size > 128 || related.ids.size > 128 || v.labels.length > 64)
        return fail(t('Use up to 128 tasks per relation and up to 64 labels.', 'До 128 задач на каждый тип связи и до 64 меток.'));
      // Only send changed fields. A concurrent update should never be lost to an
      // unrelated edit such as correcting the title in this form.
      const args = task ? {id:task.id} : v;
      if (task) {
        for (const key of Object.keys(v)) if (JSON.stringify(before[key]) !== JSON.stringify(v[key])) args[key] = v[key];
        if (Object.keys(args).length === 1) return modal.close();
      }
      form.inert = true;
      error.textContent = '';
      try {
        if (await api.mutate(task ? 'update' : 'create',args)) {
          modal.close();
          return;
        }
      } catch { /* Keep the draft visible on host or transport failure. */ }
      finally { form.inert = false; }
      fail(t('Could not save. Check the fields and any circular dependencies.', 'Не удалось сохранить. Проверьте поля и циклические зависимости.'));
    };
    document.body.append(modal);
    modal.showModal();
    if (defaults.section === 'files') { project.open = true; files.focus(); }
    else if (defaults.section === 'relations') { relations.open = true; blocked.node.querySelector('input').focus(); }
    else if (defaults.section === 'due') due.focus();
    else if (defaults.section === 'steps') checks.add().focus();
    else if (defaults.section === 'description') description.focus();
    else title.focus();
  }

  function properties(api, task, update) {
    const {state, t} = api;
    const result = el('div', 'md-properties');
    function choice(name, label, items, marker) {
      const control = select(name, label, items, task[name]);
      const wrap = el('label','md-property', marker, items[task[name]], icon(api, 'chevron-down'), control);
      control.onchange = async () => {
        const value = name === 'priority' ? Number(control.value) : control.value;
        if (!await update({[name]:value})) control.value = String(task[name]);
      };
      return wrap;
    }
    const statusMark = el('span', 'md-dot');
    if (task.status === 'done') statusMark.append(icon(api,'check'));
    const stage = choice('status',t('Status','Статус'), status(t), statusMark);
    stage.dataset.status = task.status;
    const bars = el('span', 'md-bars', el('i'), el('i'), el('i'));
    bars.dataset.level = task.priority;
    const priority = choice('priority', t('Priority','Приоритет'), priorities(t), bars);
    const due = button(t('Edit due date','Изменить срок'), () => edit(api,task,{section:'due'}),
      icon(api,'calendar'),prettyDate(t,task.due));
    due.classList.add('md-property');
    result.append(stage, priority, due);
    if (task.estimate) result.append(el('span', 'md-property', icon(api,'flag'), task.estimate + t(' pts', ' б.')));
    for (const label of state.labels) if (task.labels.includes(label.id)) result.append(labelChip(label));
    return result;
  }

  function steps(api, task, update) {
    const {t} = api;
    const n = task.steps.length, ok = task.steps.filter(step => step.done).length;
    const meter = el('progress');
    meter.max = n;
    meter.value = ok;
    meter.setAttribute('aria-label', t('Completed subtasks', 'Выполненные подзадачи'));
    const list = el('section','md-section', section(t('Subtasks', 'Подзадачи'), meter,
      el('span', 'md-subcount', ok + t(' of ', ' из ') + n),
      tool(api,'plus',t('Add subtask','Добавить подзадачу'),() => edit(api,task,{section:'steps'}))));
    for (const [index, step] of task.steps.entries()) {
      const toggle = input('checkbox', 'step', index);
      toggle.checked = step.done;
      toggle.dataset.restore = 'step-' + index;
      toggle.onchange = async () => {
        const steps = task.steps.slice();
        steps[index] = {...step,done:toggle.checked};
        if (!await update({steps})) toggle.checked = step.done;
      };
      list.append(el('label','md-step',toggle,el('span','md-tick',icon(api,'check')), el('span','md-step-text',step.text)));
    }
    return list;
  }

  function dependencies(api, task) {
    const {state, t} = api;
    const list = el('section','md-section');
    const byId = new Map(state.tasks.map(item => [item.id, item]));
    const blocking = state.tasks.filter(value => value.blockedBy.includes(task.id)).map(value => value.id);
    for (const [title, values] of [[t('Blocked by','Блокирующие задачи'),task.blockedBy],
      [t('Blocks','Блокирует'),blocking],[t('Related tasks','Связанные задачи'),task.related]]) {
      if (!values.length) continue;
      list.append(section(title,tool(api,'edit',t('Edit links','Изменить связи'),() => edit(api,task,{section:'relations'}))));
      for (const id of values) {
        const target = byId.get(id);
        if (!target) continue;
        const link = button(target.title, () => api.open(id), icon(api, 'link'),
          el('code','',api.id(target)), el('span','md-link-text',target.title),
          el('span','md-subcount',target.archived ? t('Archived','Архив') : status(t)[target.status]));
        link.classList.add('md-link');
        list.append(link);
      }
    }
    return list;
  }

  function links(api, task, show, active) {
    const {t} = api;
    const attach = () => edit(api,task,{section:'files'});
    const visit = (target, type, id, label = id) => window.jdeLinks
      ? () => window.jdeLinks.send(target, 'resource', {type,id,label}) : attach;
    const list = el('section', 'md-section', section(t('Links', 'Связи'),
      tool(api,'plus',t('Add links', 'Добавить связи'),attach)));
    for (const path of task.files) {
      const split = path.lastIndexOf('/');
      const name = el('span', 'md-file-name', path.slice(split + 1));
      const folder = el('span', 'md-path', split < 0 ? '' : path.slice(0, split).replaceAll('/', ' / '));
      const link = button(path, () => show(path), icon(api, 'file'),name,folder);
      link.classList.add('md-link','md-file');
      link.setAttribute('aria-current', String(path === active));
      const external = tool(api, 'external',t('Open in editor','Открыть в редакторе') + ' · ' + path, () => api.openFile(path));
      list.append(el('div', 'md-file-row',link,external));
    }
    if (task.branch) {
      const branch = button(task.branch, visit('apollo','branch',task.branch), icon(api,'branch'), el('code', 'md-branch', task.branch),
        el('span','md-path',t('Git branch','Ветка Git')));
      branch.classList.add('md-link');
      list.append(branch);
    }
    for (const hash of task.commits) {
      const commit = button(hash, visit('apollo','commit',hash), icon(api,'commit'),el('code','',hash.slice(0,12)),
        el('span', 'md-path',t('Git commit', 'Коммит Git')));
      commit.classList.add('md-link');
      list.append(commit);
    }
    for (const resource of task.resources || []) {
      const {source,type,id,label} = resource;
      const module = source[0].toUpperCase()+source.slice(1);
      const link = button(module+' · '+label, visit(source,type,id,label), icon(api,'link'),
        el('span','md-file-name',label),el('span','md-path',module));
      link.classList.add('md-link','md-file');
      link.disabled = !window.jdeLinks;
      const remove = tool(api,'close',t('Unlink','Убрать связь')+' · '+label,async () => {
        if (!await api.confirm(t('Unlink from this task?','Убрать связь с этой задачей?')+' '+label)) return;
        if (api.state.tasks.find(x => x.id === task.id) !== task)
          return api.notify(t('This task has changed. Reopen it and try again.','Задача изменилась. Откройте её снова.'),true);
        await api.mutate('update',{id:task.id,resources:task.resources.filter(x => x !== resource)});
      });
      list.append(el('div','md-file-row',link,remove));
    }
    const actions = el('div','md-link-actions');
    const action = (name,label,fn) => {
      const b = button(label, fn, icon(api,name),label);
      b.classList.add('md-insert');
      if(name==='branch')b.dataset.createBranch=task.id;
      actions.append(b);
    };
    if (!task.files.length) action('file', t('Link file','Связать файл'), attach);
    if (!task.branch) {
      if (window.jdeLinks && !task.archived)
        action('branch',t('Create in Apollo','Создать в Apollo'), () => api.propose(task));
      action('branch',t('Create branch','Создать ветку'), () => api.branch(task));
    }
    if (!task.blockedBy.length && !task.related.length)
      action('link',t('Link task','Связать задачу'),() => edit(api,task,{section:'relations'}));
    list.append(actions);
    return list;
  }

  function comments(api, task, change) {
    const {t} = api;
    const sectionNode = el('section', 'md-section md-comments',
      section(t('Comments','Комментарии'),el('span', 'md-subcount', task.comments.length)));
    for (const comment of task.comments) {
      const created = new Date(comment.created * 1000);
      const stamp = created.toLocaleString(t('en-US','ru-RU'), {dateStyle:'medium', timeStyle:'short'});
      const remove = tool(api,'trash',t('Delete comment','Удалить комментарий'),async () => {
        if (await api.confirm(t('Delete this comment?', 'Удалить комментарий?')))
          await change('removeComment',{comment:comment.id});
      });
      sectionNode.append(el('div','md-comment',el('div','md-comment-head', el('time','',stamp),remove),
        el('p','md-description',comment.text)));
    }
    const caption = t('Add a comment','Добавить комментарий');
    const draft = input('textarea','comment',drafts.get(task.id),caption);
    draft.setAttribute('aria-label',caption);
    draft.rows = 2;
    draft.dataset.restore = 'comment';
    const sendText = t('Comment','Отправить');
    const send = button(sendText, null, icon(api,'comment'),sendText);
    send.type = 'submit';
    send.disabled = !draft.value.trim();
    const form = el('form','md-compose',draft,send);
    draft.oninput = () => {
      if (draft.value) drafts.set(task.id,draft.value);
      else drafts.delete(task.id);
      send.disabled = !draft.value.trim();
    };
    draft.onkeydown = event => {
      if (event.key === 'Enter' && (event.ctrlKey || event.metaKey) && !event.isComposing) {
        event.preventDefault();
        form.requestSubmit();
      }
    };
    form.onsubmit = async event => {
      event.preventDefault();
      const text = draft.value.trim();
      if (!text || send.disabled) return;
      if (bytes(text) > 16384) return api.notify(t('Shorten the comment to 16 KiB.', 'Сократите комментарий до 16 КиБ.'));
      drafts.delete(task.id);
      send.disabled = true;
      draft.readOnly = true;
      if (!await change('comment',{text})) {
        drafts.set(task.id,draft.value);
        send.disabled = false;
        draft.readOnly = false;
      }
    };
    sectionNode.append(form);
    return sectionNode;
  }

  let previous = null;
  function focus(api, root, task) {
    const {state, t} = api;
    const selected = task.files.includes(previous?.path) && previous?.id === task.id ? previous.path : task.files[0];
    previous = {id:task.id,path:selected};
    const shell = el('div','mission-focus'), layout = el('div','md-layout');
    const left = el('section','md-details'), body = el('div','md-scroll');
    shell.dataset.task = task.id;
    shell.append(layout);
    layout.append(left);
    const sprint = state.sprints.find(s => s.id === task.sprint);
    const title = t('Edit task', 'Изменить задачу');
    const fav = task.favorite ? t('Remove from favorites','Убрать из избранного') : t('Add to favorites','В избранное');
    const archiveText = task.archived ? t('Restore task','Восстановить задачу') : t('Archive task','Архивировать задачу');
    let writing = false;
    async function change(op, patch) {
      if (writing) return false;
      writing = true;
      const scroll = body.scrollTop;
      const restore = document.activeElement?.dataset.restore;
      try {
        const saved = await api.mutate(op,{id:task.id,...patch});
        if (saved && op !== 'archive' && op !== 'delete') {
          const current = root.querySelector('.mission-focus');
          if (current?.dataset.task === String(task.id)) {
            if (restore) current.querySelector('[data-restore="' + restore + '"]')?.focus({preventScroll:true});
            current.querySelector('.md-scroll').scrollTop = scroll;
          }
        }
        return saved;
      } catch {
        api.notify(t('Could not save this change.', 'Не удалось сохранить изменение.'));
        return false;
      } finally { writing = false; }
    }
    const update = fields => change('update',fields);
    const favorite = tool(api,task.favorite?'star-full':'star',fav,() => update({favorite:!task.favorite}));
    favorite.setAttribute('aria-pressed', String(task.favorite));
    const actions = el('header','md-toolbar',tool(api,'arrow-left',t('Back','Назад'),() => api.back()),
      el('span','md-sprint',sprint?.name || t('Backlog','Бэклог')), icon(api,'chevron-right'),
      el('code','md-id',api.id(task)),favorite,tool(api,'edit',title,() => edit(api,task)),
      tool(api,'copy',t('Save as template','Сохранить как шаблон'),() => api.action('template:'+task.id)),
      tool(api,'archive',archiveText,() => change('archive',{archived:!task.archived})));
    if (task.archived) actions.append(tool(api,'trash',t('Delete permanently','Удалить навсегда'),async () => {
      if (await api.confirm(t('Permanently delete ','Удалить навсегда ') + api.id(task) + '?')) {
        if (await change('delete',{})) drafts.delete(task.id);
      }
    }));

    const filePanel = selected ? preview(api, task, selected, setActive) : null;
    function setActive(path) {
      previous.path = path;
      for (const link of body.querySelectorAll('.md-file')) link.setAttribute('aria-current',String(link.title === path));
    }
    function show(path) {
      if (shell.clientWidth < 970) return api.openFile(path);
      setActive(path);
      filePanel.files.value = path;
      filePanel.read();
    }
    body.append(el('h1','md-task-title',task.title), properties(api,task,update));
    if (task.archived) body.append(el('span','md-archived',t('Archived','В архиве')));
    body.append(el('section', 'md-section', section(t('Description', 'Описание')),
      task.description ? el('p','md-description',task.description)
        : button(t('Add description','Добавить описание'),() => edit(api,task,{section:'description'}),
          icon(api,'plus'),t('Add description','Добавить описание'))));
    if (task.steps.length) body.append(steps(api,task,update));
    else {
      const add = button(t('Add subtask','Добавить подзадачу'),() => edit(api,task,{section:'steps'}),
        icon(api,'plus'),t('Add subtask','Добавить подзадачу'));
      add.classList.add('md-insert');
      body.append(add);
    }
    body.append(links(api, task, show, selected), dependencies(api,task), comments(api,task,change));

    const closed = task.status === 'done' || task.status === 'canceled';
    const label = task.archived ? archiveText : closed ? t('Reopen task','Вернуть в работу') : t('Complete task','Завершить задачу');
    const complete = button(label, () => task.archived ? change('archive',{archived:false}) : update({status:closed?'doing':'done'}),
      icon(api,closed || task.archived ? 'refresh' : 'check'),label);
    complete.classList.add('primary');
    const footer = el('footer','md-footer',complete);
    if (state.tasks.some(other => other.id !== task.id && !other.archived))
      footer.append(button(t('Next task','Следующая задача'),() => api.next(),t('Next','Следующая'),icon(api,'arrow-right')));
    left.append(actions,body,footer);
    if (filePanel) {
      layout.classList.add('md-split');
      layout.append(filePanel.panel);
    }
    root.replaceChildren(shell);
    if (filePanel) {
      const observer = new ResizeObserver(entries => {
        if (!shell.isConnected) return observer.disconnect();
        if (entries[0].contentRect.width >= 970) {
          observer.disconnect();
          filePanel.read();
        }
      });
      observer.observe(shell);
    }
  }
  globalThis.MissionDetail = {focus, edit, reset(){drafts.clear();previous=null;}};
})();
