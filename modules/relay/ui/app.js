/* JDE Apollo: offline view. Repository reads and writes belong to the Rust broker. */
(() => {
    'use strict';
    const M = window.RelayModel;
    const main = document.querySelector('#relay');
    const modal = document.querySelector('#modal');
    const notice = document.querySelector('#notice');
    const announcement = document.querySelector('#announcement');
    const bridge = typeof window.acquireVsCodeApi === 'function' ? window.acquireVsCodeApi() : null;
    const pending = new Map(), requestQueue = [], selections = new Set(), virtualDisposers = new Map(), scrolls = new Map();
    let activeRequest = null;
    let locale = 'en', snapshot = M.normalizeState({}), page = 'changes', file = '', staged = false;
    let compactPane = 'review';
    let history = [], historyOffset = 0, hasMore = false, commit = null, commitFiles = [], commitFilesHasMore = false, historyQuery = '', historyComparison = null, historyFile = '', fileQuery = '';
    let diff = null, diffRows = [], diffCounts = [0, 0], split = false, loadingDiff = false, error = '', busy = '', progress = 0;
    let serial = 0, repositoryGeneration = 0, diffGeneration = 0, historyGeneration = 0, operationGeneration = 0;
    let listGeneration = 0, viewList = [], viewListOffset = 0, viewListLoading = false, viewListHasMore = false, viewListNextPage = 1, pageFilter = '', draftDetails = false;
    let dialogReturnFocus, noticeTimer, queryTimer, diffTimer, refreshTimer, persistTimer, pollTimer, closed = false, restored = false;
    let lastFailure = null, linksBound = false;
    let image = null, imageMode = 'side', imagePosition = 50;
    let preferences = {};
    try { preferences = bridge?.getState?.() || {}; } catch { /* Older hosts have no view state. */ }
    if (!preferences || typeof preferences !== 'object') preferences = {};
    const drafts = new Map(Object.entries(preferences.drafts || {}).slice(-32));
    let github = { origin: 'https://api.github.com', connection: 'github', gitAuthentication: 'system', owner: '', name: '', ...(preferences.github || {}) };
    const t = (ru, en) => locale === 'ru' ? ru : en;
    const repo = () => M.string(snapshot.repository?.path);
    const branch = () => M.string(snapshot.repository?.branch || snapshot.branch) || t('Нет коммитов', 'No commits');
    const activeFiles = () => M.filterFiles(snapshot.files, fileQuery);
    const currentDraft = () => drafts.get(repo()) || { summary: '', description: '', coauthors: '', amend: false };
    const activeOperation = () => M.string(snapshot.repository?.operation || snapshot.operation);
    const allConflicts = () => snapshot.files.filter(value => value.conflict);
    const stagedCount = () => Number.isSafeInteger(snapshot.stagedTotal) ? snapshot.stagedTotal : snapshot.files.filter(value => value.staged).length;
    const conflictCount = () => Number.isSafeInteger(snapshot.conflictTotal) ? snapshot.conflictTotal : allConflicts().length;
    const pagedFiles = () => snapshot.hasMore === true || snapshot.has_more === true || (Number(snapshot.total) > snapshot.files.length);
    const filePaths = item => [...new Set([item.oldPath, item.path].filter(Boolean))];
    const labelPage = value => ({ changes: t('Изменения', 'Changes'), history: t('История', 'History'), branches: t('Ветки', 'Branches'), prs: 'Pull Requests', conflicts: t('Конфликты', 'Conflicts'), stashes: t('Тайники', 'Stashes'), tags: t('Теги', 'Tags'), remotes: t('Удалённые репозитории', 'Remotes') })[value] || value;

    const paths = {
        branch: 'M6 3v12a3 3 0 0 0 6 0V9a3 3 0 0 1 3-3h3 M6 3m-2 0a2 2 0 1 0 4 0a2 2 0 1 0-4 0 M18 6m-2 0a2 2 0 1 0 4 0a2 2 0 1 0-4 0 M9 18m-2 0a2 2 0 1 0 4 0a2 2 0 1 0-4 0',
        changes: 'M5 4h10l4 4v12H5z M14 4v5h5 M9 13h6 M9 17h4',
        history: 'M3 9a9 9 0 1 1 0 6 M3 3v6h6 M12 7v5l3 2',
        pr: 'M6 4v16 M18 20v-9a4 4 0 0 0-4-4h-1 M13 4l-3 3 3 3 M6 4m-2 0a2 2 0 1 0 4 0a2 2 0 1 0-4 0 M6 20m-2 0a2 2 0 1 0 4 0a2 2 0 1 0-4 0 M18 20m-2 0a2 2 0 1 0 4 0a2 2 0 1 0-4 0',
        up: 'M12 20V4 M6 10l6-6 6 6', down: 'M12 4v16 M6 14l6 6 6-6',
        refresh: 'M20 9a8 8 0 1 0 0 6 M20 3v6h-6',
        more: 'M5 12h.01 M12 12h.01 M19 12h.01',
        chevron: 'm7 10 5 5 5-5', plus: 'M12 4v16 M4 12h16',
        close: 'm6 6 12 12 M6 18 18 6', check: 'm5 12 4 4L19 6',
        folder: 'M3 7V5h7l2 2h9v13H3z', commit: 'M3 12h5 M16 12h5 M12 12m-4 0a4 4 0 1 0 8 0a4 4 0 1 0-8 0',
        search: 'M10 10m-6 0a6 6 0 1 0 12 0a6 6 0 1 0-12 0 M15 15l6 6',
        settings: 'M4 6h16 M4 12h16 M4 18h16 M8 3v6 M16 9v6 M9 15v6',
        stash: 'M4 8h16l-2 12H6z M3 4h18v4H3z M9 12h6',
        tag: 'M3 3h8l10 10-8 8L3 11z M7 7h.01',
        globe: 'M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18 M3 12h18 M12 3c-5 5-5 13 0 18 M12 3c5 5 5 13 0 18',
        warning: 'm12 3 10 18H2z M12 9v5 M12 17h.01',
        file: 'M5 3h9l5 5v13H5z M14 3v6h5',
        code: 'm8 6-6 6 6 6 M16 6l6 6-6 6 M14 3l-4 18',
        external: 'M14 3h7v7 M21 3l-11 11 M10 3H3v18h18v-7',
        copy: 'M8 8h13v13H8z M16 8V3H3v13h5',
        split: 'M3 4h18v16H3z M12 4v16',
        undo: 'M3 10h10a7 7 0 0 1 0 14 M3 10l5-5 M3 10l5 5',
        trash: 'M4 6h16 M9 6V3h6v3 M6 6l1 15h10l1-15 M10 10v7 M14 10v7',
        shield: 'M12 3 4 6v6c0 5 8 9 8 9s8-4 8-9V6z',
    };
    function el(tag, cls, ...children) {
        const node = document.createElement(tag);
        if (cls) node.className = cls;
        node.append(...children.flat().filter(value => value != null && value !== false));
        return node;
    }
    const box = (cls, ...children) => el('div', cls, ...children);
    const span = (cls, value) => el('span', cls, value);
    const line = (...children) => box('line', ...children);
    const space = () => span('grow');
    function icon(name, cls = '') {
        const ns = 'http://www.w3.org/2000/svg', node = document.createElementNS(ns, 'svg'), path = document.createElementNS(ns, 'path');
        node.setAttribute('viewBox', '0 0 24 24');
        node.setAttribute('fill', 'none'); node.setAttribute('stroke', 'currentColor'); node.setAttribute('stroke-width', '1.9'); node.setAttribute('aria-hidden', 'true');
        if (cls) node.setAttribute('class', cls);
        path.setAttribute('d', paths[name] || paths.file); node.append(path); return node;
    }
    function button(label, fn, cls = '', glyph) {
        const node = el('button', cls, glyph && icon(glyph), label);
        node.type = 'button'; node.addEventListener('click', fn); return node;
    }
    function tool(label, fn, glyph, disabled = false) {
        const node = button('', fn, 'icon-button subtle', glyph); node.title = label; node.setAttribute('aria-label', label); node.disabled = disabled; return node;
    }
    function input(value, label, onInput, type = 'text', token = '') {
        const node = el(type === 'textarea' ? 'textarea' : 'input');
        if (type !== 'textarea') node.type = type;
        node.value = value; node.placeholder = label; node.setAttribute('aria-label', label);
        if (token) node.dataset.focus = token;
        node.addEventListener('input', () => onInput(node.value)); return node;
    }
    const field = (label, node) => el('label', 'field', span('', label), node);
    function select(label, options, value) {
        const node = el('select'); node.setAttribute('aria-label', label);
        options.forEach(([key, title]) => { const option = el('option', '', title); option.value = key; option.selected = key === value; node.append(option); });
        return node;
    }
    function tick(label, checked, onChange) {
        const node = el('input'); node.type = 'checkbox'; node.checked = checked; node.setAttribute('aria-label', label);
        node.addEventListener('click', event => event.stopPropagation());
        node.addEventListener('change', () => onChange(node.checked)); return node;
    }
    function notify(message) {
        notice.textContent = message; notice.hidden = false;
        clearTimeout(noticeTimer); noticeTimer = setTimeout(() => { notice.hidden = true; }, 4000);
        announcement.textContent = message;
    }
    function errorText(value) {
        const code = M.displayError(value);
        const messages = {
            operation_busy: ['Git ещё занят. Дождитесь завершения операции и повторите.', 'Git Is Still Busy. Wait for the Current Operation and Retry.'],
            git_conflict: ['Возник конфликт. Разрешите файлы и продолжите операцию либо прервите её.', 'A Conflict Occurred. Resolve the Files and Continue, or Abort the Operation.'],
            git_worktree_not_clean: ['Сначала сохраните изменения в коммите или тайнике.', 'Commit or Stash Your Changes First.'],
            git_operation_in_progress: ['Сначала завершите или прервите текущую операцию Git.', 'Complete or Abort the Current Git Operation First.'],
            git_lfs_unavailable: ['Git LFS не установлен. Установите его, затем повторите операцию.', 'Git LFS Is Not Installed. Install It, Then Retry.'],
            git_lfs_custom_hooks_require_manual_setup: ['В репозитории есть собственные Git hooks. Настройте Git LFS вручную, сохранив существующие hooks.', 'This Repository Has Custom Git Hooks. Configure Git LFS Manually and Preserve the Existing Hooks.'],
            git_pr_branch_has_local_changes: ['Локальная ветка PR содержит отличающиеся коммиты. Переименуйте её, чтобы сохранить работу, и повторите открытие PR.', 'The Local PR Branch Has Different Commits. Rename It to Preserve Your Work, Then Check Out the PR Again.'],
            git_pull_request_repository_mismatch: ['PR относится к другому репозиторию. Обновите состояние и проверьте репозиторий в настройках Apollo.', 'This PR Belongs to Another Repository. Refresh and Verify the Repository in Apollo Settings.'],
            github_authentication_required: ['Подключите GitHub в настройках Apollo.', 'Connect GitHub in Apollo Settings.'],
            github_forbidden_or_rate_limited: ['GitHub отклонил запрос. Проверьте права подключения и лимит запросов.', 'GitHub Rejected the Request. Check Connection Permissions and Rate Limits.'],
            github_not_found: ['GitHub не нашёл ресурс или у подключения нет доступа.', 'GitHub Could Not Find This Resource, or the Connection Has No Access.'],
            github_conflict: ['GitHub сообщил о конфликте. Обновите состояние перед повтором.', 'GitHub Reported a Conflict. Refresh Before Retrying.'],
            github_validation_failed: ['GitHub не принял данные. Проверьте ветки, заголовок и параметры.', 'GitHub Rejected These Values. Check Branches, Title, and Options.'],
            github_rate_limited: ['Достигнут лимит запросов GitHub. Повторите позже.', 'GitHub Rate Limit Reached. Try Again Later.'],
            github_unavailable: ['GitHub временно недоступен.', 'GitHub Is Temporarily Unavailable.'],
            github_request_failed: ['Запрос GitHub не выполнен. Проверьте сеть и подключение.', 'The GitHub Request Failed. Check Your Network and Connection.'],
            github_repository_required: ['Укажите владельца и имя репозитория в настройках Apollo.', 'Set the Repository Owner and Name in Apollo Settings.'],
            confirmation_required: ['Операция требует подтверждения. Откройте её заново.', 'This Operation Requires Confirmation. Open It Again.'],
            invalid_github_origin: ['Укажите HTTPS-адрес API GitHub или GitHub Enterprise.', 'Enter an HTTPS GitHub or GitHub Enterprise API Origin.'],
            invalid_github_configuration: ['Проверьте адрес API, владельца, имя репозитория и выбранное подключение GitHub.', 'Check the API Origin, Owner, Repository Name, and Selected GitHub Connection.'],
            repository_account_changed: ['Подключение GitHub для репозитория изменилось. Обновите состояние и проверьте аккаунт в настройках Apollo.', 'This Repository’s GitHub Connection Changed. Refresh and Verify the Account in Apollo Settings.'],
            repository_identity_changed: ['Адрес репозитория изменился. Обновите состояние и проверьте владельца и имя в настройках Apollo.', 'The Repository Destination Changed. Refresh and Verify Its Owner and Name in Apollo Settings.'],
            git_connection_origin_mismatch: ['Выбранное подключение GitHub не соответствует адресу remote. Проверьте подключение и адрес репозитория.', 'The Selected GitHub Connection Does Not Match This Remote. Check the Connection and Repository Destination.'],
            git_connection_multiple_remotes: ['Укажите один remote для выбранного подключения GitHub.', 'Choose One Remote for the Selected GitHub Connection.'],
            git_multiple_push_urls: ['У remote несколько адресов отправки. Проверьте их в настройках Git перед отправкой.', 'This Remote Has Multiple Push Destinations. Review Git Settings Before Pushing.'],
            git_remote_changed: ['Адрес remote изменился после подтверждения. Обновите состояние и повторно проверьте отправку.', 'The Remote Changed After Confirmation. Refresh and Review the Push Destination Again.'],
            invalid_image_response: ['Данные изображения не прошли проверку. Обновите сравнение.', 'Image Data Did Not Pass Validation. Refresh the Comparison.'],
            git_image_changed: ['Изображение изменилось во время загрузки. Повторите сравнение.', 'The Image Changed While Loading. Retry the Comparison.'],
            git_patch_path_mismatch: ['Блок изменений относится к другому файлу. Обновите diff.', 'This Patch Targets Another File. Refresh the Diff.'],
            state_not_saved: ['Не удалось сохранить состояние. Ваш ввод остаётся в этом окне.', 'State Could Not Be Saved. Your Input Remains in This View.'],
            cancelled: ['Операция остановлена. Проверьте состояние Git.', 'Operation Cancelled. Check Git State.'],
            publish_origin_exists: ['У репозитория уже есть origin. Используйте отправку изменений вместо повторной публикации.', 'This Repository Already Has an Origin. Push Changes Instead of Publishing Again.'],
            publish_no_commits: ['Создайте первый коммит перед публикацией.', 'Create the First Commit Before Publishing.'],
            publish_branch_required: ['Выберите локальную ветку перед публикацией.', 'Check Out a Local Branch Before Publishing.'],
            publish_partial: ['Публикация завершилась не полностью. Проверьте выполненные шаги ниже.', 'Publication Did Not Complete. Review the Completed Steps Below.'],
        };
        return messages[code] ? t(...messages[code]) : code;
    }
    function fail(value) { error = errorText(value) || t('Операция не выполнена.', 'The operation did not complete.'); render(); }
    function savedState() {
        return { drafts: Object.fromEntries([...drafts].slice(-32)), github: { origin: github.origin, connection: github.connection, gitAuthentication: github.gitAuthentication, owner: github.owner, name: github.name }, preferences: { diffMode: split ? 'split' : 'unified', view: page, theme: preferences.theme || 'host' } };
    }
    function flushPersist() { clearTimeout(persistTimer); bridge?.postMessage({ action: 'persist', state: savedState() }); }
    function persist() {
        const data = savedState();
        try { bridge?.setState?.(data); } catch { /* The Rust module remains the durable fallback. */ }
        clearTimeout(persistTimer); persistTimer = setTimeout(flushPersist, 300);
    }
    function saveDraft(values) {
        const previous = currentDraft();
        const next = { ...previous, ...values };
        for (const key of ['summary', 'description', 'coauthors']) next[key] = M.string(next[key]).slice(0, key === 'summary' ? 1000 : 16000);
        drafts.set(repo(), next); persist();
        const submit = document.querySelector('[data-commit-submit]');
        if (submit) submit.disabled = !!busy || !next.summary.trim() || stagedCount() === 0 || conflictCount() > 0;
        const count = document.querySelector('[data-summary-count]');
        if (count) { count.textContent = String(next.summary.length) + ' / 72'; count.classList.toggle('count-warning', next.summary.length > 72); }
    }
    function pumpRequests() {
        if (closed || activeRequest || !requestQueue.length) return;
        const job = requestQueue.shift(); activeRequest = job.id;
        job.timer = setTimeout(() => {
            pending.delete(job.id); activeRequest = null;
            job.reject(new Error(t('Время ожидания истекло. Проверьте состояние репозитория перед повтором.', 'The request timed out. Check repository state before retrying.'))); pumpRequests();
        }, job.timeout);
        bridge.postMessage({ action: 'relay', id: job.id, operation: job.operation, args: job.args });
    }
    function request(operation, args = {}, timeout = 120000) {
        if (!bridge || closed) return Promise.reject(new Error(t('Откройте Apollo внутри JDE. Соединения с модулем нет.', 'Open Apollo inside JDE. No module connection is available.')));
        const id = 'relay-' + (++serial);
        return new Promise((resolve, reject) => {
            const authentication = ['clone_repository', 'fetch', 'pull', 'push'].includes(operation) ? { origin: github.origin, connection: github.connection, gitAuthentication: github.gitAuthentication } : {};
            const job = { id, resolve, reject, operation, args: { repo: repo(), ...authentication, ...args }, timeout, timer: null };
            pending.set(id, job);
            if (operation === 'cancel' || operation === 'persist') {
                job.timer = setTimeout(() => { pending.delete(id); reject(new Error('request_timeout')); }, timeout);
                bridge.postMessage({ action: 'relay', id, operation, args: job.args });
            } else { requestQueue.push(job); pumpRequests(); }
        });
    }
    function resultHostAction(result) {
        const action = result?.hostAction;
        if (action && typeof action === 'object' && ['connect', 'disconnect', 'copy', 'export', 'relay_open_file', 'relay_open_external', 'relay_open_project'].includes(action.action)) bridge?.postMessage(action);
    }
    async function mutate(operation, args = {}, success) {
        if (busy) { notify(t('Дождитесь завершения текущей операции.', 'Wait for the current operation to finish.')); return null; }
        busy = operation; progress = 0; error = ''; lastFailure = null; const generation = ++operationGeneration;
        render();
        try {
            const result = await request(operation, args, 300000);
            if (generation !== operationGeneration) return null;
            resultHostAction(result);
            if (result?.configuration) github = { ...github, ...result.configuration };
            if (success) success(result);
            if (result?.state) applyState(result.state);
            await refresh(false);
            if (page === 'history') await loadHistory(true);
            else if (!['changes', 'conflicts'].includes(page)) await loadPageList();
            return result == null ? {} : result;
        } catch (value) { if (generation === operationGeneration) { lastFailure = value; fail(value); } return null; }
        finally { if (generation === operationGeneration) { busy = ''; progress = 0; render(); } }
    }
    async function refresh(showLoading = false) {
        const generation = repositoryGeneration, conflictsOnly = page === 'conflicts';
        if (showLoading) { loadingDiff = true; render(); }
        try {
            const value = await request('status', { limit: 500, conflictsOnly });
            if (generation !== repositoryGeneration || conflictsOnly !== (page === 'conflicts')) return;
            applyState(value?.state || value);
        } catch (value) {
            fail(value);
            // A non-Git project can still receive a link. Notify the user
            // instead of leaving the host waiting for a ready signal.
            if (generation === repositoryGeneration) bindLinks();
        }
        finally { if (showLoading) { loadingDiff = false; render(); } }
    }
    function applyState(value) {
        if (!value || typeof value !== 'object') return;
        if (!restored) {
            restored = true;
            Object.entries(value.drafts || {}).slice(-32).forEach(([path, draft]) => { if (!drafts.has(path) && draft && typeof draft === 'object') drafts.set(path, draft); });
            github = { ...github, ...value.github };
            const stored = value.preferences || preferences.preferences || {};
            split = stored.diffMode ? stored.diffMode === 'split' : !!preferences.split;
            if (['changes', 'history', 'branches', 'prs', 'stashes', 'tags', 'remotes'].includes(stored.view)) page = stored.view;
            preferences.theme = stored.theme || preferences.theme || 'host'; applyTheme(preferences.theme);
        }
        const firstData = snapshot.initialized === false && value.initialized !== false;
        const next = M.normalizeState(value), previous = repo();
        if ((firstData || next.repository?.path !== previous) && value.github) github = { ...github, ...value.github };
        snapshot = next;
        if (repo() !== previous) { repositoryGeneration++; ++diffGeneration; releaseImages(); file = ''; commit = null; history = []; diff = null; diffRows = []; selections.clear(); fileQuery = ''; scrolls.clear(); }
        // Status describes the worktree; History owns its commit/file selection.
        if (['changes', 'conflicts'].includes(page) && !snapshot.files.some(item => item.path === file)) file = snapshot.files[0]?.path || '';
        render();
        if ((page === 'changes' || page === 'conflicts') && file) { clearTimeout(diffTimer); diffTimer = setTimeout(loadDiff, 0); }
        else if ((firstData || repo() !== previous) && value.initialized !== false) { if (page === 'history') loadHistory(true); else loadPageList(); }
        // Wait for the repository read. An initial status refresh would otherwise
        // reset the incoming history selection or the branch filter.
        if (value.initialized !== false) bindLinks();
    }
    async function loadDiff() {
        if (!repo() || !file) return;
        const generation = ++diffGeneration, target = file, repository = repo(), side = staged, selectedCommit = commit?.oid || '';
        releaseImages(); loadingDiff = true; diff = null; diffCounts = [0, 0]; selections.clear(); renderDiffOnly();
        try {
            const result = await request('diff', { path: target, staged: side, ...(page === 'history' && selectedCommit ? { commit: selectedCommit } : {}) });
            if (generation !== diffGeneration || target !== file || repository !== repo()) return;
            diff = typeof result === 'string' ? { patch: result } : result || {};
            const parsed = M.parsePatch(diff.patch || diff.diff || '');
            diffRows = parsed.rows; diffCounts = [parsed.additions, parsed.deletions];
            loadingDiff = false; renderDiffOnly();
            if (diff.binary && /\.(png|jpe?g|gif|webp)$/i.test(target)) loadImages(generation, target, side, selectedCommit);
        } catch (value) { if (generation === diffGeneration) { loadingDiff = false; diff = { error: M.displayError(value) }; renderDiffOnly(); } }
    }
    function changePage(next, resource) {
        if (page === next && !resource) return;
        const previousPage = page;
        ++diffGeneration; ++historyGeneration; ++listGeneration; clearTimeout(queryTimer); releaseImages();
        page = next; compactPane = 'review'; pageFilter = ''; viewList = []; viewListHasMore = false; viewListLoading = false; selections.clear(); persist();
        if (resource?.type === 'branch') { pageFilter = resource.id; scrolls.delete('page-branches'); }
        const reloadFileScope = next === 'conflicts' || (next === 'changes' && previousPage === 'conflicts');
        if (reloadFileScope) { file = ''; diff = null; diffRows = []; loadingDiff = true; }
        if (next !== 'history') commit = null;
        render();
        if (reloadFileScope) refresh(true);
        else if (next === 'history') loadHistory(true, resource?.id);
        else if (['changes', 'conflicts'].includes(next)) { if (!snapshot.files.some(item => item.path === file)) file = snapshot.files[0]?.path || ''; loadDiff(); }
        else loadPageList();
    }
    function releaseImages() {
        if (image) { for (const side of ['before', 'after']) if (image[side]?.url) URL.revokeObjectURL(image[side].url); }
        image = null;
    }
    async function readImage(source, target, selectedCommit, generation) {
        const chunks = []; let offset = 0, identity, mime, total;
        while (generation === diffGeneration && !closed) {
            const value = await request('image_blob', { path: target, source, ...(selectedCommit ? { commit: selectedCommit } : {}), offset, ...(identity ? { identity } : {}) });
            if (generation !== diffGeneration || closed) return null;
            if (value.missing || value.unsupported || value.tooLarge) return value;
            if (!['image/png', 'image/jpeg', 'image/gif', 'image/webp'].includes(value.mime) || !Array.isArray(value.bytes) || !value.bytes.length || value.bytes.length > 49152 || value.offset !== offset || !Number.isSafeInteger(value.total) || value.total <= 0 || value.total > 8 * 1024 * 1024 || value.bytes.some(byte => !Number.isInteger(byte) || byte < 0 || byte > 255) || (identity && (identity !== value.identity || mime !== value.mime || total !== value.total))) throw new Error('invalid_image_response');
            identity = value.identity; mime = value.mime; total = value.total; chunks.push(Uint8Array.from(value.bytes)); offset += value.bytes.length;
            if (offset > value.total || (value.hasMore && offset === value.total)) throw new Error('invalid_image_response');
            if (!value.hasMore) { if (offset !== value.total) throw new Error('invalid_image_response'); return { url: URL.createObjectURL(new Blob(chunks, { type: value.mime })), total: offset }; }
            if (image) { image.loaded += value.bytes.length; renderDiffOnly(); }
        }
        return null;
    }
    async function loadImages(generation, target, side, selectedCommit) {
        image = { loading: true, loaded: 0 }; renderDiffOnly();
        try {
            const old = (selectedCommit ? commitFiles : snapshot.files).find(item => item.path === target)?.oldPath || target;
            const before = await readImage(selectedCommit ? 'commit_parent' : side ? 'head' : 'index', old, selectedCommit, generation);
            if (generation !== diffGeneration || !image) { if (before?.url) URL.revokeObjectURL(before.url); return; }
            image.before = before;
            const after = await readImage(selectedCommit ? 'commit' : side ? 'index' : 'worktree', target, selectedCommit, generation);
            if (generation !== diffGeneration || !image) { if (after?.url) URL.revokeObjectURL(after.url); return; }
            image.after = after; image.loading = false; renderDiffOnly();
        } catch (reason) { if (generation === diffGeneration && image) { image.loading = false; image.error = errorText(reason); renderDiffOnly(); } }
    }
    function renderImages() {
        const content = box('image-review');
        if (image.loading) { content.append(empty(t('Загружаем изображение', 'Loading Image'), Math.round(image.loaded / 1024) + ' KiB', [], 'file')); return content; }
        if (image.error) { content.append(empty(t('Изображение недоступно', 'Image Unavailable'), image.error, [button(t('Повторить', 'Retry'), loadDiff)], 'warning')); return content; }
        const bar = box('line image-toolbar', span('grow muted small', t('Изображения до и после изменения', 'Before and After')));
        bar.append(button(t('Рядом', 'Side by Side'), () => { imageMode = 'side'; renderDiffOnly(); }, imageMode === 'side' ? 'pill' : ''), button(t('Наложение', 'Overlay'), () => { imageMode = 'overlay'; renderDiffOnly(); }, imageMode === 'overlay' ? 'pill' : '')); content.append(bar);
        const pane = (value, label) => {
            const node = box('image-pane', span('image-label', label));
            if (value?.url) { const picture = el('img'); picture.src = value.url; picture.alt = label + ' · ' + file; picture.decoding = 'async'; node.append(picture); }
            else node.append(span('muted', value?.missing ? t('Файла нет', 'File Does Not Exist') : value?.tooLarge ? t('Изображение больше 8 МиБ', 'Image Exceeds 8 MiB') : t('Формат недоступен', 'Unsupported Format')));
            return node;
        };
        const grid = box('image-comparison ' + imageMode, pane(image.before, t('До', 'Before')), pane(image.after, t('После', 'After')));
        grid.style.setProperty('--image-position', imagePosition + '%'); content.append(grid);
        if (imageMode === 'overlay') { const slider = input(imagePosition, t('Положение сравнения', 'Comparison Position'), value => { imagePosition = +value; grid.style.setProperty('--image-position', imagePosition + '%'); }, 'range'); slider.min = '0'; slider.max = '100'; content.append(slider); }
        return content;
    }
    function focusCapture() {
        const node = document.activeElement;
        if (!node || !main.contains(node) || !node.dataset.focus) return null;
        return { token: node.dataset.focus, start: node.selectionStart, end: node.selectionEnd };
    }
    function focusRestore(previous) {
        if (!previous) return;
        const node = [...main.querySelectorAll('[data-focus]')].find(item => item.dataset.focus === previous.token);
        if (!node) return;
        node.focus({ preventScroll: true });
        if (typeof node.setSelectionRange === 'function' && previous.start != null) { try { node.setSelectionRange(previous.start, previous.end); } catch { /* Not every input type has a selection. */ } }
    }
    function disposeVirtuals() { virtualDisposers.forEach(dispose => dispose()); virtualDisposers.clear(); }
    function virtualList(items, rowHeight, renderRow, cls, key) {
        virtualDisposers.get(key)?.();
        const container = box('virtual ' + cls), spacer = box('virtual-spacer'), layer = box('virtual-layer');
        container.tabIndex = 0; container.setAttribute('aria-label', key === 'diff' ? t('Изменения файла', 'File diff') : key === 'files' ? t('Изменённые файлы', 'Changed files') : t('Список', 'List'));
        spacer.style.height = items.length * rowHeight + 'px'; spacer.append(layer); container.append(spacer);
        let frame = 0, disposed = false, last = '';
        function draw() {
            frame = 0; if (disposed) return;
            const range = M.windowRange(items.length, container.scrollTop, container.clientHeight || 400, rowHeight);
            const signature = `${range.start}:${range.end}`;
            if (signature === last) return; last = signature;
            const fragment = document.createDocumentFragment();
            for (let i = range.start; i < range.end; i++) { const row = renderRow(items[i], i); row.dataset.rowIndex = i; fragment.append(row); }
            layer.replaceChildren(fragment); layer.style.transform = `translateY(${range.start * rowHeight}px)`;
        }
        function scroll() { scrolls.set(key, container.scrollTop); if (!frame) frame = requestAnimationFrame(draw); }
        container.addEventListener('scroll', scroll, { passive: true });
        container.addEventListener('keydown', event => {
            if (!['ArrowDown', 'ArrowUp', 'Home', 'End', 'PageDown', 'PageUp'].includes(event.key) || !items.length || event.target.matches('input,textarea,select')) return;
            const activeRow = document.activeElement?.closest('[data-row-index]');
            let index = activeRow ? +activeRow.dataset.rowIndex : Math.floor(container.scrollTop / rowHeight);
            const step = Math.max(1, Math.floor(container.clientHeight / rowHeight));
            index = event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1 : index + ({ ArrowDown: 1, ArrowUp: -1, PageDown: step, PageUp: -step })[event.key];
            index = Math.max(0, Math.min(items.length - 1, index)); event.preventDefault();
            container.scrollTop = Math.max(0, Math.min(container.scrollTop, index * rowHeight));
            if ((index + 1) * rowHeight > container.scrollTop + container.clientHeight) container.scrollTop = (index + 1) * rowHeight - container.clientHeight;
            last = ''; draw(); layer.querySelector(`[data-row-index="${index}"]`)?.focus({ preventScroll: true });
        });
        const observer = new ResizeObserver(draw); observer.observe(container);
        queueMicrotask(() => { if (!disposed) { container.scrollTop = scrolls.get(key) || 0; draw(); } });
        virtualDisposers.set(key, () => { disposed = true; if (frame) cancelAnimationFrame(frame); observer.disconnect(); });
        return container;
    }
    function empty(title, body, actions = [], glyph = 'commit') {
        return box('empty', icon(glyph, 'empty-icon'), el('h2', '', title), body && el('p', '', body), actions.length > 0 && box('line wrap', actions));
    }
    function pane(node, name, label) {
        node.dataset.pane = name; node.setAttribute('role', 'region'); node.setAttribute('aria-label', label);
        node.hidden = innerWidth <= 760 && compactPane !== name; return node;
    }
    function focusDetailNavigation() {
        if (innerWidth <= 760) main.querySelector('[data-focus="pane-detail"]')?.focus({ preventScroll: true });
    }
    function renderPaneNavigation() {
        const nav = box('pane-navigation line'); nav.setAttribute('role', 'group'); nav.setAttribute('aria-label', t('Область просмотра', 'Visible Pane'));
        for (const [name, title, glyph] of [['review', page === 'history' ? t('Коммиты', 'Commits') : t('Файлы и коммит', 'Files and Commit'), page === 'history' ? 'history' : 'changes'], ['detail', page === 'history' ? t('Просмотр коммита', 'Commit Detail') : t('Изменения файла', 'File Diff'), 'code']]) {
            const node = button(title, () => { compactPane = name; render(); }, 'pane-button' + (compactPane === name ? ' active' : ''), glyph);
            node.dataset.focus = 'pane-' + name; node.setAttribute('aria-pressed', String(compactPane === name)); nav.append(node);
        }
        return nav;
    }
    function render() {
        if (closed) return;
        const previous = focusCapture(); disposeVirtuals();
        document.documentElement.lang = locale;
        const header = box('toolbar line');
        const tabs = box('tabs'); tabs.setAttribute('role', 'tablist'); tabs.setAttribute('aria-label', t('Разделы Apollo', 'Apollo Sections'));
        [['changes', 'changes'], ['history', 'history'], ['branches', 'branch'], ['prs', 'pr']].forEach(([name, glyph]) => {
            const node = button(labelPage(name), () => changePage(name), 'tab' + (page === name ? ' active' : ''), glyph);
            node.setAttribute('role', 'tab'); node.setAttribute('aria-selected', String(page === name)); node.disabled = !repo();
            node.dataset.focus = 'section-' + name;
            if (name === 'changes' && snapshot.files.length) node.append(span('badge', Number.isSafeInteger(snapshot.totalAll) ? snapshot.totalAll : Number.isSafeInteger(snapshot.total) ? snapshot.total : snapshot.files.length));
            node.addEventListener('keydown', event => {
                if (!['ArrowLeft', 'ArrowRight'].includes(event.key)) return;
                event.preventDefault(); const nodes = [...tabs.children]; const next = nodes[(nodes.indexOf(node) + (event.key === 'ArrowLeft' ? -1 : 1) + nodes.length) % nodes.length];
                const token = next.dataset.focus; next.click();
                main.querySelector(`[data-focus="${token}"]`)?.focus({ preventScroll: true });
            });
            tabs.append(node);
        });
        const sync = box('sync-controls line');
        for (const [operation, title, glyph, count] of [['pull', t('Загрузить', 'Pull'), 'down', snapshot.repository?.behind], ['push', t('Отправить', 'Push'), 'up', snapshot.repository?.ahead]]) {
            const node = button([span('sync-label', title), +count > 0 && span('badge', count)], () => mutate(operation), 'sync-button subtle', glyph);
            node.setAttribute('aria-label', title); node.title = title; node.disabled = !repo() || !!busy; sync.append(node);
        }
        const repositoryName = snapshot.repository?.name || repo().split('/').filter(Boolean).at(-1) || t('Репозиторий', 'Repository');
        const scope = [repositoryName, repo() && branch()].filter(Boolean).join(' · ');
        const context = button([icon('branch', 'scope-icon'), span('scope-repository truncate', repositoryName), repo() && span('scope-separator', '·'), repo() && span('scope-branch truncate', branch()), icon('chevron', 'scope-chevron')], repositoryActions, 'repository-context subtle');
        context.setAttribute('aria-label', t('Действия репозитория', 'Repository Actions') + ' · ' + scope);
        context.title = scope; sync.append(context);
        header.append(tabs, sync); main.replaceChildren(header);
        if (busy) main.append(renderStatus());
        if (error) main.append(box('error-panel', icon('warning'), el('pre', '', error), tool(t('Закрыть сообщение', 'Dismiss Error'), () => { error = ''; render(); }, 'close')));
        if (repo() && (activeOperation() || conflictCount())) {
            const name = activeOperation();
            const banner = box('conflict-banner line wrap', icon('warning'), span('grow', name ? t('Выполняется: ', 'In Progress: ') + name : t('Нужно разрешить конфликты', 'Conflicts Need Resolution')),
                button(t('Открыть конфликты', 'Review Conflicts'), () => changePage('conflicts'), 'subtle'));
            if (name) banner.append(button(t('Продолжить', 'Continue'), () => mutate('continue', { operation: name }), 'pill'), button(t('Прервать', 'Abort'), () => confirmMutation(t('Прервать операцию?', 'Abort Operation?'), t('Git попытается восстановить состояние до начала операции. Сначала сохраните открытые файлы.', 'Git will try to restore the state before this operation. Save open files first.'), 'abort', { operation: name }), 'danger'));
            main.append(banner);
        }
        if (!bridge) main.append(empty(t('Apollo работает внутри JDE', 'Apollo Runs Inside JDE'), t('Этот экран не подключён к Git. Откройте модуль в установленной JDE или Preview.', 'This view has no Git connection. Open the module in JDE or Preview.'), [], 'shield'));
        else if (!repo()) main.append(empty(t('Ваш код. Ваша история.', 'Your Code. Your History.'), t('Откройте репозиторий или клонируйте проект. Рабочие файлы остаются на вашем Mac.', 'Open a repository or clone a project. Your working files stay on your Mac.'), [button(t('Открыть репозиторий', 'Open Repository'), () => repositoryForm('add_repository'), 'primary', 'folder'), button(t('Клонировать', 'Clone'), () => repositoryForm('clone_repository'), '', 'down'), button(t('Создать', 'Create'), () => repositoryForm('create_repository'), '', 'plus')], 'branch'));
        else if (['changes', 'conflicts'].includes(page)) main.append(renderPaneNavigation(), renderChanges());
        else if (page === 'history') main.append(renderPaneNavigation(), renderHistory());
        else main.append(renderListPage());
        focusRestore(previous);
    }
    function renderStatus() {
        const status = box('operation-strip line'); status.setAttribute('role', 'status');
        status.append(box('operation line grow', span('truncate', t('Выполняется: ', 'Running: ') + busy), box('progress', (() => { const bar = box(''); bar.style.width = Math.max(0, Math.min(100, progress)) + '%'; return bar; })())), button(t('Остановить', 'Cancel'), async () => { try { await request('cancel'); notify(t('Запрошена остановка. Проверяем состояние Git.', 'Cancellation requested. Checking Git state.')); } catch (value) { fail(value); } }, 'subtle'));
        return status;
    }
    function renderChanges() {
        const content = box('content changes-content');
        content.append(pane(renderDiff(), 'detail', t('Изменения файла', 'File Diff')), pane(renderReview(), 'review', t('Файлы и коммит', 'Files and Commit'))); return content;
    }
    function renderReview() {
        const review = box('review');
        review.append(box('heading line', el('h2', 'grow', page === 'conflicts' ? t('Разрешение конфликтов', 'Resolve Conflicts') : t('Ваш коммит', 'Your Commit'))));
        const list = page === 'conflicts' ? activeFiles().filter(value => value.conflict) : activeFiles();
        const filter = input(fileQuery, pagedFiles() ? t('Фильтр загруженных файлов…', 'Filter Loaded Files…') : t('Найти файл…', 'Filter Files…'), value => { fileQuery = value; render(); }, 'search', 'file-filter'); filter.className = 'filter';
        const selectedCount = snapshot.files.filter(value => value.staged).length;
        const all = tick(t('Включить все загруженные файлы в коммит', 'Stage All Loaded Files'), selectedCount === snapshot.files.length && selectedCount > 0, on => mutate(on ? 'stage' : 'unstage', { paths: [...new Set(snapshot.files.filter(item => !item.conflict).flatMap(filePaths))] }));
        all.indeterminate = selectedCount > 0 && selectedCount < snapshot.files.length; all.disabled = !!busy || !snapshot.files.length;
        const counts = box('selection-copy muted small grow', span('', pagedFiles() ? t('Из загруженных: ', 'Of Loaded Files: ') + selectedCount + ' / ' + snapshot.files.length : t('В индексе: ', 'Staged: ') + selectedCount + ' / ' + snapshot.files.length));
        if (pagedFiles() && Number.isSafeInteger(snapshot.stagedTotal)) counts.append(span('', t('Всего в индексе: ', 'Total Staged: ') + snapshot.stagedTotal));
        review.append(box('selection-heading line', all, counts), filter);
        const files = virtualList(list, 38, renderFile, 'files', 'files'); review.append(files);
        if (!list.length) files.append(box('empty small', t('Нет файлов', 'No Files')));
        if (snapshot.hasMore || snapshot.has_more) { const more = button(t('Загрузить ещё файлы', 'Load More Files') + ' · ' + snapshot.files.length + '/' + snapshot.total, loadMoreFiles, 'subtle small'); more.dataset.loadMoreFiles = ''; review.append(more); }
        review.append(renderCommitForm()); return review;
    }
    function renderFile(item) {
        const row = box('file-row' + (item.path === file ? ' selected' : ''));
        row.tabIndex = 0; row.setAttribute('role', 'button'); row.setAttribute('aria-label', item.path); row.setAttribute('aria-pressed', String(item.path === file));
        const onSelect = () => { file = item.path; compactPane = 'detail'; staged = item.staged && (!item.worktreeStatus || item.worktreeStatus === ' '); selections.clear(); loadDiff(); render(); focusDetailNavigation(); };
        row.addEventListener('click', onSelect); row.addEventListener('keydown', event => { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); onSelect(); } });
        const check = tick(t('Включить в коммит: ', 'Stage: ') + item.path, item.staged, value => mutate(value ? 'stage' : 'unstage', { paths: filePaths(item) }));
        check.disabled = !!busy || item.conflict;
        check.indeterminate = item.staged && !!item.worktreeStatus && item.worktreeStatus !== ' ';
        const name = item.path.split('/').pop(), ext = (name.includes('.') ? name.split('.').pop() : '').slice(0, 3).toUpperCase() || '·';
        const status = item.conflict ? '!' : item.worktreeStatus === '?' || item.indexStatus === '?' || item.indexStatus === 'A' ? 'A' : item.indexStatus === 'D' || item.worktreeStatus === 'D' ? 'D' : item.indexStatus === 'R' ? 'R' : 'M';
        const info = box('file-info', span('file-type', ext), span('truncate', name)); info.title = item.oldPath ? item.oldPath + ' → ' + item.path : item.path;
        row.append(check, info, span('file-status ' + (status === 'A' ? 'added' : status === 'D' ? 'deleted' : ''), status));
        row.addEventListener('contextmenu', event => { event.preventDefault(); fileActions(item); });
        return row;
    }
    function renderCommitForm() {
        const values = currentDraft(), form = el('form', 'commit-form');
        form.addEventListener('submit', event => { event.preventDefault(); doCommit(); });
        const summary = input(values.summary, t('Кратко опишите изменения', 'Describe Your Changes'), value => saveDraft({ summary: value }), 'text', 'summary'); summary.maxLength = 1000;
        form.append(summary, button(t(draftDetails ? 'Скрыть подробности' : 'Описание и соавторы', draftDetails ? 'Hide Details' : 'Description and Co-authors'), () => { draftDetails = !draftDetails; render(); }, 'details-toggle'));
        if (draftDetails) {
            const description = input(values.description, t('Подробное описание', 'Description'), value => saveDraft({ description: value }), 'textarea', 'description'); description.maxLength = 16000;
            const coauthors = input(values.coauthors, t('Соавторы: Имя <email>, по одному в строке', 'Co-authors: Name <email>, One per Line'), value => saveDraft({ coauthors: value }), 'textarea', 'coauthors'); coauthors.maxLength = 16000;
            form.append(description, coauthors);
            form.append(el('label', 'line small muted', tick(t('Изменить последний коммит', 'Amend Last Commit'), values.amend, on => saveDraft({ amend: on })), t('Изменить последний коммит', 'Amend Last Commit')));
        }
        const submit = button(values.amend ? t('Изменить коммит', 'Amend Commit') : t('Создать коммит', 'Commit Changes'), () => {}, 'primary', 'check');
        submit.type = 'submit'; submit.dataset.commitSubmit = 'true'; submit.disabled = !!busy || !values.summary.trim() || stagedCount() === 0 || conflictCount() > 0;
        const counter = span(values.summary.length > 72 ? 'count-warning' : '', values.summary.length + ' / 72'); counter.dataset.summaryCount = 'true';
        form.append(submit, box('commit-footer', values.amend && span('truncate', t('Изменится последний коммит', 'Rewrites the Last Commit')), counter));
        return form;
    }
    async function doCommit() {
        if (busy || stagedCount() === 0) { notify(t('Сначала включите изменения в коммит.', 'Stage Changes Before Committing.')); return; }
        if (conflictCount() > 0) { notify(t('Сначала разрешите все конфликты в репозитории.', 'Resolve All Repository Conflicts Before Committing.')); return; }
        const draft = { ...currentDraft() };
        try { M.commitMessage(draft.summary, draft.description, draft.coauthors); } catch (value) { notify(value.message === 'empty_summary' ? t('Введите сообщение коммита.', 'Enter a Commit Summary.') : t('Соавтор указывается в формате: Имя <email>.', 'Use Name <email> for Each Co-author.')); return; }
        if (draft.amend) {
            const ok = await confirmDialog(t('Изменить последний коммит?', 'Amend the Last Commit?'), t('Хеш коммита изменится. Если он уже опубликован, синхронизация может потребовать отдельного решения.', 'The commit ID will change. If it has been published, synchronization may require a separate decision.'), t('Изменить', 'Amend'));
            if (!ok) return;
        }
        await mutate('commit', draft, () => { drafts.delete(repo()); persist(); notify(t('Коммит создан.', 'Commit Created.')); });
    }
    function renderDiff() {
        const center = box('center'); center.dataset.diffCenter = 'true';
        const selected = snapshot.files.find(item => item.path === file);
        const bar = box('sectionbar line', icon('file'), span('path truncate grow', file || t('Изменения', 'Changes')));
        if (page === 'history' && commit) bar.prepend(tool(t('Вернуться к коммиту', 'Back to Commit'), () => { file = ''; render(); }, 'undo'));
        if (file && page !== 'history') {
            const sides = box('line view-switch');
            [false, true].forEach(side => sides.append(button(t(side ? 'В индексе' : 'Рабочая копия', side ? 'Staged' : 'Working Tree'), () => { staged = side; loadDiff(); }, 'segment' + (staged === side ? ' active' : ''))));
            bar.append(sides);
        }
        bar.append(tool(t(split ? 'Единый diff' : 'Diff в две колонки', split ? 'Unified Diff' : 'Split Diff'), () => { split = !split; persist(); renderDiffOnly(); }, 'split'), tool(t('Действия файла', 'File Actions'), () => selected && fileActions(selected), 'more', !file)); center.append(bar);
        if (loadingDiff) center.append(empty(t('Сравниваем версии', 'Comparing Versions'), t('Интерфейс остаётся доступным.', 'You Can Keep Using the Interface.'), [], 'changes'));
        else if (!file) center.append(empty(t('Всё спокойно', 'All Clear'), t('Нет изменений для просмотра. Можно продолжать работу.', 'There Are No Changes to Review. Keep Building.'), [], 'check'));
        else if (diff?.error) center.append(empty(t('Не удалось показать изменения', 'Could Not Load the Diff'), diff.error, [button(t('Повторить', 'Retry'), loadDiff, '', 'refresh')], 'warning'));
        else if (image) center.append(renderImages());
        else if (diff?.binary || diff?.tooLarge || diff?.too_large) center.append(empty(diff.binary ? t('Двоичный файл', 'Binary File') : t('Большой файл', 'Large File'), t('Текстовое сравнение недоступно. Файл можно открыть в JDE или включить в коммит целиком.', 'A Text Diff Is Unavailable. Open This File in JDE or Stage the Complete File.'), selected?.worktreeStatus === 'D' || selected?.indexStatus === 'D' ? [] : [button(t('Открыть в JDE', 'Open in JDE'), () => mutate('open_file', { path: file, merge: !!selected?.conflict }), '', 'external')], 'file'));
        else if (!diffRows.length) center.append(empty(t('Нет различий на этой стороне', 'No Changes on This Side'), t('Переключитесь между рабочей копией и индексом.', 'Switch Between Working Tree and Staged Changes.'), [], 'check'));
        else {
            const rows = virtualList(diffRows, 23, renderDiffRow, 'diff', 'diff'); rows.setAttribute('aria-label', t('Diff. Пробел — выбрать строку.', 'Diff. Space Selects a Line.')); center.append(rows);
            if (diff?.truncated) center.append(el('p', 'small muted', t('Показана только часть большого diff. Частичное индексирование недоступно.', 'Only Part of This Large Diff Is Shown. Partial Staging Is Unavailable.')));
        }
        const footer = box('diff-footer line', span('mint', '+' + diffCounts[0]), span('muted', '−' + diffCounts[1]), space());
        if (selections.size && page !== 'history') footer.append(button((staged ? t('Убрать выбранные строки', 'Unstage Selected Lines') : t('Включить выбранные строки', 'Stage Selected Lines')) + ' · ' + selections.size, () => applySelection(), 'pill'));
        else footer.append(span('', t('Выберите изменённые строки для частичного коммита', 'Select Changed Lines for a Partial Commit')));
        center.append(footer); return center;
    }
    function renderDiffOnly() {
        const target = main.querySelector('[data-diff-center]');
        if (!target) { render(); return; }
        const focus = focusCapture();
        target.replaceWith(pane(renderDiff(), 'detail', page === 'history' ? t('Просмотр коммита', 'Commit Detail') : t('Изменения файла', 'File Diff')));
        // Virtual rows are attached in their layout microtask.
        queueMicrotask(() => focusRestore(focus));
    }
    function renderDiffRow(row) {
        if (row.kind === 'hunk') {
            const bar = box('code-row hunk', span('truncate', row.text));
            if (page !== 'history' && !diff?.truncated) bar.append(button(staged ? t('Убрать блок', 'Unstage Hunk') : t('Включить блок', 'Stage Hunk'), () => applySelection(diffRows.filter(item => item.hunk === row.hunk && ['add', 'remove'].includes(item.kind)).map(item => item.source)), ''));
            return bar;
        }
        const changed = ['add', 'remove'].includes(row.kind), chosen = selections.has(row.source);
        const node = box('code-row ' + row.kind + (changed ? ' changed' : '') + (chosen ? ' chosen' : '') + (split ? ' split' : ''));
        if (split) {
            const old = box('cell', span('number', row.oldLine == null ? '' : row.oldLine), span('code', row.kind === 'add' ? '' : row.text));
            const next = box('cell', span('number', row.newLine == null ? '' : row.newLine), span('code', row.kind === 'remove' ? '' : row.text));
            node.append(old, next);
        } else node.append(span('number', row.oldLine == null ? '' : row.oldLine), span('number', row.newLine == null ? '' : row.newLine), span('sign', row.kind === 'add' ? '+' : row.kind === 'remove' ? '−' : ''), span('code', row.text));
        node.tabIndex = 0;
        node.dataset.focus = 'diff-line-' + row.source;
        if (changed && page !== 'history' && !diff?.truncated) {
            node.setAttribute('role', 'checkbox'); node.setAttribute('aria-checked', String(chosen));
            const toggle = () => { if (selections.has(row.source)) selections.delete(row.source); else selections.add(row.source); renderDiffOnly(); };
            node.addEventListener('click', toggle); node.addEventListener('keydown', event => { if (event.key === ' ' || event.key === 'Enter') { event.preventDefault(); toggle(); } });
        }
        return node;
    }
    async function applySelection(sources = [...selections]) {
        if (!sources.length || !diff || diff.truncated) return;
        const patch = M.selectedPatch(diff.patch || diff.diff || '', sources, staged);
        if (!patch) return;
        await mutate(staged ? 'unstage_patch' : 'stage_patch', { path: file, patch });
    }
    async function loadHistory(reset = false, linkedCommit = '') {
        if (!repo() || page !== 'history') return;
        const generation = ++historyGeneration, target = repo(), skip = reset ? 0 : historyOffset;
        if (reset) { history = []; historyOffset = 0; hasMore = false; commit = null; commitFiles = []; file = ''; scrolls.delete('history'); } viewListLoading = true; render();
        try {
            const result = await request(historyFile ? 'file_history' : historyComparison ? 'compare' : 'history', { skip, limit: 100, query: historyQuery, ...(historyComparison || {}), ...(historyFile ? { path: historyFile } : {}) });
            if (generation !== historyGeneration || target !== repo() || page !== 'history') return;
            const records = M.array(result?.commits || result?.history || result);
            const next = M.appendPageWindow(history, records, skip, 3000);
            history = next.items; historyOffset = next.fetched;
            if (next.dropped) scrolls.set('history', Math.max(0, (scrolls.get('history') || 0) - next.dropped * 65));
            hasMore = records.length > 0 && (result?.hasMore === true || result?.has_more === true || (result?.hasMore == null && records.length === 100));
            if (linkedCommit) {
                // Commit files can be looked up by hash even outside this page.
                const match = history.find(item => item.oid === linkedCommit);
                selectCommit(match || { oid: linkedCommit, summary: t('Коммит из Mission', 'Commit From Mission') }, true);
            } else if (!commit && history.length) selectCommit(history[0]);
        } catch (value) { fail(value); }
        finally { if (generation === historyGeneration) { viewListLoading = false; render(); } }
    }
    async function selectCommit(value, reveal = false) {
        if (reveal) compactPane = 'detail';
        commit = value; file = ''; diff = null; commitFiles = []; commitFilesHasMore = false; selections.clear(); render();
        if (reveal) focusDetailNavigation();
        await loadCommitFiles(false);
    }
    async function loadCommitFiles(more = false) {
        const target = commit?.oid || commit?.id || commit?.hash; const generation = repositoryGeneration;
        if (!target) return;
        try {
            const result = await request('commit_files', { commit: target, offset: more ? commitFiles.length : 0, limit: 500 });
            if (generation !== repositoryGeneration || (commit?.oid || commit?.id || commit?.hash) !== target) return;
            const records = M.array(result?.files || result?.changes || result).map(M.normalizeFile);
            commitFiles = more ? commitFiles.concat(records) : records;
            commitFilesHasMore = result.hasMore === true || (result.hasMore == null && records.length === 500); render();
        } catch (value) { fail(value); }
    }
    function renderHistory() {
        const content = box('content history-content'), listPane = box('history-pane');
        listPane.append(box('heading line', el('h2', '', t('История коммитов', 'Commit History'))));
        if (historyComparison) listPane.append(box('line sectionbar', span('truncate grow', historyComparison.from + ' → ' + historyComparison.to), tool(t('Закончить сравнение', 'End Comparison'), () => { historyComparison = null; loadHistory(true); }, 'close')));
        if (historyFile) listPane.append(box('line sectionbar', span('truncate grow', historyFile), tool(t('Показать всю историю', 'Show All History'), () => { historyFile = ''; loadHistory(true); }, 'close')));
        if (historyOffset > history.length) listPane.append(box('line sectionbar', span('small muted grow', t('Коммиты ', 'Commits ') + (historyOffset - history.length + 1) + '–' + historyOffset), tool(t('К новым коммитам', 'Back to Newest Commits'), () => loadHistory(true), 'up', viewListLoading)));
        const filter = input(historyQuery, t('Поиск в истории…', 'Search History…'), value => { historyQuery = value; clearTimeout(queryTimer); queryTimer = setTimeout(() => loadHistory(true), 220); }, 'search', 'history-query'); filter.className = 'filter';
        listPane.append(filter, virtualList(history, 65, value => {
            const oid = value.oid || value.id || value.hash || '', row = button('', () => selectCommit({ ...value, oid }, true), 'history-row' + (commit?.oid === oid ? ' selected' : ''));
            row.append(span('commit-node'), box('history-copy', el('strong', '', value.summary || value.subject || oid), span('meta', (value.author?.name || value.author || '') + ' · ' + oid.slice(0, 7)))); return row;
        }, 'history-list', 'history'));
        if (hasMore) { const more = button(t('Загрузить ещё', 'Load More'), () => loadHistory(false), 'subtle'); more.disabled = viewListLoading; listPane.append(more); }
        if (!commit) content.append(pane(empty(viewListLoading ? t('Загружаем историю', 'Loading History') : t('История начинается здесь', 'History Starts Here'), t('Коммиты этого репозитория появятся здесь.', 'Commits in This Repository Will Appear Here.'), [], 'history'), 'detail', t('Просмотр коммита', 'Commit Detail')));
        else if (file) {
            content.append(pane(renderDiff(), 'detail', t('Просмотр коммита', 'Commit Detail')));
        } else {
            const details = box('center detail-scroll', box('commit-details',
                box('line', icon('commit'), span('badge mono', (commit.oid || '').slice(0, 12)), space(), tool(t('Открыть на GitHub', 'Open on GitHub'), () => mutate('open_host', { target: 'commit', commit: commit.oid }), 'external'), tool(t('Действия коммита', 'Commit Actions'), () => commitActions(commit), 'more')),
                el('h2', '', commit.summary || commit.subject || ''),
                el('p', '', [commit.author?.name || commit.author || '', commit.date || commit.timestamp || ''].filter(Boolean).join(' · ')),
                el('pre', 'body', commit.body || commit.description || ''),
                box('line wrap', button(t('Отменить коммит', 'Revert Commit'), () => confirmMutation(t('Создать отменяющий коммит?', 'Create a Revert Commit?'), t('Исходный коммит останется в истории.', 'The Original Commit Will Remain in History.'), 'revert', { commit: commit.oid }), 'subtle', 'undo'), button(t('Перенести в текущую ветку', 'Cherry-pick to Current Branch'), () => confirmMutation(t('Перенести коммит?', 'Cherry-pick Commit?'), commit.summary || '', 'cherry_pick', { commit: commit.oid }), 'subtle', 'branch')),
                el('h3', '', t('Изменённые файлы', 'Changed Files')),
                virtualList(commitFiles, 45, item => button([icon('file'), span('truncate grow', item.path), span('file-status', item.indexStatus || item.status || 'M')], () => { file = item.path; compactPane = 'detail'; staged = false; render(); loadDiff(); }, 'repository-item'), 'commit-files', 'commit-files'),
                commitFilesHasMore && button(t('Загрузить ещё файлы', 'Load More Files'), () => loadCommitFiles(true), 'subtle', 'down')));
            content.append(pane(details, 'detail', t('Просмотр коммита', 'Commit Detail')));
        }
        content.append(pane(listPane, 'review', t('История коммитов', 'Commit History')));
        return content;
    }
    async function loadMoreFiles() {
        const target = repo(), generation = repositoryGeneration, conflictsOnly = page === 'conflicts';
        try {
            const result = await request('status', { offset: snapshot.files.length, limit: 500, conflictsOnly });
            if (generation !== repositoryGeneration || target !== repo() || conflictsOnly !== (page === 'conflicts')) return;
            const next = M.normalizeState(result?.state || result);
            const byPath = new Map(snapshot.files.map(item => [item.path, item]));
            next.files.forEach(item => byPath.set(item.path, item));
            snapshot = { ...snapshot, ...next, files: [...byPath.values()] }; render();
        } catch (value) { fail(value); }
    }
    async function loadPageList(more = false) {
        // Event listeners pass their Event argument; only an explicit true pages.
        more = more === true;
        if (!repo()) return;
        const generation = ++listGeneration, targetPage = page, repository = repo();
        const operation = { branches: 'branches_page', stashes: 'stashes_page', tags: 'tags_page', remotes: 'remotes', prs: 'pull_requests' }[page];
        if (!operation) return;
        if (!more) { viewList = []; viewListOffset = 0; viewListHasMore = false; viewListNextPage = 1; scrolls.delete('page-' + page); }
        viewListLoading = true; render();
        try {
            const result = await request(operation, { ...(page === 'prs' ? github : {}), offset: more ? viewListOffset : 0, limit: 500, page: more ? viewListNextPage : 1 });
            if (generation !== listGeneration || targetPage !== page || repository !== repo()) return;
            const records = M.array(result?.[operation] || result?.items || result?.pullRequests || result);
            const next = M.appendPageWindow(viewList, records, viewListOffset, 10000);
            viewList = next.items; viewListOffset = next.fetched;
            if (next.dropped) scrolls.set('page-' + page, Math.max(0, (scrolls.get('page-' + page) || 0) - next.dropped * (innerWidth <= 630 ? 112 : 78)));
            const batchSize = page === 'prs' ? (Number(result?.pageSize) || 5) : 500;
            viewListNextPage = Number(result?.nextPage) || Math.floor(viewListOffset / batchSize) + 1;
            viewListHasMore = records.length > 0 && (result?.hasMore === true || (result?.hasMore == null && records.length === batchSize));
        } catch (value) { if (generation === listGeneration) fail(value); }
        finally { if (generation === listGeneration) { viewListLoading = false; render(); } }
    }
    function renderListPage() {
        const panel = box('center'), actions = box('sectionbar line', icon(page === 'branches' ? 'branch' : page === 'prs' ? 'pr' : page === 'remotes' ? 'globe' : page === 'tags' ? 'tag' : 'stash'), el('h3', 'grow', labelPage(page)));
        const create = { branches: [t('Создать ветку', 'New Branch'), newBranch], stashes: [t('Сохранить в тайник', 'Stash Changes'), stashForm], tags: [t('Создать тег', 'New Tag'), tagForm], remotes: [t('Добавить remote', 'Add Remote'), () => remoteForm()], prs: [t('Создать PR', 'Create PR'), prForm] }[page];
        if (create) actions.append(button(create[0], create[1], 'pill', 'plus'));
        if (page === 'tags') actions.append(tool(t('Получить теги', 'Fetch Tags'), () => mutate('fetch', { tags: true }), 'down'), tool(t('Отправить все теги', 'Push All Tags'), () => confirmMutation(t('Отправить все локальные теги?', 'Push All Local Tags?'), t('Все локальные теги будут отправлены в origin. Существующие удалённые теги не перезаписываются.', 'All Local Tags Will Be Pushed to Origin. Existing Remote Tags Are Not Overwritten.'), 'push', { tags: true }), 'up'));
        actions.append(tool(t('Обновить', 'Refresh'), loadPageList, 'refresh', viewListLoading));
        panel.append(actions);
        const filter = input(pageFilter, viewListHasMore || viewListOffset > viewList.length ? t('Найти в загруженных…', 'Filter Loaded Items…') : t('Найти…', 'Filter…'), value => { pageFilter = value; render(); }, 'search', 'page-filter');
        const filterBar = box('sectionbar line', filter);
        if (page === 'prs') filterBar.append(tool(t('Подключение GitHub', 'GitHub Connection'), settingsDialog, 'settings'));
        panel.append(filterBar);
        if (viewListOffset > viewList.length) panel.append(box('line sectionbar', span('small muted grow', t('Записи ', 'Items ') + (viewListOffset - viewList.length + 1) + '–' + viewListOffset), tool(t('К первым записям', 'Back to First Items'), () => loadPageList(false), 'up', viewListLoading)));
        const records = viewList.filter(value => JSON.stringify([value.name, value.ref, value.summary, value.title, value.number]).toLocaleLowerCase().includes(pageFilter.toLocaleLowerCase()));
        if (viewListLoading) panel.append(empty(t('Загружаем данные', 'Loading'), t('Можно переключиться в другой раздел.', 'You Can Switch to Another Section.'), [], 'refresh'));
        else if (!records.length) panel.append(empty(pageFilter ? t('Ничего не найдено', 'No Matches') : page === 'prs' ? t('Нет открытых Pull Request', 'No Open Pull Requests') : t('Здесь пока пусто', 'Nothing Here Yet'), page === 'prs' ? t('Подключите GitHub и укажите репозиторий в настройках Apollo.', 'Connect GitHub and Set Your Repository in Apollo Settings.') : t('Измените фильтр или создайте новый элемент.', 'Change Your Filter or Create an Item.'), [], page === 'prs' ? 'pr' : 'branch'));
        else panel.append(virtualList(records, innerWidth <= 630 ? 112 : 78, renderListCard, 'list-page', 'page-' + page));
        if (viewListHasMore) { const more = button(t('Загрузить ещё', 'Load More'), () => loadPageList(true), 'load-more', 'down'); more.disabled = viewListLoading; panel.append(more); }
        return panel;
    }
    function renderListCard(value) {
        const card = box('list-card'), copy = box('description'), actions = box('actions');
        card.style.height = innerWidth <= 630 ? '104px' : '70px'; card.tabIndex = 0;
        if (page === 'branches') {
            copy.append(box('line card-title', el('strong', 'grow', value.name), value.current && span('badge', t('Текущая', 'Current'))), el('p', 'truncate', value.upstream || value.oid || (value.remote ? t('Удалённая ветка', 'Remote Branch') : t('Локальная ветка', 'Local Branch'))));
            if (!value.current) actions.append(button(t('Переключиться', 'Switch'), () => switchBranch(value), 'pill'), tool(t('Слить в текущую ветку', 'Merge into Current Branch'), () => confirmMutation(t('Слить ветку?', 'Merge Branch?'), value.name + ' → ' + branch(), 'merge', { branch: value.name }), 'branch'));
            actions.append(tool(t('Действия ветки', 'Branch Actions'), () => branchActions(value), 'more'));
            card.prepend(icon('branch'));
        } else if (page === 'stashes') {
            copy.append(el('strong', '', value.summary || value.message || value.ref), el('p', '', [value.ref, value.date].filter(Boolean).join(' · ')));
            const index = Number(/\{(\d+)\}/.exec(value.ref || value.name || '')?.[1] || 0);
            actions.append(button(t('Восстановить', 'Apply'), () => confirmMutation(t('Восстановить изменения?', 'Apply Stashed Changes?'), t('Запись останется в тайнике. При конфликте изменения можно разрешить вручную.', 'The Stash Entry Will Remain Available. Resolve Any Conflicts Manually.'), 'stash_apply', { index }), 'pill'), tool(t('Удалить из тайника', 'Drop Stash'), () => confirmMutation(t('Удалить запись тайника?', 'Drop Stash Entry?'), value.summary || value.ref, 'stash_drop', { index }), 'trash'));
            card.prepend(icon('stash'));
        } else if (page === 'tags') {
            copy.append(el('strong', '', value.name), el('p', 'truncate', value.message || value.oid || ''));
            actions.append(tool(t('Удалить тег', 'Delete Tag'), () => confirmMutation(t('Удалить локальный тег?', 'Delete Local Tag?'), value.name, 'delete_tag', { name: value.name, remote: false }), 'trash'));
            card.prepend(icon('tag'));
        } else if (page === 'remotes') {
            copy.append(el('strong', '', value.name), el('p', 'truncate', M.displayError(value.url || value.fetch || '')));
            actions.append(tool(t('Изменить remote', 'Edit Remote'), () => remoteForm(value), 'settings'), tool(t('Удалить remote', 'Remove Remote'), () => confirmMutation(t('Удалить remote?', 'Remove Remote?'), t('Локальные файлы и удалённый репозиторий не будут удалены.', 'Local Files and the Hosted Repository Will Remain.'), 'remove_remote', { name: value.name }), 'trash'));
            card.prepend(icon('globe'));
        } else {
            copy.append(el('strong', '', '#' + value.number + ' · ' + (value.title || '')), el('p', 'truncate', [value.head?.ref || value.head, '→', value.base?.ref || value.base, value.draft ? t('Черновик', 'Draft') : '', value.state, value.checks || ''].filter(value => typeof value === 'string').join(' ')));
            actions.append(button(t('Открыть', 'Review'), () => prDetails(value), 'pill'), tool(t('Переключиться на PR', 'Check Out PR'), () => confirmMutation(t('Открыть ветку PR?', 'Check Out Pull Request?'), value.title || '', 'checkout_pull_request', { ...github, number: value.number }), 'branch'));
            card.prepend(icon('pr'));
        }
        const title = copy.querySelector('strong'); if (title) title.title = title.textContent;
        card.append(copy, actions); return card;
    }
    function showDialog(title, body, buttons = [], width) {
        if (modal.open) modal.close('cancel');
        dialogReturnFocus = document.activeElement;
        modal.replaceChildren(box('dialog-head line', el('h2', 'grow', title), tool(t('Закрыть', 'Close'), () => modal.close('cancel'), 'close')), box('dialog-body', ...body, buttons.length > 0 && box('dialog-footer', buttons)));
        modal.style.width = width || '';
        modal.showModal();
        const onClose = () => { if (dialogReturnFocus?.isConnected) dialogReturnFocus.focus({ preventScroll: true }); };
        modal.addEventListener('close', onClose, { once: true });
    }
    function confirmDialog(title, message, action = t('Подтвердить', 'Confirm')) {
        return new Promise(resolve => {
            const approve = button(action, () => modal.close('confirmed'), 'primary');
            showDialog(title, [el('p', 'dialog-help', message)], [button(t('Отмена', 'Cancel'), () => modal.close('cancel'), 'subtle'), approve]);
            modal.addEventListener('close', () => resolve(modal.returnValue === 'confirmed'), { once: true });
        });
    }
    async function confirmMutation(title, message, operation, args) {
        if (await confirmDialog(title, message)) return mutate(operation, { ...args, confirmed: true });
        return null;
    }
    function actionMenu(title, actions) {
        const menu = box('menu-list');
        actions.forEach(action => {
            if (!action) { menu.append(span('separator')); return; }
            const [label, fn, glyph, disabled] = action;
            const node = button(label, () => { modal.close('action'); fn(); }, '', glyph); node.disabled = !!disabled; menu.append(node);
        });
        showDialog(title, [menu], [], 'min(410px, calc(100% - 32px))');
    }
    function formDialog(title, specs, operation, makeArgs, help = '', options = {}) {
        const fields = {}, inputs = [], initial = {}, message = el('p', 'dialog-error'); message.setAttribute('role', 'alert');
        specs.forEach(spec => {
            let node;
            if (spec.type === 'select') node = select(spec.label, spec.options, spec.value || spec.options[0]?.[0]);
            else if (spec.type === 'checkbox') node = tick(spec.label, !!spec.value, () => {});
            else node = input(spec.value || '', spec.placeholder || spec.label, () => {}, spec.type || 'text');
            if (spec.required) node.required = true;
            if (spec.maxLength) node.maxLength = spec.maxLength;
            fields[spec.key] = node; initial[spec.key] = spec.value;
            const label = field(spec.label, node); if (spec.type === 'checkbox') label.classList.add('inline');
            inputs.push(label);
        });
        const submit = button(options.action || t('Продолжить', 'Continue'), async () => {
            if (Object.values(fields).some(node => !node.reportValidity())) return;
            const values = Object.fromEntries(specs.map(spec => [spec.key, spec.type === 'checkbox' ? fields[spec.key].checked : fields[spec.key].value]));
            let args;
            try { args = makeArgs(values); } catch (value) { message.textContent = errorText(value); return; }
            if (options.confirm) {
                // Keep the filled form intact until the separate confirmation
                // is accepted; the safety decision is still broker-enforced.
                if (!fields.confirmation?.checked) { message.textContent = t('Подтвердите выбранное действие.', 'Confirm the Selected Action.'); return; }
            }
            submit.disabled = true; message.textContent = '';
            const result = await mutate(operation, args);
            if (result !== null) { modal.close('success'); options.success?.(result, args); }
            else {
                submit.disabled = false; message.textContent = error || t('Операция не выполнена.', 'Operation Failed.');
                const recovery = lastFailure?.recovery;
                if (operation === 'publish_repository' && recovery) {
                    message.append(el('p', '', recovery.originConfigured ? t('GitHub-репозиторий создан и origin настроен. Повторите только отправку ветки.', 'The GitHub Repository Exists and Origin Is Configured. Retry Only the Branch Push.') : recovery.remoteCreationUncertain ? t('Ответ GitHub потерян: репозиторий мог быть создан. Проверьте аккаунт перед повторной публикацией.', 'The GitHub Reply Was Lost: the Repository May Exist. Check Your Account Before Publishing Again.') : recovery.remoteCreated ? t('GitHub-репозиторий создан, но локальный origin не настроен. Проверьте его перед продолжением.', 'The GitHub Repository Was Created, but Local Origin Is Not Configured. Review It Before Continuing.') : t('Проверьте состояние перед повтором.', 'Review the State Before Retrying.')));
                    if (recovery.originConfigured) {
                        submit.disabled = true;
                        message.append(button(t('Повторить отправку', 'Retry Push'), async () => { const result = await mutate('push', { repo: recovery.repo, remote: 'origin', branch: recovery.branch, publish: true, expectedUrl: recovery.repository?.cloneUrl }); if (result !== null) modal.close('success'); }, 'primary', 'up'));
                    } else if (recovery.remoteCreated || recovery.remoteCreationUncertain) submit.disabled = true;
                }
            }
        }, 'primary');
        const form = el('form'); form.append(...inputs); form.addEventListener('submit', event => { event.preventDefault(); submit.click(); });
        form.style.display = 'contents';
        showDialog(title, [help && el('p', 'dialog-help', help), form, message], [button(t('Отмена', 'Cancel'), () => modal.close('cancel'), 'subtle'), submit]);
        return { fields, submit, initial };
    }
    function repositoryMenu() {
        const items = snapshot.repositories.map(value => button(box('grow', span('', value.name || value.path), el('p', '', value.path)), async () => {
            modal.close('action'); await mutate('select_repository', { path: value.path });
        }, 'repository-item', 'folder'));
        const menu = box('menu-list', ...items,
            span('separator'), button(t('Открыть папку проекта…', 'Open Project Folder…'), () => { modal.close(); bridge?.postMessage({ action: 'relay_open_project' }); }, '', 'folder'),
            button(t('Добавить репозиторий…', 'Add Repository…'), () => repositoryForm('add_repository'), '', 'plus'),
            button(t('Клонировать репозиторий…', 'Clone Repository…'), () => repositoryForm('clone_repository'), '', 'down'),
            button(t('Создать репозиторий…', 'Create Repository…'), () => repositoryForm('create_repository'), '', 'branch'));
        const search = input('', t('Найти репозиторий…', 'Find Repository…'), value => items.forEach(item => { item.hidden = !item.textContent.toLocaleLowerCase().includes(value.toLocaleLowerCase()); }), 'search');
        showDialog(t('Репозитории', 'Repositories'), [search, menu]);
    }
    function repositoryForm(operation, cloneUrl = '') {
        const title = operation === 'clone_repository' ? t('Клонировать репозиторий', 'Clone Repository') : operation === 'create_repository' ? t('Новый репозиторий', 'New Repository') : t('Добавить репозиторий', 'Add Repository');
        const specs = [];
        if (operation === 'clone_repository') specs.push({ key: 'url', label: t('URL репозитория', 'Repository URL'), value: cloneUrl, required: true, placeholder: 'https://github.com/owner/project.git' });
        specs.push({ key: 'path', label: t('Папка в текущем доверенном проекте', 'Folder Within the Trusted Project'), value: operation === 'add_repository' ? '.' : '', required: true });
        if (operation === 'create_repository') specs.push({ key: 'name', label: t('Название', 'Name') }, { key: 'defaultBranch', label: t('Начальная ветка', 'Initial Branch'), value: 'main', required: true });
        formDialog(title, specs, operation, values => values, t('Доступ ограничен доверенной папкой проекта. Чтобы работать с другой папкой, откройте её через выбор проекта JDE.', 'Access Is Scoped to the Trusted Project. To Use Another Folder, Open It Through JDE’s Project Picker.'));
    }
    function repositoryActions() {
        actionMenu(t('Репозиторий', 'Repository'), [
            [t('Репозиторий: ', 'Repository: ') + (snapshot.repository?.name || repo() || t('Выбрать…', 'Choose…')), repositoryMenu, 'folder'],
            [t('Ветка: ', 'Branch: ') + branch(), () => changePage('branches'), 'branch', !repo()],
            [t('Настройки Apollo', 'Apollo Settings'), settingsDialog, 'settings'],
            [t('Обновить состояние', 'Refresh Repository'), () => refresh(), 'refresh', !repo() || !!busy],
            null,
            [t('Получить изменения (Fetch)', 'Fetch'), () => mutate('fetch'), 'down'],
            [t('Загрузить и объединить (Pull)', 'Pull'), () => mutate('pull'), 'down'],
            [t('Отправить изменения (Push)', 'Push'), () => mutate('push'), 'up'],
            [t('Опубликовать текущую ветку', 'Publish Current Branch'), () => mutate('push', { publish: true }), 'branch'],
            [t('Отправить с проверкой lease…', 'Force Push With Lease…'), () => confirmMutation(t('Отправить переписанную историю?', 'Push Rewritten History?'), t('Это изменит опубликованную историю. Проверка lease защитит от перезаписи неизвестных удалённых изменений.', 'This Rewrites Published History. The Lease Check Protects Unseen Remote Changes.'), 'push', { forceWithLease: true }), 'warning'],
            null,
            [t('Тайники', 'Stashes'), () => changePage('stashes'), 'stash'],
            [t('Теги', 'Tags'), () => changePage('tags'), 'tag'],
            [t('Удалённые репозитории', 'Remotes'), () => changePage('remotes'), 'globe'],
            [t('Git LFS и подмодули', 'Git LFS and Submodules'), repositoryTools, 'code'],
            [t('Восстановить отменённые изменения…', 'Recover Discarded Changes…'), recoveryForm, 'undo'],
            [t('Уведомления GitHub', 'GitHub Notifications'), notificationsDialog, 'pr'],
            null,
            [t('Открыть на GitHub', 'Open on GitHub'), () => mutate('open_host', { target: 'repository' }), 'external'],
            [t('Опубликовать репозиторий…', 'Publish Repository…'), publishForm, 'up'],
            [t('Создать форк на GitHub…', 'Fork on GitHub…'), forkForm, 'branch'],
            [t('Отменить последний коммит…', 'Undo Last Commit…'), () => confirmMutation(t('Отменить последний коммит?', 'Undo Last Commit?'), t('Изменения вернутся в рабочую копию. Сначала убедитесь, что коммит ещё не опубликован.', 'Changes Return to the Working Tree. First Verify That the Commit Has Not Been Published.'), 'undo_commit', {}), 'undo'],
            [t('Убрать из списка…', 'Remove From List…'), () => confirmMutation(t('Убрать репозиторий из списка?', 'Remove Repository From the List?'), t('Файлы на диске останутся на месте.', 'Files on Disk Will Be Kept.'), 'remove_repository', { path: repo() }), 'close'],
        ]);
    }
    function fileActions(item) {
        actionMenu(item.path, [
            [t('Открыть в JDE', 'Open in JDE'), () => mutate('open_file', { path: item.path }), 'external', item.worktreeStatus === 'D' || item.indexStatus === 'D'],
            [t('История файла', 'File History'), () => { historyFile = item.path; historyComparison = null; historyQuery = ''; changePage('history'); }, 'history'],
            item.conflict && [t('Открыть редактор слияния', 'Open Merge Editor'), () => mutate('open_file', { path: item.path, merge: true }), 'branch', item.worktreeStatus === 'D' || item.indexStatus === 'D'],
            [item.staged ? t('Убрать из индекса', 'Unstage File') : t('Включить в коммит', 'Stage File'), () => mutate(item.staged ? 'unstage' : 'stage', { paths: filePaths(item) }), 'check'],
            item.conflict && [t('Отметить конфликт разрешённым', 'Mark Conflict Resolved'), () => confirmMutation(t('Отметить файл разрешённым?', 'Mark This File as Resolved?'), t('Текущее содержимое файла будет добавлено в индекс. Проверьте его перед продолжением.', 'The File’s Current Contents Will Be Staged. Review Them Before Continuing.'), 'stage', { paths: [item.path] }), 'check'],
            null,
            [t('Отбросить изменения файла…', 'Discard File Changes…'), async () => {
                const result = await confirmMutation(t('Отбросить изменения?', 'Discard Changes?'), item.path + '\n\n' + t('Git сохранит резервную копию изменений в тайнике восстановления. Несохранённый текст редактора сюда не входит.', 'Git Will Save a Recovery Stash. Unsaved Editor Text Is Not Included.'), 'discard', { paths: filePaths(item) });
                if (result?.recovery) notify(t('Сохранена копия восстановления: ', 'Recovery Copy Saved: ') + result.recovery);
            }, 'trash'],
        ].filter(value => value !== false));
    }
    function newBranch() {
        formDialog(t('Новая ветка', 'New Branch'), [{ key: 'name', label: t('Имя ветки', 'Branch Name'), required: true }, { key: 'start', label: t('Начать от', 'Start From'), value: 'HEAD', required: true }], 'create_branch', values => values, t('После создания ветку можно открыть из списка.', 'After Creation, You Can Switch to the Branch From the List.'));
    }
    function switchBranch(value) {
        if (snapshot.files.length) formDialog(t('Переключиться на ', 'Switch to ') + value.name, [
            { key: 'changes', label: t('Ваши изменения', 'Your Uncommitted Changes'), type: 'select', value: 'keep', options: [['keep', t('Попробовать перенести в новую ветку', 'Try to Bring Changes to the New Branch')], ['stash', t('Сначала сохранить в тайник', 'Stash Changes First')]] }
        ], 'switch_branch', values => ({ name: value.name, changes: values.changes, confirmed: values.changes === 'stash' }), t('Git откажет в переключении, если ваши изменения могут быть перезаписаны.', 'Git Refuses to Switch if Your Changes Would Be Overwritten.'));
        else mutate('switch_branch', { name: value.name, changes: 'keep' });
    }
    function bindLinks() {
        if (linksBound || !window.jdeLinks) return;
        linksBound = true;
        window.jdeLinks.bind(bridge, fromMission, 1);
    }
    function fromMission({ source, type, data }) {
        if (source !== 'mission') return;
        if (!repo() || snapshot.initialized === false)
            return notify(t('Откройте проект с репозиторием Git и повторите действие.', 'Open a Git project and try again.'));
        if (busy || modal.open) return notify(t('Завершите действие в Apollo и откройте ссылку снова.', 'Finish the current action in Apollo and reopen the link.'));
        // Mission Git references refer to the project root, even if Apollo also
        // tracks other repositories. Never perform an operation on a nested one.
        if (repo() !== '.') return notify(t('Выберите корневой репозиторий в Apollo и повторите действие.', 'Select the project root repository in Apollo and try again.'));
        if (type === 'branch' && /^[A-Z][A-Z0-9]{0,11}-[1-9]\d{0,15}$/.test(data.task) && M.validMissionBranch(data.branch)) {
            formDialog(t('Новая ветка · ', 'New Branch · ') + data.task, [
                { key: 'name', label: t('Имя ветки', 'Branch Name'), value: data.branch, required: true, maxLength: 255 }
            ], 'create_branch', values => {
                if (repo() !== '.' || !M.validMissionBranch(values.name)) throw new Error(t('Проверьте имя ветки.', 'Check the branch name.'));
                return { repo: '.', name: values.name, start: 'HEAD' };
            }, t('Создадим локальную ветку от HEAD без переключения. После создания её можно связать с задачей в Mission.',
                'Create a local branch from HEAD without switching. You can then link it to the task in Mission.'), {
                action: t('Создать ветку', 'Create Branch'),
                success: (_, args) => window.jdeLinks.send('mission', 'branchCreated', { task: data.task, branch: args.name })
            });
        } else if (type === 'resource' && data.type === 'branch' && M.validMissionBranch(data.id)) {
            changePage('branches', data);
        } else if (type === 'resource' && data.type === 'commit' && /^[a-f0-9]{7,64}$/i.test(data.id)) {
            historyComparison = null; historyFile = ''; historyQuery = '';
            changePage('history', { id: data.id.toLowerCase() });
        } else notify(t('Проверьте ссылку в Mission.', 'Check the reference in Mission.'));
    }
    function missionActions(type, id) {
        if (!window.jdeLinks || repo() !== '.' || !(type === 'branch' ? M.validMissionBranch(id) : /^[a-f0-9]{7,64}$/i.test(id))) return [];
        const label = type === 'branch' ? id : 'Git · ' + id.slice(0, 12);
        return [[t('Связать с задачей Mission', 'Link to Mission Task'),
            () => window.jdeLinks.send('mission', 'attach', { type, id, label }), type]];
    }
    function branchActions(value) {
        actionMenu(value.name, [
            ...missionActions('branch', value.name),
            [t('Сравнить с текущей веткой', 'Compare With Current Branch'), () => { historyComparison = { from: branch(), to: value.name }; historyFile = ''; historyQuery = ''; if (page === 'history') loadHistory(true); else changePage('history'); }, 'changes'],
            [t('Слить в текущую ветку…', 'Merge into Current Branch…'), () => confirmMutation(t('Слить ветку?', 'Merge Branch?'), value.name + ' → ' + branch(), 'merge', { branch: value.name }), 'branch', value.current],
            [t('Перебазировать текущую на эту…', 'Rebase Current Branch onto This…'), () => confirmMutation(t('Перебазировать ветку?', 'Rebase Branch?'), t('Хеши переносимых коммитов изменятся.', 'The IDs of Replayed Commits Will Change.'), 'rebase', { branch: value.name }), 'branch', value.current],
            [t('Переименовать…', 'Rename…'), () => formDialog(t('Переименовать ветку', 'Rename Branch'), [{ key: 'newName', label: t('Новое имя', 'New Name'), required: true, value: value.name }], 'rename_branch', values => ({ branch: value.name, name: values.newName })), 'settings', value.remote],
            [t('Удалить ветку…', 'Delete Branch…'), () => confirmMutation(t('Удалить локальную ветку?', 'Delete Local Branch?'), t('Git откажет, если в ветке есть неслитые коммиты. Принудительное удаление не выполняется.', 'Git Refuses if the Branch Has Unmerged Commits. This Does Not Force Deletion.'), 'delete_branch', { name: value.name, force: false }), 'trash', value.current || value.remote],
        ]);
    }
    function stashForm() {
        formDialog(t('Сохранить изменения в тайник', 'Stash Changes'), [{ key: 'message', label: t('Описание', 'Description') }, { key: 'includeUntracked', label: t('Включить неотслеживаемые файлы', 'Include Untracked Files'), type: 'checkbox', value: true }], 'stash_push', values => values);
    }
    function tagForm() {
        formDialog(t('Создать тег', 'Create Tag'), [{ key: 'name', label: t('Имя', 'Name'), required: true }, { key: 'target', label: t('Коммит', 'Commit'), value: 'HEAD', required: true }, { key: 'message', label: t('Аннотация (необязательно)', 'Annotation (Optional)') }], 'create_tag', values => values);
    }
    function remoteForm(value) {
        formDialog(value ? t('Изменить remote', 'Edit Remote') : t('Новый remote', 'Add Remote'), [{ key: 'name', label: t('Имя', 'Name'), value: value?.name || 'origin', required: true }, { key: 'url', label: 'URL', value: value?.url || '', required: true }], 'set_remote', values => values, t('Пароли и токены не следует добавлять в URL. Используйте подключение GitHub или системный менеджер учётных данных.', 'Do Not Put Passwords or Tokens in the URL. Use a GitHub Connection or the System Credential Manager.'));
    }
    function commitActions(value) {
        actionMenu((value.oid || '').slice(0, 12), [
            ...missionActions('commit', value.oid),
            [t('Создать отменяющий коммит…', 'Revert Commit…'), () => confirmMutation(t('Отменить изменения коммита?', 'Revert This Commit?'), value.summary || '', 'revert', { commit: value.oid }), 'undo'],
            [t('Перенести коммит…', 'Cherry-pick Commit…'), () => confirmMutation(t('Перенести коммит?', 'Cherry-pick Commit?'), value.summary || '', 'cherry_pick', { commit: value.oid }), 'branch'],
            [t('Создать ветку отсюда…', 'Create Branch Here…'), () => formDialog(t('Новая ветка', 'New Branch'), [{ key: 'name', label: t('Имя', 'Name'), required: true }], 'create_branch', values => ({ ...values, start: value.oid })), 'plus'],
            [t('Сбросить ветку к коммиту…', 'Reset Branch to Commit…'), () => formDialog(t('Сбросить текущую ветку', 'Reset Current Branch'), [
                { key: 'mode', label: t('Что сделать с изменениями', 'Keep Changes As'), type: 'select', value: 'mixed', options: [['mixed', t('Оставить в рабочей копии', 'Unstaged Working Changes')], ['soft', t('Оставить в индексе', 'Staged Changes')]] },
                { key: 'confirmation', label: t('Понимаю, что история ветки изменится', 'I Understand This Changes Branch History'), type: 'checkbox' }
            ], 'reset', values => ({ commit: value.oid, mode: values.mode, confirmed: values.confirmation }), t('Рабочие файлы сохраняются. Хеш вершины ветки изменится. Публиковавшуюся историю сначала обсудите с соавторами.', 'Working Files Are Preserved. The Branch Tip Changes. Coordinate Rewriting Published History With Collaborators.'), { confirm: true }), 'warning'],
            [t('Объединить коммиты…', 'Squash Commits…'), () => historyEditForm('squash', value), 'commit'],
            [t('Изменить порядок коммитов…', 'Reorder Commits…'), () => historyEditForm('reorder', value), 'history'],
            [t('Открыть на GitHub', 'Open on GitHub'), () => mutate('open_host', { target: 'commit', commit: value.oid }), 'external'],
        ]);
    }
    function historyEditForm(operation, value) {
        formDialog(operation === 'squash' ? t('Объединить коммиты', 'Squash Commits') : t('Изменить порядок коммитов', 'Reorder Commits'), [
            { key: 'commits', label: t('Полные хеши от старого к новому, каждый с новой строки', 'Full Commit IDs, Oldest to Newest, One per Line'), type: 'textarea', value: value.oid || '', required: true },
            ...(operation === 'squash' ? [{ key: 'message', label: t('Сообщение объединённого коммита', 'Squashed Commit Message'), value: value.summary || '', required: true }] : []),
            { key: 'confirmation', label: t('Подтверждаю переписывание локальной истории', 'I Confirm Rewriting Local History'), type: 'checkbox' }
        ], operation, values => ({ commits: values.commits.split(/\s+/).filter(Boolean), count: values.commits.split(/\s+/).filter(Boolean).length, summary: values.message || '', confirmed: values.confirmation }), t('Нужны чистая рабочая копия и подходящая непрерывная цепочка локальных коммитов. Git проверит допустимость операции до изменения истории.', 'This Requires a Clean Working Tree and a Suitable Continuous Local Commit Chain. Git Validates the Operation Before Changing History.'), { confirm: true });
    }
    function prForm() {
        formDialog(t('Новый Pull Request', 'New Pull Request'), [{ key: 'title', label: t('Заголовок', 'Title'), required: true }, { key: 'body', label: t('Описание', 'Description'), type: 'textarea' }, { key: 'head', label: t('Из ветки', 'Head Branch'), value: branch(), required: true }, { key: 'base', label: t('В ветку', 'Base Branch'), value: 'main', required: true }, { key: 'draft', label: t('Создать черновик', 'Create as Draft'), type: 'checkbox', value: true }], 'create_pull_request', values => ({ ...github, ...values }));
    }
    async function prDetails(value) {
        const details = box('menu-list', el('h3', '', value.title || ''), el('p', 'dialog-help', value.body || ''), span('badge', '#' + value.number));
        showDialog(t('Pull Request ', 'Pull Request ') + value.number, [details], [button(t('Открыть на GitHub', 'Open on GitHub'), () => mutate('open_host', { target: 'pull_request', number: value.number }), '', 'external'), button(t('Открыть ветку', 'Check Out Branch'), async () => { modal.close(); await confirmMutation(t('Переключиться на PR?', 'Check Out This PR?'), value.title || '', 'checkout_pull_request', { ...github, number: value.number }); }, 'primary', 'branch')]);
        const number = value.number, target = repo();
        try {
            const result = await request('pull_request_details', { ...github, number });
            if (!modal.open || target !== repo() || !details.isConnected) return;
            if (result?.body) details.querySelector('p').textContent = result.body;
            const checks = await request('checks', { ...github, number, commit: result?.headOid || value.headOid || result?.head?.sha || value.head?.sha });
            if (!modal.open || !details.isConnected) return;
            M.array(checks?.check_runs || checks?.checks || checks).slice(0, 100).forEach(check => {
                const row = box('line wrap', icon(check.conclusion === 'success' ? 'check' : check.conclusion === 'failure' ? 'warning' : 'history'), span('grow', check.name || ''), span('badge', check.conclusion || check.status || ''));
                const url = M.string(check.url || check.details_url);
                if (url.startsWith('https://')) row.append(tool(t('Открыть подробности проверки', 'Open Check Details'), () => bridge?.postMessage({ action: 'relay_open_external', url }), 'external'));
                const runId = /\/actions\/runs\/(\d+)(?:\/|\?|$)/.exec(url)?.[1];
                if (runId) row.append(tool(t('Повторить запуск проверок', 'Rerun Checks'), () => confirmMutation(t('Повторить проверки?', 'Rerun Checks?'), t('GitHub повторно запустит workflow. Нужны права на запись в Actions.', 'GitHub Will Rerun the Workflow. Actions Write Permission Is Required.'), 'rerun_checks', { ...github, runId: Number(runId) }), 'refresh'));
                details.append(row);
            });
        } catch (reason) { if (details.isConnected) details.append(el('p', 'dialog-error', errorText(reason))); }
    }
    function publishForm() {
        formDialog(t('Опубликовать на GitHub', 'Publish on GitHub'), [{ key: 'name', label: t('Имя репозитория', 'Repository Name'), value: snapshot.repository?.name || '', required: true }, { key: 'description', label: t('Описание', 'Description') }, { key: 'private', label: t('Приватный репозиторий', 'Private Repository'), type: 'checkbox', value: true }, { key: 'confirmation', label: t('Проверил файлы и готов отправить их на GitHub', 'I Reviewed the Files and Am Ready to Send Them to GitHub'), type: 'checkbox' }], 'publish_repository', values => ({ ...github, ...values, confirmed: values.confirmation }), t('Публикация отправит историю и файлы на GitHub. Проверьте секреты и личные данные до продолжения.', 'Publishing Sends History and Files to GitHub. Review Secrets and Personal Data Before Continuing.'), { confirm: true, action: t('Опубликовать', 'Publish') });
    }
    function forkForm() {
        formDialog(t('Создать форк на GitHub', 'Fork on GitHub'), [{ key: 'organization', label: t('Организация (пусто — личный аккаунт)', 'Organization (Empty for Your Account)') }, { key: 'defaultBranchOnly', label: t('Только основная ветка', 'Default Branch Only'), type: 'checkbox', value: true }, { key: 'confirmation', label: t('Создать копию на GitHub', 'Create a Copy on GitHub'), type: 'checkbox' }], 'fork_repository', values => ({ ...github, ...values, confirmed: values.confirmation }), t('Локальные файлы не меняются. После создания форка можно выбрать папку для клонирования.', 'Local Files Stay Unchanged. After the Fork Is Created, Choose Where to Clone It.'), { confirm: true, success: result => {
            const value = result.repository;
            showDialog(t('Форк создан', 'Fork Created'), [el('p', 'dialog-help', value?.fullName || '')], [button(t('Закрыть', 'Close'), () => modal.close()), button(t('Клонировать форк', 'Clone Fork'), () => repositoryForm('clone_repository', value?.cloneUrl || ''), 'primary', 'down')]);
        } });
    }
    function recoveryForm() {
        formDialog(t('Восстановить отменённые изменения', 'Recover Discarded Changes'), [{ key: 'recovery', label: t('Хеш копии восстановления', 'Recovery Copy Commit ID'), required: true }], 'restore_discard', values => values, t('Используйте хеш, показанный после отмены изменений. Копии также видны в списке тайников. При конфликте запись сохраняется.', 'Use the ID Shown After Discarding Changes. Recovery Copies Also Appear in Stashes. A Conflict Keeps the Recovery Entry.'));
    }
    async function repositoryTools() {
        const lfs = el('pre', 'tool-output', t('Проверяем Git LFS…', 'Checking Git LFS…'));
        const modules = el('pre', 'tool-output', t('Проверяем подмодули…', 'Checking Submodules…'));
        showDialog(t('Git LFS и подмодули', 'Git LFS and Submodules'), [el('h3', '', 'Git LFS'), lfs, box('line wrap', button(t('Установить LFS в репозиторий', 'Set Up Repository LFS'), () => confirmMutation(t('Настроить Git LFS?', 'Set Up Git LFS?'), t('Git LFS должен быть установлен в системе. Будет настроен хук этого репозитория.', 'Git LFS Must Be Installed on Your System. This Configures the Repository Hook.'), 'lfs_install', {})), button(t('Получить LFS-объекты', 'Fetch LFS Objects'), () => mutate('lfs_fetch')), button(t('Обновить LFS-файлы', 'Pull LFS Files'), () => mutate('lfs_pull')), button(t('Отслеживать шаблон…', 'Track File Pattern…'), () => formDialog(t('Отслеживать файлы через LFS', 'Track Files With LFS'), [{ key: 'pattern', label: t('Шаблон файлов', 'File Pattern'), placeholder: '*.psd', required: true }], 'lfs_track', values => values, t('Изменения .gitattributes нужно проверить и включить в коммит отдельно.', 'Review and Stage the Resulting .gitattributes Change Separately.')))), el('h3', '', t('Подмодули', 'Submodules')), modules, button(t('Инициализировать или обновить…', 'Initialize or Update…'), () => formDialog(t('Обновить подмодули', 'Update Submodules'), [{ key: 'path', label: t('Путь (пусто — все подмодули)', 'Path (Empty for All Submodules)') }, { key: 'confirmation', label: t('Подтверждаю обновление вложенных репозиториев', 'I Confirm Updating Nested Repositories'), type: 'checkbox' }], 'submodule_update', values => ({ ...values, init: true, recursive: true, confirmed: values.confirmation }), t('Подмодули обновятся к коммитам, записанным в основном репозитории. Git не должен перезаписать локальные изменения.', 'Submodules Will Use the Commits Recorded by the Parent Repository. Git Must Preserve Local Changes.'), { confirm: true }))]);
        try { const result = await request('lfs_status'); if (lfs.isConnected) lfs.textContent = result.output || (result.available ? t('Git LFS доступен.', 'Git LFS Is Available.') : t('Git LFS не установлен.', 'Git LFS Is Not Installed.')); } catch (reason) { if (lfs.isConnected) lfs.textContent = errorText(reason); }
        try { const result = await request('submodules'); if (modules.isConnected) modules.textContent = result.output || t('Подмодулей нет.', 'No Submodules.'); } catch (reason) { if (modules.isConnected) modules.textContent = errorText(reason); }
    }
    async function notificationsDialog() {
        const list = box('menu-list', el('p', 'dialog-help', t('Загружаем уведомления…', 'Loading Notifications…')));
        showDialog(t('Уведомления GitHub', 'GitHub Notifications'), [list]);
        try {
            const result = await request('notifications', github); if (!list.isConnected) return;
            const records = M.array(result.notifications); list.replaceChildren();
            if (!records.length) list.append(el('p', 'dialog-help', t('Новых уведомлений нет.', 'No New Notifications.')));
            records.slice(0, 50).forEach(item => list.append(box('notification-row', el('h3', '', item.title || ''), el('p', 'small', [item.repository, item.reason, item.updatedAt].filter(Boolean).join(' · ')))));
        } catch (reason) { if (list.isConnected) list.replaceChildren(el('p', 'dialog-error', errorText(reason))); }
    }
    async function settingsDialog() {
        const origin = input(github.origin, t('Адрес API GitHub', 'GitHub API Origin'), () => {});
        const owner = input(github.owner, t('Владелец репозитория', 'Repository Owner'), () => {});
        const name = input(github.name, t('Имя репозитория', 'Repository Name'), () => {});
        const connection = input(github.connection, t('Имя подключения', 'Connection Name'), () => {});
        const gitAuthentication = select(t('Авторизация Git', 'Git Authentication'), [['system', t('Системный credential helper / SSH', 'Git Credential Helper / SSH')], ['connection', t('Подключение GitHub в JDE', 'JDE GitHub Connection')]], github.gitAuthentication || 'system');
        const accountStatus = el('p', 'dialog-help', t('Проверяем подключение…', 'Checking Connection…'));
        const account = box('line wrap', button(t('Подключить GitHub', 'Connect GitHub'), async () => {
            github = { ...github, connection: connection.value.trim() || 'github', origin: origin.value.trim(), owner: owner.value.trim(), name: name.value.trim(), enterprise: origin.value.trim() !== 'https://api.github.com' }; persist();
            try { const result = await request('github_login', github); if (result?.configuration) github = { ...github, ...result.configuration }; gitAuthentication.value = github.gitAuthentication || 'connection'; persist(); resultHostAction(result); accountStatus.textContent = t('Завершите подключение в окне JDE.', 'Complete the Connection in the JDE Dialog.'); } catch (value) { accountStatus.textContent = errorText(value); }
        }, 'pill', 'shield'), button(t('Отключить', 'Disconnect'), async () => {
            try { const result = await request('github_logout', { ...github, origin: origin.value.trim() }); resultHostAction(result); accountStatus.textContent = t('Отключение запрошено.', 'Disconnection Requested.'); } catch (value) { accountStatus.textContent = errorText(value); }
        }, 'subtle'));
        const configList = box('menu-list'), message = el('p', 'dialog-error');
        const theme = select(t('Оформление', 'Appearance'), [['host', t('Как в JDE', 'Follow JDE')], ['moon', t('Лунная пыль', 'Moon Dust')], ['eclipse', t('Затмение', 'Eclipse')], ['sea', t('Морская пена', 'Sea Foam')], ['frost', t('Иней', 'Frost')], ['pine', t('Хвоя', 'Pine')]], preferences.theme || 'host');
        theme.addEventListener('change', () => { preferences.theme = theme.value; applyTheme(theme.value); persist(); });
        const language = select(t('Язык', 'Language'), [['en', 'English'], ['ru', 'Русский']], locale);
        language.addEventListener('change', () => { locale = language.value; render(); });
        showDialog(t('Настройки Apollo', 'Apollo Settings'), [el('h3', '', 'GitHub'), field(t('Адрес API', 'API Origin'), origin), box('line', field(t('Владелец', 'Owner'), owner), field(t('Репозиторий', 'Repository'), name)), field(t('Имя подключения', 'Connection Name'), connection), field(t('Авторизация Git', 'Git Authentication'), gitAuthentication), account, accountStatus, el('h3', '', t('Внешний вид', 'Appearance')), field(t('Тема', 'Theme'), theme), field(t('Язык', 'Language'), language), el('h3', '', t('Git в этом репозитории', 'Git in This Repository')), configList, message], [button(t('Готово', 'Done'), async () => {
            github = { ...github, connection: connection.value.trim() || 'github', gitAuthentication: gitAuthentication.value, origin: origin.value.trim(), owner: owner.value.trim(), name: name.value.trim(), enterprise: origin.value.trim() !== 'https://api.github.com' }; persist();
            try { await request('github_config', github); flushPersist(); modal.close(); } catch (value) { message.textContent = errorText(value); }
        }, 'primary')]);
        try {
            const status = await request('github_status', github); if (accountStatus.isConnected) accountStatus.textContent = status?.authenticated || status?.connected ? t('Подключено: ', 'Connected: ') + (status.login || status.user?.login || 'GitHub') : t('Аккаунт не подключён.', 'No Account Connected.');
        } catch (value) { if (accountStatus.isConnected) accountStatus.textContent = errorText(value); }
        if (!repo()) return;
        try {
            const values = await request('get_config');
            if (!configList.isConnected) return;
            [['user.name', t('Автор коммитов', 'Commit Author')], ['user.email', t('Email автора', 'Author Email')], ['core.autocrlf', t('Окончания строк (autocrlf)', 'Line Endings (autocrlf)')], ['pull.rebase', t('Rebase при Pull', 'Rebase on Pull')], ['commit.gpgsign', t('Подписывать коммиты', 'Sign Commits')]].forEach(([key, title]) => {
                const node = input(M.string(values?.[key]), title, () => {});
                configList.append(field(title, box('line', node, button(t('Сохранить', 'Save'), async () => { try { await request('set_config', { key, value: node.value }); notify(t('Настройка сохранена.', 'Setting Saved.')); } catch (value) { message.textContent = errorText(value); } }, 'pill'))));
            });
        } catch (value) { if (configList.isConnected) configList.append(el('p', 'dialog-error', errorText(value))); }
    }
    function applyTheme(name) {
        const root = document.documentElement;
        const palettes = {
            moon: { bg: '#2b3242', surface: '#252b39', well: '#242b3a', ink: '#dce5f6', muted: '#a9b8d2', mint: '#9aefd4', red: '#ffa1b0', green: '#9de0c1', blue: '#a2c6fc', amber: '#f8cc8b' },
            eclipse: { bg: '#13171e', surface: '#10141b', well: '#1b2029', ink: '#e1e7f2', muted: '#a3b0c5', mint: '#9aefd4', red: '#ff9bac', green: '#8fdbb1', blue: '#9ac2ff', amber: '#f8c884' },
            sea: { bg: '#e0eee8', surface: '#d5e6de', well: '#edf5ef', ink: '#273f3b', muted: '#526b64', mint: '#247562', red: '#a33c50', green: '#216347', blue: '#355f91', amber: '#815d27' },
            frost: { bg: '#e3ecf7', surface: '#d9e3f0', well: '#eff4fb', ink: '#2c405f', muted: '#546a85', mint: '#287665', red: '#a73b50', green: '#2d7253', blue: '#365e9b', amber: '#805f2b' },
            pine: { bg: '#1d3632', surface: '#172d29', well: '#24423c', ink: '#dcece3', muted: '#a9c5b7', mint: '#a2ebca', red: '#f79b9f', green: '#9ddebc', blue: '#a1cbe8', amber: '#f1cc86' },
        };
        for (const key of ['bg', 'surface', 'well', 'ink', 'muted', 'mint', 'red', 'green', 'blue', 'amber']) root.style.removeProperty('--' + key);
        if (palettes[name]) for (const [key, value] of Object.entries(palettes[name])) root.style.setProperty('--' + key, value);
        root.style.colorScheme = ['sea', 'frost'].includes(name) ? 'light' : 'dark';
    }
    window.addEventListener('message', event => {
        const data = event.data;
        if (!data || typeof data !== 'object') return;
        if (data.kind === 'response') {
            const job = pending.get(data.id); if (!job) return;
            clearTimeout(job.timer); pending.delete(data.id);
            if (activeRequest === data.id) activeRequest = null;
            if (data.ok === true) job.resolve(data.result);
            else { const reason = new Error(M.displayError(data.error || 'operation_failed')); if (data.error?.recovery) reason.recovery = data.error.recovery; job.reject(reason); }
            // Dispatch the next request only after consumers apply the result.
            queueMicrotask(pumpRequests);
        } else if (data.kind === 'state' || data.kind === 'init') {
            if (data.locale) locale = data.locale.startsWith('ru') ? 'ru' : 'en';
            if (data.state) applyState(data.state);
            else render();
            if (data.state?.initialized === false) refresh();
        } else if (data.kind === 'progress') {
            progress = Number(data.percent) || 0;
            const current = main.querySelector('.operation .truncate'); if (current && data.message) current.textContent = M.displayError(data.message);
            const bar = main.querySelector('.operation .progress div'); if (bar) bar.style.width = Math.max(0, Math.min(100, progress)) + '%';
        } else if (data.kind === 'error') fail(data.error || data.message);
    });
    window.addEventListener('keydown', event => {
        if (modal.open) return;
        if ((event.metaKey || event.ctrlKey) && event.key === 'Enter' && page === 'changes') { event.preventDefault(); doCommit(); }
        else if (event.key === 'F5' || (event.metaKey && event.key === 'r')) { event.preventDefault(); refresh(); }
        else if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'f') { event.preventDefault(); main.querySelector('[data-focus$="filter"], [data-focus="history-query"]')?.focus(); }
        else if (event.altKey && ['1', '2', '3', '4'].includes(event.key)) { event.preventDefault(); changePage(['changes', 'history', 'branches', 'prs'][+event.key - 1]); }
    });
    function scheduleRefresh() {
        if (document.visibilityState === 'hidden' || busy || activeRequest || !repo()) return;
        clearTimeout(refreshTimer); refreshTimer = setTimeout(() => refresh(), 250);
    }
    window.addEventListener('focus', scheduleRefresh);
    let layoutBand = innerWidth <= 630 ? 0 : innerWidth <= 760 ? 1 : 2;
    window.addEventListener('resize', () => { const next = innerWidth <= 630 ? 0 : innerWidth <= 760 ? 1 : 2; if (next !== layoutBand) { layoutBand = next; render(); } });
    document.addEventListener('visibilitychange', scheduleRefresh);
    window.addEventListener('pagehide', () => {
        closed = true; ++diffGeneration; releaseImages(); flushPersist(); disposeVirtuals(); clearInterval(pollTimer);
        [noticeTimer, queryTimer, diffTimer, refreshTimer].forEach(clearTimeout);
        pending.forEach(job => { clearTimeout(job.timer); job.reject(new Error('view_closed')); }); pending.clear(); requestQueue.length = 0;
    });
    split = preferences.preferences?.diffMode === 'split' || !!preferences.split; applyTheme(preferences.preferences?.theme || preferences.theme || 'host'); render();
    // Occasional visible-only refresh observes terminal and external Git work.
    // It stops when the tab is hidden and never animates the idle interface.
    pollTimer = setInterval(scheduleRefresh, 30000);
    bridge?.postMessage({ action: 'ready' });
})();
