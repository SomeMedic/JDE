// Voyager is a local editor. Only the module can execute requests or write to a profile.
(() => {
'use strict';

const bridge = window.acquireVsCodeApi();
const post = (action, data = {}) => bridge.postMessage({ action, ...data });
const libraryPanel = document.querySelector('#library');
const main = document.querySelector('main');
const dialog = document.querySelector('dialog');
const toast = document.querySelector('output');
const commands = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS'];
const protocols = {
    http: 'HTTP', soap: 'SOAP', sse: 'SSE', graphql: 'GraphQL', 'graphql-ws': 'GraphQL WS',
    ws: 'WebSocket', socketio: 'Socket.IO', grpc: 'gRPC', mqtt: 'MQTT', kafka: 'Kafka',
    ai: 'AI', mcp: 'MCP', data: 'Data / SQL', webhook: 'Webhook'
};
const methods = { http: commands, mqtt: ['CONNECT', 'SUBSCRIBE', 'PUBLISH'], kafka: ['CONSUME', 'PRODUCE'], webhook: ['POST','GET','PUT','PATCH','DELETE','ANY'] };
const noHttpAuth = r => ['mqtt','kafka','webhook'].includes(r.protocol) || (r.protocol === 'mcp' && r.options.transport === 'stdio');
const validStatus = (protocol,status) => protocol === 'grpc' ? status === 0 : Number.isInteger(status) && status < 400;
const defaults = { useCookies:true, timeoutMs: 30000, historyDays: 7, followRedirects: false, recordBodies: false };
const clone = value => JSON.parse(JSON.stringify(value));
const utf8 = new TextEncoder();
const size = value => utf8.encode(value).byteLength;
const uid = () => crypto.getRandomValues(new Uint32Array(4)).join('-');
const list = value => Array.isArray(value) ? value : [];
const text = value => typeof value === 'string' ? value : '';
const sessions = new Map();
const collapsed = new Set();
const documents = [];
let locale, profile, state, connections, page, active, selected, batch, toastTimer;
let filter, section, revision = 0;
const t = (ru, en) => locale === 'ru' ? ru : en;
const currentEnv = () => state.environments.find(e => e.id === state.environment) || state.environments[0];
const collection = id => state.collections.find(c => c.id === id);
const nameOf = r => r.name || t('Новый запрос', 'New Request');
const ms = n => Math.round(n || 0) + t(' мс', ' ms');
const timestamp = time => new Date(time).toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit', hour12: false });
const methodName = r => ({graphql: 'GQL', 'graphql-ws': 'GQL WS', socketio: 'IO', data: 'SQL'})[r.protocol]
    || (r.protocol === 'http' ? r.method : r.protocol.toUpperCase());
const graph = r => r.protocol.startsWith('graphql');
const enabled = row => row.on !== false;
const named = row => row.key && enabled(row);
const pair = (key = '', value = '', description = '') => ({ key, value, description, on: true });
function request(protocol = 'http', url = '', name = '') {
    return {
        id: uid(), name, protocol, url, method: methods[protocol]?.[0] || (['ws', 'sse', 'data', 'socketio'].includes(protocol) ? 'GET' : 'POST'),
        params: [], headers: [], form: [], tests: [], options: protocol === 'mqtt' ? {mqttVersion:'5'} : {}, auth: { type: 'inherit' },
        body: '', bodyType: protocol === 'http' ? 'json' : 'raw', folder: ''
    };
}
function library(name, description = '') {
    return { id: uid(), name, description, requests: [], auth: { type: 'none' } };
}

// Values from the service, files and profile always enter the DOM as text nodes.
function el(tag, cls, ...children) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    node.append(...children.flat().filter(child => child != null && child !== false));
    return node;
}
const box = (cls, ...children) => el('div', cls, ...children);
const line = (...children) => box('line', ...children);
const span = (cls, value) => el('span', cls, value);
const space = () => span('space');
const heading = value => el('h3', '', value);
const hint = value => el('p', '', value);
const badge = (value, ok) => span('badge ' + (ok ? 'success' : 'failure'), value);
const method = r => span('method ' + methodName(r), methodName(r));
function icon(name, width = 17) {
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg');
    const use = document.createElementNS(ns, 'use');
    use.setAttribute('href', '#i-' + name);
    svg.setAttribute('width', width);
    svg.setAttribute('height', width);
    svg.setAttribute('aria-hidden', 'true');
    svg.append(use);
    return svg;
}
function labelled(node, label) {
    node.title = label;
    node.setAttribute('aria-label', label);
    return node;
}
function button(label, fn, cls = 'soft', glyph) {
    const b = el('button', cls, glyph && icon(glyph), label);
    b.type = 'button';
    b.onclick = fn;
    return b;
}
const tool = (glyph, title, fn) => labelled(button(icon(glyph), fn, 'tool'), title);
const field = (label, node) => el('label', 'field', span('', label), node);
const trash = fn => tool('trash', t('Удалить', 'Delete'), fn);
const cancel = () => t('Отменить', 'Cancel');
const saveLabel = () => t('Сохранить', 'Save');
const envLabel = () => t('Окружение', 'Environment');
function input(value, label, fn, type = 'text', placeholder = '') {
    const n = labelled(el(type === 'area' ? 'textarea' : 'input', 'box'), label);
    if (type !== 'area') n.type = type;
    n.autocomplete = 'off';
    n.spellcheck = false;
    n.placeholder = placeholder;
    n.value = value ?? '';
    n.oninput = () => fn?.(n.value);
    return n;
}
function select(items, value, label, fn) {
    const node = labelled(el('select', 'box'), label);
    for (const [k,v] of Object.entries(items)) node.add(new Option(v, k));
    node.value = value;
    node.onchange = () => fn?.(node.value);
    return node;
}
function check(value, label, fn, toggle = false) {
    const node = labelled(el('input', toggle ? 'switch' : 'tick'), label);
    node.type = 'checkbox';
    node.checked = !!value;
    node.onchange = () => fn?.(node.checked);
    return node;
}
function tabs(items, key, fn) {
    return box('tabs', items.map(([id,label,count]) => {
        const tab = button(label, () => fn(id), key === id ? 'chosen' : '');
        tab.setAttribute('aria-pressed', key === id);
        if (count) tab.append(span('count', count));
        return tab;
    }));
}
function notify(message) {
    clearTimeout(toastTimer);
    toast.textContent = message;
    toast.hidden = false;
    toastTimer = setTimeout(() => { toast.hidden = true; }, 5000);
}
function closeDialog() {
    dialog.close();
    dialog.replaceChildren();
}
function modal(title, content, action, fn, cls = '') {
    closeDialog();
    dialog.className = cls;
    const err = box('error');
    err.setAttribute('role','alert');
    const footer = box('line footer', space(), button(cancel(), closeDialog, 'bare'));
    const form = el('form', '', line(el('h2','', title), space(), tool('close', t('Закрыть','Close'), closeDialog)), content, err, footer);
    const submit = button(action, null, 'primary');
    submit.type = 'submit';
    footer.append(submit);
    form.onsubmit = event => {
        event.preventDefault();
        try {
            if (fn() !== false) closeDialog();
        } catch (error) {
            err.textContent = error.message;
        }
    };
    dialog.append(form);
    dialog.showModal();
}
function confirmRemoval(title, detail, fn) {
    modal(title, hint(detail), t('Удалить','Delete'), fn, 'danger');
}
function popup(anchor, ...items) {
    closeDialog();
    const area = anchor.getBoundingClientRect();
    dialog.className = 'popup';
    dialog.append(...items);
    dialog.showModal();
    const x = Math.min(innerWidth - dialog.offsetWidth - 8, area.left);
    const y = Math.min(innerHeight - dialog.offsetHeight - 8, area.bottom + 5);
    dialog.style.setProperty('--pos-x', Math.max(8, x) + 'px');
    dialog.style.setProperty('--pos-y', Math.max(8, y) + 'px');
}
function choice(label, fn, selected = false, glyph) {
    const b = button(label, () => { closeDialog(); fn(); }, 'row' + (selected ? ' sel' : ''), glyph);
    if (selected) b.append(space(), icon('check',15));
    return b;
}
dialog.addEventListener('click', event => {
    if (event.target !== dialog) return;
    const rect = dialog.getBoundingClientRect();
    if (event.clientX < rect.left || event.clientX > rect.right || event.clientY < rect.top || event.clientY > rect.bottom) closeDialog();
});
dialog.addEventListener('cancel', closeDialog);

const protectedName = /auth|password|passwd|passphrase|token|key|secret|cookie|credential|signature|session|jwt|bearer|^sig$|^pwd$/i;
const protectedText = /(?:bearer|basic)\s+\S+|(?:password|passwd|passphrase|token|secret|api[-_]?key|authorization|cookie|credential|signature|session[-_]?id|private[-_]?key)["']?\s*[:=>]|-----BEGIN .*PRIVATE KEY|:\/\/[^/\s?#]*@/i;
const reference = value => /^\{\{[\w.-]+\}\}$/.test(value);
function cleanValue(key, value) {
    if (reference(value)) return value;
    return protectedName.test(key) || protectedText.test(value) ? '' : value;
}
function safeUrl(url) {
    const [base,query] = url.split('#')[0].split(/\?(.*)/s);
    const path = base.replace(/^(\w[\w+.-]*:)?\/\/[^/]*@/,(_,scheme) => (scheme || '') + '//');
    const parts = Array.from(new URLSearchParams(query), ([k,v]) => [k, cleanValue(k,v)]);
    return path + (parts.length ? '?' + stringifyParams(parts) : '');
}
function stringifyParams(parts) {
    return new URLSearchParams(parts).toString().replaceAll('%7B','{').replaceAll('%7D','}');
}
function safeAuth(auth) {
    if (auth.type === 'oauth') return {
        type:'oauth',
        grant:['authorization_code','client_credentials','refresh_token'].includes(auth.grant) ? auth.grant : 'manual',
        clientAuth:['basic','body'].includes(auth.clientAuth) ? auth.clientAuth : 'none'
    };
    if (['aws','edgegrid'].includes(auth.type)) return {type:auth.type};
    const placement = auth.placement === 'query' ? 'query' : 'header';
    if (auth.type === 'key') return {type:'key',header:text(auth.header),placement};
    if (['digest','hawk','jwt','oauth1'].includes(auth.type)) {
        const out = {type:auth.type};
        if (/^(?:HS(?:256|384|512)|RS(?:256|384|512)|PS(?:256|384|512)|ES(?:256|384)|RSA-SHA(?:256|384|512)|HMAC-SHA(?:1|256|512)|sha(?:1|256)|MD5|SHA-256)$/i.test(auth.algorithm)) out.algorithm = auth.algorithm;
        if (auth.type === 'jwt') Object.assign(out,{placement,isBase64:auth.isBase64 === true});
        return out;
    }
    return { type: text(auth.type), connection: text(auth.connection), header: text(auth.header) };
}
// Only non-sensitive protocol options can be shared or restored from a profile.
const sessionOnly = new Set(['mqttWill','mqttProperties','mqttConnectProperties','signAuth','proxyUrl','proxyUsername','proxyPassword','username','password','auth','fileData','connectionParams','caCert','caPem','identityPem','key','clientKey','clientCert','unixSocket','hmacSecret','recordHeaders']);
function safeRequest(r) {
    const safeRows = rows => rows.map(({key, value, description, on, file}) =>
        ({key, value: file ? '' : cleanValue(key, value), description, on, file}));
    const options = {};
    for (const [key,value] of Object.entries(r.options)) {
        if (fields[r.protocol].includes(key) && !sessionOnly.has(key) && !protectedText.test(String(value))) options[key] = value;
    }
    const body = r.bodyType === 'base64' || protectedText.test(r.body) || r.auth.token && r.body.includes(r.auth.token) ? '' : r.body;
    const tests = r.tests.map(test => ({ ...test, expected: cleanValue(test.path, test.expected) }));
    return { ...requestMetadata(r), id: r.id, sourceId:r.sourceId, name: r.name, folder: r.folder, protocol: r.protocol, method: r.method, url: safeUrl(r.url),
        params: safeRows(r.params), headers: safeRows(r.headers), form: safeRows(r.form), auth: safeAuth(r.auth), preScript:text(r.preScript), postScript:text(r.postScript), tests, options, body, bodyType: r.bodyType, timeoutMs:r.timeoutMs };
}
function scrubVariables(rows) {
    return list(rows).map(({key,value,type,on}) => ({...(on === false ? {on} : {}),key, value:type === 'secret' ? '' : cleanValue(key,String(value ?? '')), type}));
}
function safeCollection(c) {
    return { ...collectionMetadata(c), id: c.id, name: c.name, sample:c.sample, description: c.description, environment: c.environment, auth: safeAuth(c.auth), variables:scrubVariables(c.variables), preScript:text(c.preScript), postScript:text(c.postScript), requests: c.requests.map(safeRequest) };
}
function saveState() {
    const cutoff = Date.now() - state.settings.historyDays * 86400000;
    state.history = state.history.filter(h => h.time > cutoff).slice(0, 100);
    const environments = state.environments.map(e => ({
        ...e, variables: scrubVariables(e.variables)
    }));
    const saved = { ...state, environments, globals:scrubVariables(state.globals), collections: state.collections.map(safeCollection), history: [...state.history] };
    // Prefer the newest complete history entries and serialize the collection data once.
    const overhead = size(JSON.stringify({...saved,history:[]}));
    let remaining = 480 * 1024 - overhead;
    const entries = [];
    for (const event of saved.history) {
        remaining -= size(JSON.stringify(event)) + Number(entries.length > 0);
        if (remaining < 0) break;
        entries.push(event);
    }
    saved.history = entries;
    if (overhead > 480 * 1024) {
        notify(t('Профиль заполнен. Экспортируйте коллекцию. Изменения остались только в этой вкладке.', 'Profile full. Export the collection. Changes are only in this tab.'));
        return false;
    }
    state.history = saved.history;
    post('persist', { state: saved });
    return true;
}
function initialize(message) {
    revision++;
    for (const id of sessions.keys()) post('cancel', { id });
    sessions.clear();
    for (const [id,job] of helpers) {
        post('cancel',{id});
        clearTimeout(job.timer);
        job.reject(new Error('Session closed'));
    }
    helpers.clear();
    runtimeScopes.clear();
    approvals.clear();
    collapsed.clear();
    documents.length = 0;
    cancelMonitor();
    resetMock();
    batch = active = selected = null;
    closeDialog();
    toast.hidden = true;
    locale = message.locale === 'ru' ? 'ru' : 'en';
    profile = text(message.profile);
    document.documentElement.lang = locale;
    connections = list(message.connections);
    const source = message.state || {};
    state = {
        version: 1, globals:list(source.globals), collections: list(source.collections), environments: list(source.environments),
        environment: source.environment, settings: { ...defaults, ...source.settings }, history: list(source.history),
        examples: list(source.examples)
    };
    if (!state.environments.length) state.environments.push({ id: uid(), name: 'Local', variables: [] });
    state.environment = currentEnv().id;
    const cutoff = Date.now() - state.settings.historyDays * 86400000;
    state.history = state.history.filter(h => h.time > cutoff);
    page = 'welcome';
    filter = { search: '', environment: '', method: '', days: 0 };
    render();
    if (revision === 1) window.jdeLinks?.bind(bridge, receiveLink, 1);
}

function receiveLink({source, type, data}) {
    if (dialog.open) return notify(t('Закройте диалог и повторите переход.', 'Close the dialog and try the link again.'));
    if (source === 'horizon' && type === 'request') {
        let target;
        try { target = new URL(data?.url); } catch { return; }
        if (!commands.includes(data.method) || !/^https?:$/.test(target.protocol) ||
            target.username || target.password || target.href.length > 4096) return;
        // Never inherit a collection's authentication, scripts or cookie jar.
        const draft = request('http', target.origin + target.pathname, 'Horizon · ' + target.hostname);
        draft.method = data.method;
        draft.auth = {type:'none'};
        draft.options.useCookies = false;
        openRequest(draft, null, true, data.method);
    } else if (source === 'mission' && type === 'resource' && data?.type === 'request') {
        const c = state.collections.find(c => c.requests.some(r => requestRef(c,r) === data.id));
        if (!c || !data.id) return notify(t('Сохранённый запрос недоступен.', 'Saved request no longer available.'));
        openRequest(c.requests.find(r => requestRef(c,r) === data.id), c);
    }
}

function requestRef(c,r) {
    // Both IDs are generated locally, independently of any imported source IDs.
    const valid = id => /^\d{1,10}(?:-\d{1,10}){3}$/.test(id);
    return valid(c.id) && valid(r.id) ? c.id + '/' + r.id : '';
}

function linkRequest(c,r) {
    const saved = c?.requests.find(item => item.id === r.id);
    const id = saved && requestRef(c,saved);
    if (!id) return notify(t('Сначала сохраните запрос в коллекцию.', 'Save the request to a collection first.'));
    // A request name can default to a URL, including its parameters.
    const name = text(saved.name).trim();
    const label = name && !protectedText.test(name) && !/[?&#=]|:\/\/|[\p{Cc}]/u.test(name) && size(name) <= 180
        ? name : protocols[saved.protocol] || 'Voyager';
    window.jdeLinks.send('mission','attach',{type:'request',id,label});
}

function mascot(time) {
    const canvas = el('canvas', 'mascot');
    canvas.width = 840;
    canvas.height = 516;
    explorerFigure(canvas.getContext('2d')).draw(time);
    return canvas;
}
function welcome() {
    return box('welcome', box('sky', document.querySelector('#welcome').content.cloneNode(true), mascot(420)),
        el('h1', '', 'JDE ', span('mint', 'Voyager')),
        hint(t('Отправьте первый запрос или импортируйте коллекцию.', 'Send your first request or import a collection.')),
        line(button(nameOf({}), newRequest, 'primary', 'add'), button(t('Импортировать', 'Import'), importDialog, 'soft', 'cloud-download')),
        button(t('Открыть пример Aurora API','Explore the Aurora API sample'), sample, 'bare', 'layers'));
}
function sample() {
    let c = state.collections.find(c => c.sample);
    if (!c) {
        c = library('Aurora API', t('Миссии и навигация', 'Missions and navigation'));
        c.sample = true;
        const missions = t('Миссии','Missions');
        const routes = t('Навигация','Navigation');
        const channels = t('Каналы','Channels');
        const data = [
            ['GET', t('Миссия','Mission'), 'missions/aurora-7', missions],
            ['GET', t('Все миссии','List missions'), 'missions', missions],
            ['POST', t('Создать миссию','Create mission'), 'missions', missions],
            ['PATCH', t('Изменить курс','Change course'), 'missions/aurora-7', missions],
            ['DELETE', t('Удалить миссию','Delete mission'), 'missions/aurora-7', missions],
            ['GET', t('Телеметрия','Telemetry'), 'telemetry', routes],
            ['POST', t('Новая точка','New waypoint'), 'waypoints', routes]
        ];
        for (const [method, name, path, folder] of data) {
            const r = request('http', '{{base_url}}/v1/' + path, name);
            r.method = method;
            r.folder = folder;
            r.headers = [pair('Accept','application/json',t('Формат ответа','Response format')), pair('X-Client','Aurora',t('Приложение','Application'))];
            if (method === 'POST') r.body = JSON.stringify(folder === missions ? { name: 'Luna VIII', crew: 4, launch_site: 'Vostochny', reusable: true } : { latitude: 0, longitude: 0 },null,2);
            c.requests.push(r);
        }
        const first = c.requests[0];
        first.params = [pair('include','telemetry',t('Добавить телеметрию','Include telemetry')),
            { ...pair('units','metric',t('Система единиц','Unit system')), on: false }];
        first.tests = [
            { target: 'status', op: 'eq', expected: '200', on: true },
            { target: 'elapsedMs', op: 'lt', expected: '100', on: true },
            { target: 'json', path: '$.status', op: 'eq', expected: 'in_orbit', on: true }
        ];
        const gql = request('graphql','{{base_url}}/graphql',t('Станции','Stations'));
        gql.folder = channels;
        gql.body = 'query Stations($limit: Int!) {\n  stations(first: $limit) {\n    id\n    name\n    orbit { altitudeKm }\n  }\n}';
        gql.options.variables = '{ "limit": 2 }';
        const ws = request('ws','wss://stream.aurora.test/v1/events',t('События','Events'));
        ws.folder = channels;
        c.requests.push(gql,ws);
        const env = currentEnv();
        if (!env.variables.some(v => v.key === 'base_url')) env.variables.push({ key: 'base_url', value: 'https://api.aurora.test', type: 'url' });
        c.environment = env.id;
        state.collections.push(c);
        saveState();
    }
    openRequest(c.requests[0], c);
}
function navigate(next, c) {
    page = next;
    section = 'requests';
    if (c) selected = c;
    render();
}
function newRequest() {
    openRequest(request());
    main.querySelector('.url')?.focus();
}
function openRequest(source, c, duplicate = false, horizonMethod = '') {
    const existing = !duplicate && documents.find(d => d.r.id === source.id);
    if (existing) active = existing;
    else {
        const r = clone(source);
        if (duplicate) { r.id = uid(); delete r.sourceId; }
        const tab = ['http','sse'].includes(r.protocol) && !r.body ? 'params' : 'body';
        active = { r, collectionId: c?.id, tab, resultTab: 'body', events: [], dirty: duplicate, split: r.protocol === 'graphql', ratio: 0.34, horizonMethod };
        documents.push(active);
        if (c?.environment && collectionEnv(c)) state.environment = c.environment;
    }
    navigate('request',c);
}
function closeDoc(d) {
    const remove = () => {
        if (d.pending) stopRequest(d.pending);
        documents.splice(documents.indexOf(d),1);
        if (active === d) active = documents.at(-1);
        navigate(active ? 'request' : 'welcome');
    };
    if (d.dirty || d.pending) modal(nameOf(d.r), hint(t('Закрыть запрос и отменить несохранённые изменения?', 'Close this request and discard unsaved changes?')), t('Закрыть','Close'), remove, 'danger');
    else remove();
}
function environmentMenu(anchor) {
    popup(anchor, ...state.environments.map(e => choice(e.name, () => {
        state.environment = e.id;
        saveState();
        render();
    }, e === currentEnv(), 'layers')), el('hr'), choice(t('Все окружения','All Environments'), () => navigate('environments'), false,'symbol-variable'),
    choice(t('Создать окружение','New Environment'), () => environmentDialog(), false,'add'));
}
function closeLibrary(restoreFocus = false) {
    if (libraryPanel.hidden) return;
    libraryPanel.hidden = true;
    libraryPanel.replaceChildren();
    const trigger = main.querySelector('.nav-collections');
    trigger?.setAttribute('aria-expanded','false');
    if (restoreFocus) trigger?.focus();
}
function openLibrary() {
    const trigger = main.querySelector('.nav-collections');
    if (!trigger) return;
    if (!libraryPanel.hidden) return libraryPanel.querySelector('input').select();
    const find = t('Найти запрос или коллекцию','Find a request or collection');
    const query = input('',find,renderTree,'search',find);
    query.id = 'filter';
    query.onkeydown = event => {
        if (event.isComposing || event.ctrlKey || event.metaKey) return;
        const first = libraryPanel.querySelector('.leaf') || libraryPanel.querySelector('.collection');
        if (first && event.key === 'Enter') { event.preventDefault(); first.click(); }
        else if (first && event.key === 'ArrowDown') { event.preventDefault(); first.focus(); }
    };
    libraryPanel.replaceChildren(
        box('line search',icon('search',15),query,el('kbd','','esc')),
        box('tree'),
        box('line library-actions',
            button(t('Новая коллекция','New Collection'), () => { closeLibrary(true); collectionDialog(); }, 'bare mint','new-folder'),
            space(),button(t('Импорт','Import'), () => { closeLibrary(true); importDialog(); },'bare','desktop-download')));
    libraryPanel.hidden = false;
    trigger.setAttribute('aria-expanded','true');
    renderTree();
    query.focus();
}
function toolbar() {
    const nav = (id, glyph, title, action, tail) => {
        const node = labelled(button([span('nav-title',title),tail],action,'nav-item nav-' + id,glyph),title);
        if (id === page || (id === 'collections' && page === 'collection')) node.setAttribute('aria-current','page');
        return node;
    };
    const label = t('Коллекции','Collections');
    const trigger = nav('collections','layers',label,() => libraryPanel.hidden ? openLibrary() : closeLibrary(true),icon('chevron-down',13));
    trigger.setAttribute('aria-controls',libraryPanel.id);
    trigger.setAttribute('aria-expanded','false');
    libraryPanel.setAttribute('aria-label',label);
    const env = labelled(button([span('dot mint'),span('truncate',currentEnv().name),icon('chevron-down',13)],
        event => environmentMenu(event.currentTarget),'env'),envLabel() + ' · ' + currentEnv().name);
    const settingsButton = tool('settings',t('Настройки Voyager','Voyager Settings'),() => navigate('settings'));
    if (page === 'settings') settingsButton.setAttribute('aria-current','page');
    const bar = el('nav','line topbar',
        trigger,libraryPanel,
        nav('history','history',t('История','History'),() => navigate('history')),
        nav('mock',protocolGlyph('mock'),mockLabel(),() => navigate('mock'),mock.id && span('dot mint')),
        space(),nav('import','desktop-download',t('Импорт','Import'),importDialog),
        nav('new','add',nameOf({}),newRequest),span('divider'),env,settingsButton);
    bar.setAttribute('aria-label','Voyager');
    return bar;
}
function render() {
    closeLibrary();
    const actions = [];
    if (!['request','welcome'].includes(page) && !documents.length)
        actions.push(button('Voyager',() => navigate('welcome'),'bare mint','orbit'));
    if (documents.length && (page !== 'request' || documents.length > 1)) {
        actions.push(box('open-tabs', documents.map(d => box('line doc' + (active === d && page === 'request' ? ' sel' : ''),
            button([method(d.r), span('truncate',nameOf(d.r)), d.dirty && span('dot')], () => { active = d; navigate('request'); }, 'bare'),
            tool('close',t('Закрыть','Close'), () => closeDoc(d))))));
    }
    if (batch && page !== 'runner') actions.push(button(t('Запуск','Runner'), () => navigate('runner'), 'bare', 'run-all'));
    const content = {welcome, mock:mockPage, request: editor, collection: collectionPage, environments, history: historyPage, settings, runner}[page]();
    const header = [toolbar()];
    if (actions.length) header.push(box('line docbar',actions));
    main.replaceChildren(...header,content);
    if (page === 'request') showResult(active);
    main.querySelector('.doc.sel')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
}
function grouped(c) {
    // Keep sibling order, same-named folders, literal slashes and empty folders.
    // Plain folder paths remain supported for requests created in Voyager.
    const root = {children:[],path:''}, byId = new Map([['',root]]), paths = new Map();
    const insert = (parent,folder) => {
        const path = parent.path ? parent.path + '/' + folder.name : folder.name;
        const group = {folder,children:[],path,order:folder.order};
        parent.children.push(group);
        return group;
    };
    for (const folder of list(c.folders)) {
        const parent = byId.get(folder.parentId);
        if (parent && !byId.has(folder.id)) byId.set(folder.id,insert(parent,folder));
    }
    for (const r of c.requests) {
        let parent = byId.get(r.folderId);
        if (!parent || parent.path !== r.folder) {
            parent = root;
            const parts = text(r.folder).split('/').filter(Boolean);
            if (parts.length > 20) parts.splice(19,Infinity,parts.slice(19).join('/'));
            for (const name of parts) {
                const path = parent.path ? parent.path + '/' + name : name;
                if (!paths.has(path)) paths.set(path,insert(parent,{name}));
                parent = paths.get(path);
            }
        }
        parent.children.push({request:r,order:r.order,count:1});
    }
    const finish = group => {
        group.children.sort((a,b) => (a.order ?? Infinity) - (b.order ?? Infinity));
        group.count = group.children.reduce((sum,node) => sum + (node.request ? 1 : finish(node)),0);
        return group.count;
    };
    finish(root);
    return root.children;
}
function renderTree() {
    if (libraryPanel.hidden) return;
    const search = libraryPanel.querySelector('#filter').value.trim().toLowerCase();
    const tree = libraryPanel.querySelector('.tree');
    const scrollTop = tree.scrollTop;
    tree.replaceChildren();
    const match = value => String(value).toLowerCase().includes(search);
    const toggle = id => {
        if (!collapsed.delete(id)) collapsed.add(id);
        renderTree();
        [...tree.querySelectorAll('[data-fold]')].find(row => row.dataset.fold === id)?.focus({preventScroll:true});
    };
    for (const c of state.collections) {
        const matches = r => match([r.name,r.url,r.folder,methodName(r)].join(' '));
        if (!match(c.name) && !c.requests.some(matches) && !list(c.folders).some(f=>match(f.name))) continue;
        const folded = collapsed.has(c.id) && !search;
        const fold = tool(folded ? 'chevron-right' : 'chevron-down',c.name,() => toggle(c.id));
        fold.dataset.fold = c.id;
        fold.setAttribute('aria-expanded',String(!folded));
        tree.append(box('line group',fold,
            button([icon('layers',18), span('truncate',c.name)], () => navigate('collection', c), 'collection'),
            space(), tool('play', t('Запуск коллекции','Collection Runner'), () => startRunner(c)),
            tool('ellipsis', t('Действия','Actions'), event => collectionMenu(event.currentTarget, c))));
        if (folded) continue;
        const visible = node => match(c.name) || (node.request ? matches(node.request) : match(node.path) || node.children.some(visible));
        const draw = (nodes,depth) => {
            for (const node of nodes) {
                if (!visible(node)) continue;
                const indent = Math.min(depth,6) * 11;
                if (node.folder) {
                    const key = c.id + '/' + (node.folder.id || node.path);
                    const closed = collapsed.has(key) && !search;
                    const row = button([icon(closed ? 'chevron-right':'chevron-down',13),icon('folder-src-open',18),
                        span('truncate',node.folder.name),space(),span('small',node.count)], () => toggle(key),'row folder');
                    row.style.paddingLeft = 22 + indent + 'px';
                    row.title = node.path;
                    row.dataset.fold = key;
                    row.setAttribute('aria-expanded',String(!closed));
                    tree.append(row);
                    if (!closed) draw(node.children,depth+1);
                    continue;
                }
                const r = node.request;
                const on = page === 'request' && active.collectionId === c.id && active.r.id === r.id;
                const row = button([method(r),span('truncate', r.name),space(),on && icon('check',15)], () => openRequest(r,c), 'row leaf' + (on ? ' sel' : ''));
                row.style.paddingLeft = 40 + indent + 'px';
                row.style.setProperty('--guide',21 + indent + 'px');
                tree.append(row);
            }
        };
        draw(grouped(c),0);
    }
    tree.scrollTop = scrollTop;
    if (!tree.childElementCount) {
        const clear = () => {
            const field = libraryPanel.querySelector('#filter');
            field.value = '';
            renderTree();
            field.focus();
        };
        if (search) tree.append(box('empty',mascot(2020),heading(t('Ничего не нашёл','No results')),button(t('Сбросить поиск','Clear Search'),clear,'bare mint','close')));
        else tree.append(button(t('Создать запрос','New Request'),newRequest,'row','add'),
            button(t('Открыть пример Aurora API','Explore the Aurora API sample'),sample,'row','layers'));
    }
}
const collectionEnv = c => state.environments.find(e => e.id === c.environment);
const envNames = () => Object.fromEntries(state.environments.map(e => [e.id,e.name]));
function collectionMenu(anchor, c) {
    popup(anchor,
        choice(nameOf({}), () => openRequest(request(),c),false,'add'),
        choice(t('Изменить','Edit'), () => collectionDialog(c),false,'edit'),
        choice(t('Экспорт','Export'), () => exportDialog(c),false,'export'),
        choice(t('Удалить','Delete'), () => confirmRemoval(t('Удалить коллекцию?','Delete Collection?'), c.name, () => {
            state.collections = state.collections.filter(item => item !== c);
            saveState();
            navigate('welcome');
        }),false,'trash'));
}
function collectionDialog(c) {
    const name = input(c?.name,t('Название','Name'));
    name.required = true;
    const desc = input(c?.description,t('Описание','Description'));
    const env = select({'': '—', ...envNames()},c?.environment || '', envLabel());
    modal(c ? t('Изменить коллекцию','Edit Collection') : t('Новая коллекция','New Collection'),
        [field(name.title,name), field(desc.title,desc), field(t('Окружение по умолчанию','Default environment'),env), hint(profile)],
        c ? saveLabel() : t('Создать','Create'), () => {
            const target = c || library('');
            target.name = name.value.trim();
            target.description = desc.value;
            target.environment = env.value;
            if (!c) state.collections.push(target);
            saveState();
            navigate('collection',target);
        });
}
function saveRequest(doc) {
    const r = doc.r;
    const name = input(r.name || safeUrl(r.url) || nameOf(r),t('Название','Name'));
    name.required = true;
    const cList = Object.fromEntries(state.collections.map(c => [c.id, c.name]));
    const newName = input('', t('Название коллекции','Collection name'));
    const dest = select({ ...cList, '': t('Новая коллекция','New Collection') },collection(doc.collectionId)?.id || state.collections[0]?.id || '', t('Коллекция','Collection'), sync);
    const folder = input(r.folder, t('Папка','Folder'));
    const newField = field(newName.title,newName);
    function sync() { newName.required = !dest.value; newField.hidden = !!dest.value; }
    sync();
    modal(t('Сохранить запрос','Save Request'),[field(name.title,name), field(dest.title,dest), newField, field(folder.title,folder),hint(t('Файлы и секреты доступны только в сеансе.','Files and secrets are available only in this session.'))],
        saveLabel(), () => {
            const c = collection(dest.value) || library(newName.value.trim());
            if (!dest.value) state.collections.push(c);
            if (doc.collectionId && c.id !== doc.collectionId) r.id = uid();
            r.name = name.value.trim();
            r.folder = folder.value.trim();
            assignFolder(c,r);
            const index = c.requests.findIndex(item => item.id === r.id);
            if (index < 0) c.requests.push(clone(r));
            else c.requests[index] = clone(r);
            doc.collectionId = c.id;
            doc.dirty = !saveState();
            render();
        });
}
function title(glyph, value, info, ...buttons) {
    return box('section',box('line wrap',icon(glyph,26),el('h2','',value),space(),...buttons), hint(info));
}
const folderScopes = new WeakMap();
function collectionPage() {
    const c = selected;
    const exampleCount = c.requests.reduce((sum,r)=>sum+list(r.examples).length,0);
    const body = box('page', title('layers',c.name,c.description,
        button(t('Экспорт','Export'), () => exportDialog(c),'soft','export'),
        button(t('Запустить','Run'), () => startRunner(c),'primary','play')),
        tabs([['requests',t('Запросы','Requests'),c.requests.length],['variables',t('Переменные','Variables')],['auth',t('Авторизация','Authorization')],['scripts',t('Скрипты','Scripts')],
            ...(exampleCount ? [['examples',t('Примеры','Examples'),exampleCount]] : []),['history',t('История','History')]], section, key => {
            section = key;
            render();
        }));
    if (section === 'auth' || section === 'scripts') {
        const folders = list(c.folders);
        const owner = folders.find(f => f.id === folderScopes.get(c)) || c;
        if (folders.length) {
            const paths = new Map([['','']]);
            const choices = {[c.id]:c.name};
            for (const [index,f] of folders.entries()) {
                paths.set(f.id,paths.get(f.parentId) + ' / ' + f.name);
                choices[f.id] = (index+1) + paths.get(f.id);
            }
            const label = t('Коллекция или папка','Collection or folder');
            body.append(box('fields',field(label,select(choices,owner.id,label,id=>{folderScopes.set(c,id);render();}))));
            if (owner !== c && owner.description) body.append(hint(owner.description));
        }
        body.append(section === 'auth' ? authPanel(owner,true) : scriptEditor(owner,true));
    }
    else if (section === 'examples') {
        for (const r of c.requests) {
            if (!list(r.examples).length) continue;
            body.append(box('line folder-title',method(r),heading(r.name),span('path truncate',address(r))));
            for (const ex of r.examples) {
                const use = () => exampleDialog(-1,{example:ex,r:{...r,name:ex.name || r.name},result:{
                    status:ex.code,body:ex.body,headers:Object.fromEntries(ex.header.filter(named).map(h=>[h.key.toLowerCase(),h.value]))
                }});
                body.append(el('details','pane',el('summary','',ex.code+' '+ex.status+' · '+ex.name),
                    ex.header.map(h=>hint(h.key+': '+h.value)),el('pre','sample',ex.body),
                    button(t('Добавить в сервер примеров','Add to Mock Server'),use,'bare mint','add')));
            }
        }
    }
    else if (section === 'variables') body.append(variableEditor(c));
    else if (section === 'history') body.append(historyRows(state.history.filter(h => h.collectionId === c.id)));
    else {
        const draw = (nodes,depth) => {
            for (const {folder,children,count,request:r} of nodes) {
                const row = folder ? box('line folder-title',icon('folder-src-open',18),heading(folder.name),span('small',count)) :
                    box('line item',button([method(r),span('truncate',r.name),span('path truncate',address(r))], () => openRequest(r,c), 'flat'),
                        tool('play',t('Отправить','Send'), () => { openRequest(r,c); run(active); }),
                        trash(() => confirmRemoval(t('Удалить запрос?','Delete Request?'),r.name,() => { c.requests.splice(c.requests.indexOf(r),1); saveState(); render(); })));
                if (depth) row.style.paddingLeft = Math.min(depth,6) * 14 + 'px';
                body.append(row);
                if (folder) draw(children,depth+1);
            }
        };
        draw(grouped(c),0);
        body.append(button(t('Добавить запрос','Add Request'), () => openRequest(request(),c), 'bare mint add', 'add'));
    }
    return body;
}

function address(r) {
    const [base,fragment] = r.url.split('#');
    const query = stringifyParams(r.params.filter(named).map(row => [row.key,row.value]));
    return base + (query ? (base.includes('?') ? '&' : '?') + query : '') + (fragment ? '#' + fragment : '');
}
function setAddress(r,url) {
    const [full,hash] = url.split('#');
    const [path,query] = full.split(/\?(.*)/s);
    const prev = r.params;
    r.url = path + (hash ? '#' + hash : '');
    r.params = [...new URLSearchParams(query)].map(([k,v]) => pair(k,v,prev.find(p => p.key === k)?.description));
    r.params.push(...prev.filter(row => !enabled(row)));
}
const examples = {
    http: 'https://api.example.test/v1', soap: 'https://api.example.test/soap', sse: 'https://api.example.test/events',
    graphql: 'https://api.example.test/graphql', 'graphql-ws': 'wss://api.example.test/graphql',
    ws: 'wss://echo.example.test', socketio: 'https://api.example.test/socket.io/',
    mqtt: 'mqtts://broker.example.test:8883', kafka: 'kafkas://broker.example.test:9093',
    grpc: 'grpcs://api.example.test:443/package.Service/Method', data: 'postgresql://db.example.test:5432/database',
    ai: 'https://api.example.test/v1/chat/completions', mcp: 'https://api.example.test/mcp', webhook:'http://127.0.0.1:0/webhook'
};
const protocolGlyph = protocol => 'orbit-' + protocol;
function methodMenu(anchor,d) {
    const labels = [t('Получить','Read'),t('Создать','Create'),t('Заменить','Replace'),t('Изменить','Update'),t('Удалить','Delete'),t('Заголовки','Headers'),t('Возможности','Options')];
    const change = (protocol, method) => {
        if (d.pending) return;
        const r = d.r;
        if (r.protocol !== protocol) {
            const next = request(protocol);
            Object.assign(r, { protocol, method: next.method, options: next.options, bodyType: next.bodyType });
            d.tab = ['http','sse'].includes(protocol) ? 'params' : 'body';
            d.split = protocol === 'graphql';
            d.result = null;
            d.events = [];
            if (protocol === 'mcp' && !r.body) r.body = '{"method":"tools/list","params":{}}';
            if (protocol === 'webhook') r.url = examples.webhook;
        }
        if (method) r.method = method;
        d.dirty = true;
        render();
    };
    popup(anchor, box('line row muted',icon(protocolGlyph('http')),protocols.http),
        ...commands.map((m,i) => choice([method({protocol:'http',method:m}),span('muted',labels[i])], () => change('http',m), methodName(d.r) === m)),
        el('hr'), ...Object.entries(protocols).slice(1).map(([k,v]) => choice(v, () => change(k), d.r.protocol === k, protocolGlyph(k))));
}
function sendControl(d) {
    const open = d.connected && d.pending && d.r.protocol !== 'mcp';
    const label = open ? t('Завершить','Finish') : d.pending ? cancel() : d.r.protocol === 'webhook' ? t('Слушать','Listen') :
        (['ws','socketio','graphql-ws'].includes(d.r.protocol) || (d.r.protocol === 'mqtt' && d.r.method !== 'PUBLISH')) ? t('Подключиться','Connect') :
        ['graphql','data','grpc'].includes(d.r.protocol) ? t('Выполнить','Run') : t('Отправить','Send');
    return labelled(button([icon(d.pending ? 'debug-stop' : 'send'),span('',label),!d.pending && el('kbd','','⌘↵')],
        () => d.pending ? (open ? post('finish',{ id:d.pending }) : stopRequest(d.pending)) : run(d), 'send ' + (d.pending ? 'soft red' : 'primary')),label);
}
function editor() {
    const d = active, r = d.r, c = collection(d.collectionId);
    const url = input(address(r),'URL', value => {
        setAddress(r,value.trim());
        if (d.tab === 'params') main.querySelector('.request-content').replaceChildren(keyValueRows(d,'params'));
    }, 'text', r.protocol === 'http' ? t('Введите URL или вставьте cURL','Enter a URL or paste cURL') : examples[r.protocol]);
    url.className = 'url';
    url.onpaste = event => {
        const pasted = event.clipboardData.getData('text').trim();
        if (!/^curl\s/i.test(pasted)) return;
        event.preventDefault();
        try { openRequest(fromCurl(pasted),null,true); } catch (e) { notify(e.message); }
    };
    const trail = c ? [icon('layers'),button(c.name,() => navigate('collection',c),'bare truncate'),
        r.folder && span('truncate','›  ' + r.folder),span('truncate','›  ' + nameOf(r))] : [labelled(button(icon('orbit',22),() => navigate('welcome'),'brand'),'Voyager'),span('truncate',r.name || nameOf(r))];
    const more = anchor => popup(anchor,
        ...(window.jdeLinks ? [choice(t('Связать с задачей Mission','Link to Mission task'), () => linkRequest(c,r),false,'layers')] : []),
        choice(t('Дублировать','Duplicate'), () => openRequest(r,c,true),false,'copy'),
        choice(t('Экспорт','Export'), () => exportDialog(c || {...library(nameOf(r)), requests:[r]}),false,'export'),
        choice(t('Изменить разделение','Toggle Split'), () => { d.split = !d.split; render(); },false,'split-horizontal'),
        choice(t('Закрыть запрос','Close Request'), () => closeDoc(d),false,'close'));
    const reqHead = box('line req-head', ...trail, space(), labelled(button(span('save-label',saveLabel()),() => saveRequest(d),'bare save','save'),saveLabel()),
        r.protocol === 'http' && tool('code',t('Код запроса','Generate Code'), () => codeDialog(d)),tool('ellipsis',t('Действия','Actions'), event => more(event.currentTarget)));
    const methodButton = labelled(button([icon(protocolGlyph(r.protocol)),method(r),icon('chevron-down',13)], event => methodMenu(event.currentTarget,d),'method-button'),t('Метод и протокол','Method and Protocol'));
    methodButton.disabled = !!d.pending;
    const addressLine = box('line send-line',box('line route',methodButton,url),sendControl(d));
    const sash = box('sash');
    sash.setAttribute('role','separator');
    sash.tabIndex = 0;
    const panes = box('panes' + (d.split ? ' horizontal' : ''), box('request-panel'), sash, box('response'));
    const setRatio = ratio => {
        d.ratio = Math.max(0.23,Math.min(0.76,ratio));
        panes.style.setProperty('--ratio',d.ratio * 100 + '%');
    };
    const horizontal = () => d.split && matchMedia('(min-width: 1040px)').matches;
    if (d.split || d.verticalRatio) setRatio(d.split ? d.horizontalRatio || 0.5 : d.verticalRatio);
    sash.onpointerdown = event => {
        sash.setPointerCapture(event.pointerId);
        const area = panes.getBoundingClientRect();
        sash.onpointermove = move => {
            setRatio(horizontal() ? (move.clientX - area.left)/area.width : (move.clientY - area.top)/area.height);
            d[d.split ? 'horizontalRatio' : 'verticalRatio'] = d.ratio;
        };
    };
    sash.onlostpointercapture = () => { sash.onpointermove = null; };
    sash.onkeydown = event => {
        if (!event.key.startsWith('Arrow')) return;
        event.preventDefault();
        const pane = panes.firstElementChild;
        const ratio = horizontal() ? pane.offsetWidth / panes.clientWidth : pane.offsetHeight / panes.clientHeight;
        setRatio(ratio + (['ArrowDown','ArrowRight'].includes(event.key) ? 0.05 : -0.05));
        d[d.split ? 'horizontalRatio' : 'verticalRatio'] = d.ratio;
    };
    const root = box('editor',reqHead,addressLine,panes);
    if (d.horizonMethod) {
        const note = box('line horizon-draft',icon('globe'),span('grow',t(
            'Черновик из Horizon. Проверьте выбранный метод ' + d.horizonMethod + '. Параметры URL, фрагмент, заголовки, cookie и тело запроса не перенесены.',
            'Horizon draft. Check the selected method ' + d.horizonMethod + '. URL parameters, fragment, headers, cookies and body were omitted.')),
            tool('close',t('Скрыть подсказку','Dismiss notice'),() => {
                d.horizonMethod = '';
                note.remove();
                url.focus();
            }));
        note.setAttribute('role','status');
        addressLine.after(note);
    }
    root.addEventListener('input', event => { if (!event.target.closest('.response')) d.dirty = true; });
    requestPane(d, panes.querySelector('.request-panel'));
    return root;
}
function requestPane(d, panel = main.querySelector('.request-panel')) {
    const r = d.r;
    const count = key => r[key].filter(named).length;
    const auth = actualAuth(r,collection(d.collectionId));
    const list = [['params',t('Параметры','Params'),count('params') + Number(queryAuth(auth))], ['headers',t('Заголовки','Headers'),count('headers') + Number(auth.type !== 'none' && !queryAuth(auth))],
        ['body',graph(r) ? t('Запрос','Query') : t('Тело','Body'), Number(!!r.body || !!r.form.length)],
        ['auth',t('Авторизация','Auth')], ['tests',t('Проверки','Tests'),r.tests.filter(enabled).length],['scripts',t('Скрипты','Scripts'),Number(hasScripts(r))],['options',t('Настройки','Options')]];
    if (graph(r)) list.splice(0,0,list.splice(2,1)[0], ['variables',t('Переменные','Variables')]);
    if (r.pathVariables?.length) list.splice(1,0,['pathVariables',t('Путь','Path'),count('pathVariables')]);
    if (noHttpAuth(r)) list.splice(list.findIndex(([id]) => id === 'headers'),1);
    const content = {
        body: () => bodyPanel(d), auth: () => authPanel(r), tests: () => testEditor(d), scripts: () => scriptEditor(r),
        options: () => optionsPanel(d), variables: () => optionInput(r,'variables')
    };
    const tabsNode = tabs(list,d.tab,key => { d.tab = key; requestPane(d); });
    panel.replaceChildren(tabsNode, box('request-content', content[d.tab]?.() || keyValueRows(d,d.tab)));
    tabsNode.querySelector('.chosen')?.scrollIntoView({block:'nearest',inline:'nearest'});
}
function keyValueRows(d,key) {
    const r = d.r;
    const form = key === 'form';
    const rows = r[key];
    const label = t('Ключ','Key'), value = t('Значение','Value'), desc = t('Описание','Description');
    const update = () => {
        d.dirty = true;
        if (key === 'params') main.querySelector('.url').value = address(r);
    };
    const refresh = () => { update(); requestPane(d); };
    const grid = box('pairs' + (form ? ' form-data' : ''),box('kv labels',span(''),span('',label),span('',value),span('',form ? t('Тип','Type') : desc)));
    for (const row of rows) {
        const keyInput = input(row.key,label,v => { row.key = v; data.type = protectedName.test(v) ? 'password' : 'text'; update(); });
        const data = input(row.value,value,v => { row.value = v; update(); },protectedName.test(row.key) ? 'password' : 'text');
        const type = select({text:t('Текст','Text'),file:t('Файл','File')},row.file ? 'file' : 'text',t('Тип','Type'),v => {
            row.file = v === 'file'; row.value = ''; delete row.attachment; refresh();
        });
        const attachment = button(row.attachment?.filename || t('Выбрать файл','Choose File'), () => pickFile(async file => {
            const bytes = new Uint8Array(await file.arrayBuffer());
            let binary = '';
            for (const b of bytes) binary += String.fromCharCode(b);
            row.attachment = {filename:file.name,contentType:file.type || 'application/octet-stream',base64:btoa(binary)};
            if (active === d && page === 'request') refresh();
        }), 'bare truncate','folder-opened');
        const description = input(row.description,desc,v => { row.description = v; });
        grid.append(box('kv' + (enabled(row) ? '' : ' off'), check(enabled(row), t('Включить','Enable'), on => { row.on = on; refresh(); }),
            keyInput, row.file ? attachment : data, form && r.bodyType === 'multipart' ? type : description,
            trash(() => { rows.splice(rows.indexOf(row),1); refresh(); })));
    }
    const auth = actualAuth(r,collection(d.collectionId));
    if (key === (queryAuth(auth) ? 'params' : 'headers') && !['none','inherit'].includes(auth.type)) {
        const label = queryAuth(auth) ? auth.header || (auth.type === 'jwt' ? 'token' : 'api_key') : auth.type === 'key' ? auth.header || 'X-API-Key' : 'Authorization';
        grid.append(box('kv',icon('lock',14),label,span('muted', auth.type + ' ••••••••'),span('muted',t('Из авторизации','From authorization'))));
    }
    grid.append(button(t('Добавить строку','Add Row'), () => {
        rows.push(pair()); refresh();
        const keyCell = main.querySelector('.pairs .kv:last-of-type input[type="text"]');
        (keyCell || main.querySelectorAll('.pairs .kv input[type="text"]').item((rows.length-1)*3))?.focus();
    },'bare add','add'));
    return grid;
}
async function readFile(file,fn) {
    if (!file) return;
    if (file.size > 512 * 1024) return notify(t('Файл больше 512 КиБ','File exceeds 512 KiB'));
    try { await fn(file); } catch (e) { notify(e.message); }
}
function pickFile(fn) {
    const file = el('input');
    file.type = 'file';
    file.onchange = () => readFile(file.files[0],fn);
    file.click();
}
const mqttExamples = {
    mqttConnectProperties:'{"sessionExpiryInterval":60,"receiveMaximum":16,"userProperties":{"app":"Voyager"}}',
    mqttProperties:'{"contentType":"text/plain","responseTopic":"reply","messageExpiryInterval":30,"correlationData":"AQ==","userProperties":[["key","value"]]}',
    mqttWill:'{"topic":"status","body":"offline","qos":1,"retain":true}'
};
const mqtt5Only = key => key === 'mqttConnectProperties' || key === 'mqttProperties';
const jsonOptions = ['variables','auth','connectionParams','imports','recordHeaders',...Object.keys(mqttExamples)];
const booleans = ['stream','retain','binary','keyBinary','ack','discover','readOnly','requireSignature','cleanSession','autoReconnect'];
const numeric = ['qos','partition','maxRows','maxMessages','responseStatus','keepAlive'];
const choices = { provider: ['openai','anthropic','ollama'], format: ['','csv','json'], soapVersion: ['1.1','1.2'], sasl:['','PLAIN','SCRAM-SHA-256','SCRAM-SHA-512'] };
const fields = {
    http: ['unixSocket'], soap: ['soapAction','soapVersion'], graphql: ['variables','operationName'], 'graphql-ws': ['variables','operationName','connectionParams','maxMessages'],
    ws: ['subprotocol','binary','maxMessages'], socketio: ['event','listen','socketTransport','namespace','auth','ack','binary','maxMessages'],
    mqtt: ['mqttVersion','clientId','username','password','topic','qos','mqttFormat','retain','keepAlive','cleanSession','autoReconnect','maxMessages','mqttWill','mqttConnectProperties','mqttProperties','binary'],
    kafka: ['topic','partition','offset','key','keyBinary','clientId','compression','sasl','username','password','maxMessages','binary','recordHeaders','asyncApi','asyncMessage'],
    webhook: ['responseStatus','hmacSecret','requireSignature','signatureHeader','maxMessages'],
    ai: ['model','provider','stream'], mcp: ['transport'], sse: [],
    grpc: ['rpc','discover','proto','imports','caCert','clientCert','clientKey'], data: ['username','password','readOnly','discover','format','maxRows','caCert']
};
for (const protocol of ['http','graphql','ai','sse','soap','mcp']) fields[protocol].push('httpVersion','useCookies','proxyUrl','proxyUsername','proxyPassword','clientCert','clientKey','caPem','identityPem');
for (const protocol of ['mqtt','kafka','ws','socketio','graphql-ws']) fields[protocol].push('caCert');
function optionInput(r,key) {
    const label = {topic:t('Тема','Topic'),auth:'Auth JSON',model:t('Модель','Model'),provider:t('Провайдер','Provider'),
        listen:t('События через запятую','Listen for events, comma-separated'), ack:t('Запросить подтверждение','Request acknowledgement'),
        keyBinary:t('Ключ в Base64','Base64 Key'), clientId:t('ID клиента','Client ID'), offset:t('Смещение (earliest, latest, число)','Offset (earliest, latest, number)'),
        socketTransport:t('Транспорт','Transport'), compression:t('Сжатие','Compression'),
        mqttVersion:t('Версия MQTT','MQTT Version'),mqttFormat:t('Формат сообщения','Message Format'),
        qos:'QoS',retain:t('Хранить последнее сообщение','Retain Message'),cleanSession:t('Новый сеанс','Clean Session'),
        autoReconnect:t('Переподключаться при обрыве','Auto Reconnect'),keepAlive:t('Интервал проверки связи, с','Keep Alive, s'),mqttWill:t('Сообщение при обрыве связи · JSON','Last Will · JSON'),
        mqttConnectProperties:t('Свойства подключения · JSON','Connection Properties · JSON'),
        mqttProperties:t('Свойства сообщения · JSON','Message Properties · JSON'),
        event:t('Событие','Event'), maxMessages:t('Лимит сообщений','Message limit'), stream:t('Поток','Stream'), discover:t('Показать схему','Discover schema'),
        variables:t('Переменные','Variables'), password:t('Пароль','Password'), username:t('Имя пользователя','Username'), proto:'.proto',
        binary:'Base64', maxRows:t('Лимит строк','Row limit'),readOnly:t('Только чтение','Read only'), caCert:'CA PEM'}[key] || key;
    const value = r.options[key];
    const change = v => {
        r.options[key] = v;
        if (key === 'hmacSecret') {
            r.options.requireSignature = !!v;
            const checkbox = main.querySelector('[aria-label="requireSignature"]');
            if (checkbox) checkbox.checked = !!v;
        }
    };
    const type = ['password','key','hmacSecret'].includes(key) ? 'password' : numeric.includes(key) ? 'number' :
        [...jsonOptions,'caCert','proto','caPem','identityPem','clientKey','clientCert'].includes(key) ? 'area' : 'text';
    if (booleans.includes(key)) return el('label','line toggle',check(value ?? (key === 'readOnly' || key === 'cleanSession'),label,change,true),label);
    if (key === 'mqttVersion') return field(label,select({'5':'5.0','3.1.1':'3.1.1'},value || '3.1.1',label,change));
    if (key === 'mqttFormat') return field(label,select({text:t('Текст','Text'),json:'JSON',base64:'Base64',hex:'Hex'},value || (r.options.binary ? 'base64' : 'text'),label,change));
    if (key === 'qos') return field(label,select({0:'0',1:'1',2:'2'},value ?? 0,label,change));
    if (key === 'socketTransport') return field(label,select({auto:t('Авто','Auto'),websocket:'WebSocket',polling:'HTTP long polling'},value || 'auto',label,change));
    if (key === 'compression') return field(label,select({none:t('Без сжатия','None'),gzip:'gzip',snappy:'Snappy'},value || 'none',label,change));
    if (key === 'transport') return field(t('Транспорт','Transport'),select({
        auto:t('Авто','Auto'),streamable:'Streamable HTTP',sse:'SSE · Legacy',stdio:'STDIO'
    },value === 'streamable-http' ? 'streamable' : value || 'auto',label,change));
    if (choices[key]) return field(label,select(Object.fromEntries(choices[key].map(v => [v,v || 'Auto'])),value ?? choices[key][0],label,change));
    const n = input(value,label,change,type,jsonOptions.includes(key) ? '{}' : '');
    if (Object.hasOwn(mqttExamples,key)) {
        n.placeholder = mqttExamples[key];
        n.classList.add('sensitive');
    }
    if (key === 'keepAlive') { n.placeholder = '60'; n.max = '65535'; }
    if (['clientKey','identityPem','auth','connectionParams'].includes(key)) n.classList.add('sensitive');
    if (type === 'number') n.min = '0';
    return field(label,n);
}
function kafkaDiagnostic(result) {
    const reasons = {
        document:t('Проверьте синтаксис JSON или YAML.','Check the JSON or YAML syntax.'),
        version:t('Нужен документ AsyncAPI 2 или 3.','Expected an AsyncAPI 2 or 3 document.'),
        limit:t('Превышен лимит размера или сложности схемы.','Schema size or complexity limit exceeded.'),
        reference:t('Ссылка отсутствует или ведёт за пределы документа.','A reference is missing or outside this document.'),
        ambiguous:t('Названия тем и сообщений должны быть уникальными.','Topic and message names must be unique.'),
        topic:t('Выберите тему из документа.','Select a topic in this document.'),
        message:t('Выберите сообщение для этой темы.','Select a message for this topic.'),
        format:t('Нужна схема JSON для сообщения Kafka.','Expected a JSON payload schema for Kafka.'),
        schema:t('Не удалось прочитать схему сообщения.','Could not compile this payload schema.'),
        json:t('Сообщение должно содержать JSON.','Expected a JSON message.'),
        shape:t('Несоответствие схеме','Schema mismatch') + (result.path ? ' · ' + result.path : ''),
        binary:t('Проверьте Base64.','Check the Base64 payload.'),
        tombstone:t('Запись удалена, значение отсутствует.','Tombstone record with no value.')
    };
    return result.status === 'valid' ? t('Сообщение соответствует схеме.','The message matches the schema.') :
        reasons[result.reason] || t('Не удалось проверить сообщение.','Could not check the message.');
}
function kafkaBadge(result) {
    if (!result) return null;
    const label = result.status === 'valid' ? t('Совпадает','Valid') : result.status === 'invalid' ? t('Несовпадение','Invalid') : t('Не проверено','Unchecked');
    return labelled(span('badge ' + (result.status === 'valid' ? 'success' : result.status === 'invalid' ? 'failure' : ''),'JSON · ' + label),kafkaDiagnostic(result));
}
function kafkaSchemaButton(d) {
    const linked = d.r.options.asyncApi;
    return button(linked ? 'AsyncAPI · ' + (d.r.options.asyncMessage || t('Связано','Linked')) : t('Связать AsyncAPI','Link AsyncAPI'),
        () => kafkaSchemaDialog(d),'soft truncate',protocolGlyph('kafka'));
}
function kafkaPreview(r,asyncApi,topic,asyncMessage,validationOnly = false) {
    // The local SCHEMA method has no dependency on broker settings or credentials.
    // Never interpolate variables inside the specification.
    const env = expandedEnv(scopesFor(currentEnv(),collection(active.collectionId),{}));
    const apply = value => { try { return resolve(value,env); } catch { return value; } };
    return auxiliary({protocol:'kafka',method:'SCHEMA',url:'kafka://localhost',timeoutMs:10000,
        options:{asyncApi,topic:apply(topic),asyncMessage,binary:r.options.binary === true,validationOnly},
        body:r.method === 'PRODUCE' ? apply(r.body) : ''});
}
function kafkaLiveCheck(d,editor,bar) {
    const r = d.r;
    const status = span('');
    bar.append(status);
    let revision = 0, timer;
    function schedule() {
        const id = ++revision;
        clearTimeout(timer);
        status.replaceChildren();
        if (r.method !== 'PRODUCE') return;
        timer = setTimeout(async () => {
            if (!editor.isConnected || active !== d) return;
            let result;
            try { result = (await kafkaPreview(r,r.options.asyncApi,r.options.topic,r.options.asyncMessage,true)).schemaValidation; }
            catch { result = {status:'unvalidated'}; }
            if (id === revision && editor.isConnected) status.replaceChildren(kafkaBadge(result));
        },350);
    }
    editor.addEventListener('input',schedule);
    bar.addEventListener('input',schedule);
    bar.addEventListener('change',schedule);
    schedule();
}
function kafkaSchemaDialog(d) {
    const r = d.r, opts = r.options;
    let topic = text(opts.topic), message = text(opts.asyncMessage), ticket = 0;
    const preview = box('field'), controls = box('line wrap');
    const source = input(opts.asyncApi,'AsyncAPI',() => {
        message = '';
        ++ticket;
        preview.replaceChildren();
        submit.disabled = true;
    },'area','AsyncAPI 2 / 3 · JSON / YAML');
    const current = () => dialog.open && source.isConnected && active === d && d.r === r;
    function apply() {
        if (!current() || submit.disabled) return false;
        Object.assign(opts,{asyncApi:source.value,asyncMessage:message,topic});
        d.dirty = true;
        requestPane(d);
    }
    modal('Kafka · AsyncAPI',[hint(t('Локальная копия сохранится с запросом. Проверка не блокирует отправку.','A local copy is saved with the request. Validation never blocks delivery.')),
        source,controls,preview],t('Связать','Link Schema'),apply,'wide');
    const submit = dialog.querySelector('.footer .primary');
    submit.disabled = true;
    async function read() {
        const id = ++ticket;
        submit.disabled = true;
        preview.replaceChildren();
        if (!source.value.trim()) return;
        if (size(source.value) > 96 * 1024) return preview.append(hint(t('Документ больше 96 КиБ.','Document exceeds 96 KiB.')));
        preview.append(hint(t('Читаю схему…','Reading schema…')));
        try {
            const result = await kafkaPreview(r,source.value,topic,message);
            if (!current() || ticket !== id) return;
            const choices = values => Object.fromEntries([['','—'],...list(values).map(v => [v,v])]);
            const pick = box('fields');
            if (result.topics?.length) {
                const title = t('Тема','Topic');
                pick.append(field(title,select(choices(result.topics),topic,title,v => { topic = v; message = ''; read(); })));
            }
            if (result.choices?.length) {
                const title = t('Сообщение','Message');
                pick.append(field(title,select(choices(result.choices),result.selected,title,v => { message = v; read(); })));
            }
            preview.replaceChildren(pick);
            if (!Object.hasOwn(result,'payload')) return preview.append(hint(kafkaDiagnostic(result.schemaValidation)));
            message = result.selected;
            submit.disabled = false;
            if (protectedText.test(source.value)) preview.append(hint(t('Возможны секретные данные. Схема останется в этой вкладке.','Potential secrets detected. This schema stays in this tab.')));
            if (r.method === 'PRODUCE') {
                preview.append(box('line wrap',kafkaBadge(result.schemaValidation),span('path',kafkaDiagnostic(result.schemaValidation))));
                if (Object.hasOwn(result,'example')) preview.append(button(t('Связать и заменить тело примером','Link and Replace Body With Example'),() => {
                    if (!current() || ticket !== id || submit.disabled) return;
                    r.body = JSON.stringify(result.example,null,2);
                    r.bodyType = 'raw';
                    opts.binary = false;
                    apply();
                    closeDialog();
                },'soft'));
            }
            const payload = input(JSON.stringify(result.payload,null,2),t('Схема сообщения','Payload Schema'),null,'area');
            payload.readOnly = true;
            preview.append(field(payload.title,payload));
        } catch (e) {
            if (current() && ticket === id) preview.replaceChildren(hint(e.message));
        }
    }
    controls.append(button(t('Открыть файл','Open File'),() => pickFile(async file => {
        const id = ++ticket;
        const content = await file.text();
        if (!current() || ticket !== id) return;
        source.value = content;
        message = '';
        read();
    }),'soft','folder-opened'),button(t('Проверить','Check'),read));
    if (opts.asyncApi) controls.append(space(),button(t('Отвязать','Unlink'),() => {
        delete opts.asyncApi;
        delete opts.asyncMessage;
        d.dirty = true;
        closeDialog();
        requestPane(d);
    },'bare'));
    if (source.value) read();
}
function optionsPanel(d) {
    const r = d.r;
    const http = ['http','graphql','ai','sse','soap','mcp'].includes(r.protocol);
    const transport = ['caPem','identityPem','clientCert','clientKey','proxyUrl','proxyUsername','proxyPassword','httpVersion','useCookies'];
    const opts = box('fields',fields[r.protocol].filter(key => {
        if (r.protocol === 'mqtt') return key !== 'binary' && (!mqtt5Only(key) || r.options.mqttVersion === '5');
        return !['asyncApi','asyncMessage'].includes(key) && (!http || !transport.includes(key));
    }).map(key => optionInput(r,key)));
    if (r.protocol === 'mqtt') opts.querySelector('select').addEventListener('change', () => requestPane(d));
    if (r.protocol === 'kafka') opts.append(kafkaSchemaButton(d));
    opts.append(field(t('Время ожидания, мс','Timeout, ms'),input(r.timeoutMs || state.settings.timeoutMs,'Timeout',v => { r.timeoutMs = Number(v); },'number')));
    if (r.protocol === 'mcp') opts.querySelector('select').addEventListener('change', () => requestPane(d));
    const panel = box('options', hint(r.protocol === 'mcp' ? mcpHelp(r) : examples[r.protocol]),opts);
    if (!http || noHttpAuth(r)) return panel;
    const auth = actualAuth(r,collection(d.collectionId));
    if (auth.connection) {
        panel.append(hint(t('Подключения из Связки ключей используют сетевые настройки JDE.','Keychain connections use the network settings of JDE.')));
        return panel;
    }
    const o = r.options;
    const versionLabel = t('Версия HTTP','HTTP Version');
    opts.append(field(versionLabel,select({auto:t('Авто','Auto'),'1.1':'HTTP/1.1','2':'HTTP/2'},o.httpVersion || 'auto',versionLabel,v => { o.httpVersion = v; })));
    if (!o.unixSocket && auth.type !== 'aws' && !signedAuth(auth)) {
        const label = t('Cookie сеанса','Session Cookies');
        opts.append(field(label,select({inherit:t('Как в настройках','Use Settings'),true:t('Включены','On'),false:t('Выключены','Off')},String(o.useCookies ?? 'inherit'),label,v => {
            if (v === 'inherit') delete o.useCookies;
            else o.useCookies = v === 'true';
        })),button(t('Управление Cookie','Manage Cookies'),orbitCookieManager,'soft'));
    }
    const edit = (key,label,type = 'text',placeholder = '') => {
        const node = input(o[key],label,v => { o[key] = v; },type,placeholder);
        if (key === 'clientKey' || key === 'identityPem') node.classList.add('sensitive');
        return field(label,node);
    };
    const temporary = t('Данные действуют только в этом сеансе.','These values are kept for this session only.');
    if (!o.unixSocket) panel.append(el('details','',el('summary','',t('HTTP(S)-прокси','HTTP(S) Proxy')),hint(temporary),
        box('fields',edit('proxyUrl',t('Адрес прокси','Proxy URL'),'text','http://127.0.0.1:8080'),
            edit('proxyUsername',t('Пользователь','Username')),edit('proxyPassword',t('Пароль','Password'),'password'))));
    panel.append(el('details','',el('summary','',t('Сертификаты TLS и mTLS','TLS and mTLS Certificates')),hint(temporary),
        box('fields',edit('caPem',t('Корневые сертификаты CA (PEM)','CA Certificates (PEM)'),'area'),
            edit('clientCert',t('Сертификат клиента (PEM)','Client Certificate (PEM)'),'area'),
            edit('clientKey',t('Закрытый ключ клиента (PEM)','Client Private Key (PEM)'),'area'),
            o.identityPem ? edit('identityPem',t('Сертификат и ключ (PEM)','Combined Identity (PEM)'),'area') : null)));
    return panel;
}
function orbitCookieManager() {
    closeDialog();
    dialog.className = 'wide';
    dialog.append(line(el('h2','',t('Cookie сеанса','Session Cookies')),space(),tool('close',t('Закрыть','Close'),closeDialog)),
        hint(t('Cookie удаляются по истечении срока действия или при завершении сеанса Voyager. Значения скрыты.',
            'Cookies expire automatically or when the Voyager session ends. Values are hidden.')),
        box('orbit-cookies',hint(t('Загрузка…','Loading…'))));
    dialog.showModal();
    post('cookies',{operation:'list'});
}
window.addEventListener('message',event => {
    if (event.data?.kind !== 'cookies' || !dialog.open) return;
    const area = dialog.querySelector('.orbit-cookies');
    if (!area) return;
    const items = list(event.data.items);
    const refresh = button(t('Обновить','Refresh'),() => post('cookies',{operation:'list'}),'soft','refresh');
    area.replaceChildren(...items.map(item => {
        const origin = (item.hostOnly ? '' : '.') + item.domain + (item.localPort ? ':' + item.localPort : '') + item.path;
        const expires = item.expiresMs == null ? t('До конца сеанса','Session') : new Date(item.expiresMs).toLocaleString(locale);
        const flags = [expires,item.secure && 'Secure',item.httpOnly && 'HttpOnly'].filter(Boolean).join(' · ');
        return box('line setting',box('grow path',el('b','',item.name),hint(origin),hint(flags)),
            trash(() => post('cookies',{operation:'delete',cookieId:item.cookieId})));
    }));
    if (!items.length) area.append(hint(t('Нет сохранённых cookie.','No stored cookies.')));
    const clear = button(t('Удалить все','Clear All'),() => {
        clear.textContent = t('Подтвердить удаление всех cookie','Confirm Clear All Cookies');
        clear.onclick = () => post('cookies',{operation:'clear'});
    },'bare red');
    area.append(box('line footer',items.length ? clear : null,space(),refresh,button(t('Готово','Done'),closeDialog,'primary')));
});
function mcpHelp(r) {
    return r.options.transport === 'stdio'
        ? t('Введите в адресной строке ID разрешённого инструмента без аргументов, например demo-mcp.','Enter an approved tool ID such as demo-mcp in the address bar, without arguments.')
        : 'JSON-RPC 2.0';
}
// Form support is opt-in per open draft. Imported requests, scheduled runs,
// discovery and stdio never inherit this permission.
const mcpForms = new WeakSet();
function mcpElicit(session,message) {
    const {d,id} = session;
    const answer = (choice,content) => post('send',{id,step:message.step,choice,content});
    if (!session.sent?.options?.elicitation || page!=='request' || d!==active || dialog.open ||
        message.origin !== new URL(session.sent.url).origin) return answer('cancel');
    let args;
    try { args = mcpArgs(message.schema); }
    catch { return answer('decline'); }
    const warning = hint(t('Ответ уйдёт этому серверу. Не вводите пароли, ключи или платёжные данные.',
        'Your answer goes to this server. Never enter passwords, keys or payment details.'));
    const title = t('Запрос данных MCP','MCP Input Request');
    const content = box('field',heading(message.origin),warning,el('pre','sample',text(message.message)),args.node);
    modal(title,content,t('Отправить ответ','Send Answer'),()=>false);
    const submit = dialog.querySelector('.footer .primary');
    submit.type = 'button';
    const cleanup = () => {
        dialog.removeEventListener('close',dismiss);
        delete session.dismissForm;
    };
    const dismiss = () => {
        if (dialog.open && content.isConnected) return;
        cleanup();
        answer('cancel');
    };
    dialog.addEventListener('close',dismiss);
    session.dismissForm = () => {
        cleanup();
        if (content.isConnected) closeDialog();
    };
    submit.onclick = () => {
        try {
            const values = args.read();
            if (protectedText.test(JSON.stringify(values))) throw new Error(t('Не отправляйте секреты через форму.','Do not send secrets through this form.'));
            session.dismissForm();
            answer('accept',values);
        } catch (e) { dialog.querySelector('.error').textContent = e.message; }
    };
    submit.before(button(t('Отклонить','Decline'),()=>{
        session.dismissForm();
        answer('decline');
    }));
}
// A server can supply arbitrary argument names, defaults and URI templates.
// Escape placeholders before the normal Voyager {{variable}} expansion pass.
const mcpBody = rpc => JSON.stringify(rpc,null,2).replaceAll('{{','\\u007b\\u007b');
function mcpArgs(schema,complete) {
    const node = box('field'), controls = new Map();
    const props = Object.entries(schema?.properties || {});
    if (props.length > 100) throw new Error(t('Слишком много полей. Используйте JSON.','Too many fields. Use JSON instead.'));
    for (const [name,prop] of props) {
        const type = text(prop?.type) || 'JSON', required = list(schema?.required).includes(name);
        const choices = type === 'boolean' ? [false,true] : list(prop?.enum).length ? prop.enum :
            list(prop?.oneOf).map(item=>item?.const).filter(v=>v !== undefined);
        const label = name + (required ? ' *' : '') + ' · ' + type;
        const raw = prop?.default;
        let control;
        if (choices.length) {
            if (choices.length > 500) throw new Error(t('Слишком много вариантов. Используйте JSON.','Too many choices. Use JSON instead.'));
            const items = Object.fromEntries(choices.map((v,i)=>[String(i),text(prop?.oneOf?.[i]?.title) || String(v)]));
            control = select({},'',name);
            control.add(new Option('—',''));
            for (const [k,v] of Object.entries(items)) control.add(new Option(v,k));
            const index = choices.indexOf(raw);
            control.value = index < 0 ? '' : String(index);
        } else {
            const multi = !['number','integer','string'].includes(type);
            control = input(raw == null ? '' : multi ? JSON.stringify(raw) : String(raw),name,null,
                multi ? 'area' : 'text',multi ? 'JSON' : '');
        }
        const wrap = field(label,control);
        if (prop?.description) wrap.append(hint(text(prop.description)));
        controls.set(name,{control,choices,required,type,prop});
        if (complete && !choices.length && type === 'string') {
            const results = box('line wrap');
            const suggest = button(t('Подсказать','Suggest'),async () => {
                suggest.disabled = true;
                results.replaceChildren();
                try {
                    const others = Object.fromEntries([...controls].filter(([key,item])=>key!==name && item.control.value)
                        .map(([key,item])=>[key,item.control.value]));
                    const value = control.value;
                    const values = await complete({name,value},others);
                    if (!node.isConnected || control.value !== value) return;
                    for (const option of values) results.append(button(option,() => {
                        control.value = option;
                        results.replaceChildren();
                    }));
                    if (!values.length) results.append(hint(t('Нет вариантов','No suggestions')));
                } catch (e) { results.append(box('error',e.message)); }
                finally { suggest.disabled = false; }
            },'bare');
            control.addEventListener('input',()=>results.replaceChildren());
            wrap.append(line(suggest,results));
        }
        node.append(wrap);
    }
    return {node, read() {
        const args = Object.create(null);
        for (const [name,{control,choices,required,type,prop}] of controls) {
            const raw = control.value;
            if (raw === '' && !required) continue;
            try {
                if (!raw) throw new Error();
                const v = choices.length ? choices[Number(raw)] : type === 'string' ? raw : JSON.parse(raw);
                if (type === 'integer' && !Number.isSafeInteger(v) ||
                    type === 'number' && !Number.isFinite(v) ||
                    type === 'object' && (!v || typeof v !== 'object' || Array.isArray(v)) ||
                    type === 'array' && !Array.isArray(v) ||
                    typeof v === 'number' && (v < prop.minimum || v > prop.maximum) ||
                    typeof v === 'string' && ([...v].length < prop.minLength || [...v].length > prop.maxLength)) throw new Error();
                args[name] = v;
            } catch {
                control.focus();
                throw new Error(t('Проверьте поле ','Check field ') + name + ' · ' + type);
            }
        }
        return args;
    }};
}

// MCP template completions supply strings. Expand scalar URI variables locally.
// The resulting URI is a resources/read argument, never a network destination.
function mcpTemplate(template) {
    const terms = /\{([+#./;?&]?)([^{}]+)\}/g;
    const properties = Object.create(null), required = [];
    for (const [,op,names] of template.matchAll(terms)) for (const name of names.split(',')) {
        if (!/^[\w.%-]+$/.test(name)) throw new Error(t('Используйте JSON для этого шаблона.','Use JSON for this template.'));
        properties[name] = {type:'string'};
        if (!['?','&',';'].includes(op)) required.push(name);
    }
    const encode = v => encodeURIComponent(v).replace(/[!'()*]/g,c=>'%'+c.charCodeAt(0).toString(16).toUpperCase());
    return {properties,required,expand:args=>template.replace(terms,(_,op,names)=>{
        const tokens = names.split(',').filter(name=>Object.hasOwn(args,name)).map(name=>{
            const v = args[name];
            if (['?','&',';'].includes(op)) return name+'='+encode(v);
            if (['+','#'].includes(op)) return v.split(/([:/?#\[\]@!$&'()*+,;=])/).map((part,i)=>i%2 ? part : encode(part)).join('');
            return encode(v);
        });
        const sep = op === '?' ? '&' : [';','.','/','&'].includes(op) ? op : ',';
        return tokens.length ? (op === '+' ? '' : op) + tokens.join(sep) : '';
    })};
}

function mcpDialog(d) {
    const r = d.r, area = box('field'), banner = box('field'), nav = box(''), err = box('error');
    let revision = 0, build, base, capabilities;
    const groups = [
        ['tools',t('Инструменты','Tools'),'tools/list'],
        ['prompts',t('Промпты','Prompts'),'prompts/list'],
        ['resources',t('Ресурсы','Resources'),'resources/list'],
        ['resourceTemplates',t('Шаблоны URI','URI Templates'),'resources/templates/list']
    ];
    const valid = () => dialog.open && area.isConnected && active === d && d.r === r;
    modal(t('Обзор MCP','Browse MCP'),[banner,nav,err,area],t('Подставить запрос','Use Request'),()=>{
        if (!build || !valid()) return false;
        r.body = mcpBody(build());
        r.bodyType = 'raw';
        d.dirty = true;
        requestPane(d);
    },'wide');
    const submit = dialog.querySelector('.footer .primary');
    submit.disabled = true;
    async function rpc(method,params={}) {
        const reply = await auxiliary({...base,body:mcpBody({method,params})});
        if (!validStatus('mcp',reply.status)) throw new Error('HTTP '+reply.status);
        const json = JSON.parse(reply.body);
        if (json?.error) throw new Error(text(json.error.message) || 'MCP error');
        if (!json?.result || typeof json.result !== 'object') throw new Error(t('Нет результата MCP','Missing MCP result'));
        return json.result;
    }
    function choose(group,item,details) {
        submit.disabled = true;
        build = null;
        details.replaceChildren(heading(text(item.name) || text(item.uri)),hint(text(item.description)));
        const template = group === 'resourceTemplates' ? mcpTemplate(text(item.uriTemplate)) : null;
        const prompt = group === 'prompts';
        const schema = prompt ? {
            properties:Object.fromEntries(list(item.arguments).map(arg=>[arg.name,{type:'string',description:arg.description}])),
            required:list(item.arguments).filter(arg=>arg.required).map(arg=>arg.name)
        } : template || item.inputSchema;
        const ref = prompt ? {type:'ref/prompt',name:item.name} : {type:'ref/resource',uri:item.uriTemplate};
        const complete = capabilities.completions && (prompt || template) ? async (argument,others)=>{
            const result = await rpc('completion/complete',{ref,argument,context:{arguments:others}});
            return list(result.completion?.values).filter(x=>typeof x==='string').slice(0,100);
        } : null;
        const args = mcpArgs(schema,complete);
        if (item.uri || item.uriTemplate) details.append(el('pre','sample',text(item.uri || item.uriTemplate)));
        details.append(args.node);
        if (group === 'tools' && item.inputSchema) {
            details.append(el('details','',el('summary','','JSON Schema'),el('pre','sample',JSON.stringify(item.inputSchema,null,2))));
        }
        build = () => group === 'tools' || prompt
            ? {method:prompt ? 'prompts/get' : 'tools/call',params:{name:item.name,arguments:args.read()}}
            : {method:'resources/read',params:{uri:template ? template.expand(args.read()) : item.uri}};
        submit.disabled = false;
    }
    async function load(group,cursor) {
        const seq = ++revision;
        submit.disabled = true;
        build = null;
        err.textContent = '';
        area.replaceChildren(hint(t('Загрузка…','Loading…')));
        const visible = groups.filter(([key])=>capabilities[key === 'resourceTemplates' ? 'resources' : key]);
        nav.replaceChildren(tabs(visible.map(([key,label])=>[key,label]),group,key=>load(key)));
        try {
            const method = groups.find(([key])=>key===group)[2];
            const reply = await rpc(method,cursor ? {cursor} : {});
            if (!valid() || seq!==revision) return;
            const items = list(reply[group]).filter(item=>text(item?.[group === 'resources' ? 'uri' : group === 'resourceTemplates' ? 'uriTemplate' : 'name']));
            const details = box('field'), options = box('field');
            const search = input('',t('Поиск по странице','Search Page'),paint,'search',t('Поиск по странице','Search this page'));
            function paint() {
                const matches = items.filter(item=>[item.name,item.uri,item.uriTemplate,item.description].some(s=>text(s).toLowerCase().includes(search.value.toLowerCase())));
                const picker = select(Object.fromEntries(matches.map((item,i)=>[i,text(item.name)||item.uri||item.uriTemplate])),'0',method,pick);
                function pick() {
                    err.textContent = '';
                    try { choose(group,matches[Number(picker.value)],details); }
                    catch (e) { err.textContent = e.message; }
                }
                details.replaceChildren();
                submit.disabled = true;
                build = null;
                if (!matches.length) return options.replaceChildren(hint(t('Ничего не найдено','No matches')));
                options.replaceChildren(picker);
                pick();
            }
            area.replaceChildren(search,options,details);
            if (text(reply.nextCursor)) area.append(button(t('Следующая страница','Next Page'),()=>load(group,reply.nextCursor)));
            paint();
        } catch (e) {
            if (valid() && seq===revision) { area.replaceChildren(); err.textContent = e.message; }
        }
    }
    const connect = button(t('Загрузить возможности','Load Capabilities'),async ()=>{
        connect.disabled = true;
        err.textContent = '';
        try {
            base = prepare({...r,body:'',bodyType:'raw'},collection(d.collectionId),currentEnv());
            const result = await rpc('initialize');
            if (!valid()) return;
            capabilities = result.capabilities || {};
            banner.replaceChildren(hint([text(result.serverInfo?.name),text(result.serverInfo?.version),text(result.protocolVersion)].filter(Boolean).join(' · ')));
            const first = groups.find(([key])=>capabilities[key]);
            if (first) load(first[0]);
            else area.replaceChildren(hint(t('Нет инструментов, промптов и ресурсов.','No tools, prompts or resources.')));
        } catch (e) { if (valid()) err.textContent = e.message; }
        finally { connect.disabled = false; }
    },'soft','refresh');
    banner.append(hint(t('Сначала выберите метод. Отправка запроса выполняется отдельно.','Choose a method, then send the prepared request separately.')),line(connect));
}
// Schema discovery is separate from Run. Never submit the draft body or variables.
function schemaRequest(d) {
    const r = clone(d.r);
    r.bodyType = 'raw';
    r.body = '';
    if (r.protocol === 'grpc') {
        if (text(r.options.proto).trim()) {
            // grpc::call compiles local discovery before opening a channel. Keep
            // the endpoint and credentials out of this operation entirely.
            const local = request('grpc','grpc:local-schema');
            local.options = {discover:true,proto:r.options.proto,imports:r.options.imports};
            const compiled = prepare(local,null,currentEnv());
            if (!text(compiled.options.proto).trim()) throw new Error(t('Пустой .proto','Empty .proto'));
            return compiled;
        }
        r.options.discover = true;
        delete r.options.rpc;
    } else {
        if (r.protocol !== 'graphql') throw new Error(t('Вставьте схему JSON','Paste a JSON schema'));
        delete r.options.variables;
        delete r.options.operationName;
        r.method = 'POST';
        let ref = 'kind name';
        for (let i = 0; i < 9; i++) ref = 'kind name ofType { ' + ref + ' }';
        r.body = 'query VoyagerSchema { __schema { queryType { name } mutationType { name } subscriptionType { name } ' +
            'types { name kind fields { name description args { ...Input } type { ...Ref } } ' +
            'inputFields { ...Input } enumValues { name } } } }\n' +
            'fragment Input on __InputValue { name defaultValue type { ...Ref } }\nfragment Ref on __Type { ' + ref + ' }';
    }
    return prepare(r,collection(d.collectionId),currentEnv());
}

const graphName = value => /^[A-Za-z_]\w{0,255}$/.test(text(value));
const graphFields = type => list(type?.fields).filter(f => graphName(f?.name));
const graphRequired = arg => arg.type?.kind === 'NON_NULL' && arg.defaultValue == null;
function graphRef(ref, depth = 0) {
    if (['NON_NULL','LIST'].includes(ref?.kind)) {
        if (depth >= 10) throw new Error(t('Слишком глубокий тип GraphQL','GraphQL type nesting limit exceeded'));
        const inner = graphRef(ref.ofType,depth + 1);
        inner.label = ref.kind === 'LIST' ? '[' + inner.label + ']' : inner.label + '!';
        return inner;
    }
    if (!graphName(ref?.name)) throw new Error(t('Неверный тип GraphQL','Invalid GraphQL type'));
    return {name:ref.name,label:ref.name,composite:['OBJECT','INTERFACE','UNION'].includes(ref.kind)};
}
function graphSchema(data) {
    const schema = data?.data?.__schema ?? data?.__schema ?? data;
    const types = new Map();
    for (const type of list(schema?.types)) {
        if (!graphName(type?.name) || type.name.startsWith('__')) continue;
        for (const f of [...graphFields(type), ...list(type.inputFields)]) {
            graphRef(f?.type);
            for (const arg of list(f?.args)) graphRef(arg?.type);
        }
        types.set(type.name,type);
    }
    const roots = new Map();
    for (const op of ['query','mutation','subscription']) {
        const root = types.get(schema?.[op + 'Type']?.name);
        if (graphFields(root).length) roots.set(op,root);
    }
    if (!roots.size) throw new Error(text(data?.errors?.[0]?.message) || t('Нет операций в схеме GraphQL','No operations in the GraphQL schema'));
    return {types,roots};
}

// Bound both depth and breadth. Recursive input types may refer back to themselves.
function graphOperation(schema, op, root, args, selected) {
    const variables = Object.create(null), declarations = [];
    let remaining = 128;
    function example(ref,depth = 0) {
        if (--remaining < 0 || depth > 12) return null;
        if (ref.kind === 'NON_NULL') return example(ref.ofType,depth+1);
        if (ref.kind === 'LIST') return [example(ref.ofType,depth+1)];
        const type = schema.types.get(ref.name);
        if (type?.kind === 'INPUT_OBJECT') {
            const result = Object.create(null);
            for (const f of list(type.inputFields)) {
                if (remaining <= 0) break;
                if (graphName(f?.name) && graphRequired(f)) result[f.name] = example(f.type,depth+1);
            }
            return result;
        }
        const first = type?.enumValues?.[0]?.name;
        if (graphName(first)) return first;
        if (ref.name === 'Boolean') return false;
        if (['Int','Float'].includes(ref.name)) return 0;
        return ref.name === 'ID' ? '1' : '';
    }
    function write(field, children, indent) {
        const params = [];
        for (const arg of list(field.args)) {
            if (!graphName(arg?.name) || !(graphRequired(arg) || (children === selected && args.has(arg.name)))) continue;
            let key = arg.name;
            if (Object.hasOwn(variables,key)) key += '_' + declarations.length;
            while (Object.hasOwn(variables,key)) key += '_';
            variables[key] = example(arg.type);
            declarations.push('$' + key + ': ' + graphRef(arg.type).label);
            params.push(arg.name + ': $' + key);
        }
        let row = indent + field.name + (params.length ? '(' + params.join(', ') + ')' : '');
        if (graphRef(field.type).composite) {
            const lines = [...children].map(([f,next]) => write(f,next,indent + '  '));
            row += ' {\n' + (lines.join('\n') || indent + '  __typename') + '\n' + indent + '}';
        }
        return row;
    }
    const body = write(root,selected,'  ');
    const name = root.name[0].toUpperCase() + root.name.slice(1);
    const defs = declarations.length ? '(' + declarations.join(', ') + ')' : '';
    return {body:op + ' ' + name + defs + ' {\n' + body + '\n}', operationName:name, variables:JSON.stringify(variables,null,2)};
}

function graphBuilder(schema, isSocket) {
    const operations = [...schema.roots.keys()];
    const area = box('field'), preview = el('pre','sample');
    let op = isSocket && schema.roots.has('subscription') ? 'subscription' : operations[0], draft;
    const kind = select(Object.fromEntries(operations.map(k => [k,k])),op,t('Операция','Operation'),v => { op = v; showRoot(); });
    const roots = box('grow');
    function showRoot() {
        const fields = graphFields(schema.roots.get(op));
        const pick = select(Object.fromEntries(fields.map(f => [f.name,f.name])),fields[0].name,t('Поле','Field'),key => show(fields.find(f => f.name === key)));
        roots.replaceChildren(pick);
        show(fields[0]);
    }
    function show(f) {
        const args = new Set(), selected = new Map();
        const update = () => {
            draft = graphOperation(schema,op,f,args,selected);
            preview.textContent = draft.body + (draft.variables !== '{}' ? '\n\n' + draft.variables : '');
        };
        function choicesFor(ref, selection, depth) {
            const fields = graphFields(schema.types.get(graphRef(ref).name));
            const group = box('');
            if (depth) group.style.paddingLeft = '16px';
            for (const child of fields) {
                const nested = box('');
                const tick = check(false,child.name,on => {
                    if (on) {
                        const next = new Map();
                        selection.set(child,next);
                        if (depth < 5 && graphRef(child.type).composite) nested.append(choicesFor(child.type,next,depth+1));
                    } else {
                        selection.delete(child);
                        nested.replaceChildren();
                    }
                    update();
                });
                const row = el('label','line row',tick,span('truncate',child.name),space(),span('small',graphRef(child.type).label));
                row.title = text(child.description);
                group.append(row,nested);
            }
            return group;
        }
        const params = list(f.args).filter(arg => graphName(arg?.name)).map(arg => {
            const tick = check(graphRequired(arg),arg.name,on => {
                if (on) args.add(arg.name);
                else args.delete(arg.name);
                update();
            });
            tick.disabled = graphRequired(arg);
            return el('label','line row',tick,'$' + arg.name,space(),span('small',graphRef(arg.type).label));
        });
        area.replaceChildren(hint(text(f.description)), ...params, heading(graphRef(f.type).label),choicesFor(f.type,selected,0));
        update();
    }
    showRoot();
    return {node:box('field',line(box('grow',kind),roots),area,preview), apply(r) {
        r.body = draft.body;
        r.options.operationName = draft.operationName;
        r.options.variables = draft.variables;
    }};
}

function rpcBrowser(data,r) {
    const methods = list(data).filter(m => /^[\w.]+\/\w+$/.test(text(m?.rpc)));
    if (!methods.length) throw new Error(t('В схеме нет методов gRPC','No gRPC methods in the schema'));
    const details = box('field');
    const picker = select(Object.fromEntries(methods.map(m => [m.rpc,m.rpc])),r.options.rpc || methods[0].rpc,t('Метод','Method'),show);
    let method, use;
    function show() {
        method = methods.find(m => m.rpc === picker.value) || methods[0];
        picker.value = method.rpc;
        const signature = (method.clientStreaming ? 'stream ' : '') + text(method.input) + ' → ' + (method.serverStreaming ? 'stream ' : '') + text(method.output);
        details.replaceChildren(span('path',signature));
        const label = t('Заменить тело примером','Replace Body With Example');
        use = check(!r.body.trim(),label);
        if (method.example != null) details.append(el('label','line',use,label),el('pre','sample',JSON.stringify(method.example,null,2)));
    }
    show();
    return {node:box('field',picker,details),apply(request) {
        request.options.rpc = method.rpc;
        request.options.discover = false;
        if (use.checked && method.example != null) request.body = JSON.stringify(method.example,null,2);
    }};
}

function schemaKey(r) {
    return [r.protocol,address(r),currentEnv().id,r.options.proto,r.options.imports];
}
function cachedSchema(d) {
    return d.schema && schemaKey(d.r).every((v,i) => v === d.schema.key[i]) ? d.schema.value : null;
}
function schemaDialog(d) {
    const r = d.r, grpc = r.protocol === 'grpc', socket = r.protocol === 'graphql-ws';
    const key = schemaKey(r);
    const area = box('field'), controls = box('line wrap'), error = box('error');
    const invalid = () => !dialog.open || !area.isConnected || active !== d || d.r !== r || schemaKey(r).some((v,i) => key[i] !== v);
    let builder;
    const title = grpc ? t('Методы gRPC','gRPC Methods') : t('Конструктор GraphQL','GraphQL Builder');
    const apply = grpc ? t('Выбрать метод','Use Method') : t('Заменить запрос и переменные','Replace Query and Variables');
    modal(title,[controls,error,area],apply,() => {
        if (!builder || submit.disabled || invalid()) return false;
        builder.apply(r);
        d.dirty = true;
        requestPane(d);
    },'wide');
    const submit = dialog.querySelector('.footer .primary');
    submit.disabled = true;
    function show(value) {
        builder = grpc ? rpcBrowser(value,r) : graphBuilder(value,socket);
        d.schema = {key,value};
        area.replaceChildren(builder.node);
        submit.disabled = false;
        error.textContent = '';
    }
    async function load() {
        loadButton.disabled = true;
        submit.disabled = true;
        controls.inert = true;
        error.textContent = '';
        area.replaceChildren(hint(t('Загрузка…','Loading…')));
        try {
            const result = await auxiliary(schemaRequest(d));
            if (invalid()) return;
            if (!validStatus(r.protocol,result.status)) throw new Error(result.status + ' ' + text(result.statusText));
            const json = JSON.parse(result.body);
            show(grpc ? json : graphSchema(json));
        } catch (e) {
            error.textContent = e.message;
            area.replaceChildren();
        } finally {
            controls.inert = false;
            loadButton.disabled = false;
        }
    }
    const loadButton = button(grpc ? (text(r.options.proto).trim() ? t('Прочитать .proto','Read .proto') : t('Рефлексия сервера','Server Reflection')) :
        t('Загрузить схему','Load Schema'),load,'soft',protocolGlyph(r.protocol));
    if (!socket) controls.append(loadButton);
    if (!grpc) {
        const paste = () => {
            submit.disabled = true;
            const body = input('',t('Схема JSON','JSON Schema'),null,'area','{"data":{"__schema": … }}');
            area.replaceChildren(body,button(t('Открыть JSON','Open JSON'),() => {
                try {
                    if (size(body.value) > 1024 * 1024) throw new Error(t('Схема больше 1 МиБ','Schema exceeds 1 MiB'));
                    show(graphSchema(JSON.parse(body.value)));
                } catch (e) { error.textContent = e.message; }
            }));
            body.focus();
        };
        controls.append(button(t('Вставить JSON','Paste JSON'),paste,'bare'));
        if (socket) paste();
    }
    const cached = cachedSchema(d);
    if (cached) show(cached);
    else if (!socket) area.append(hint(grpc ? t('Укажите .proto в настройках или запросите методы у сервера.','Set .proto in Options or request methods from the server.') :
        t('Загрузка отправит запрос интроспекции с текущими заголовками и авторизацией.','Loading sends an introspection query with the current headers and authorization.')));
}

// A field-context check, independent of server-side GraphQL validation. Ignore
// arguments, directives and strings when following nested selection sets.
function graphContext(schema, source) {
    const tokens = source.match(/#[^\n\r]*|"""[\s\S]*?"""|"(?:\\.|[^"\\])*"|\.\.\.|[_a-zA-Z]\w*|[{}():@]/g)?.filter(s => !s.startsWith('#')) || [];
    const stack = [], indexes = new Map();
    let next = schema.roots.get('query'), args = 0, problem = '', seen = false;
    for (let i = 0; i < tokens.length; i++) {
        const key = tokens[i];
        if (key === '(') { args++; continue; }
        if (key === ')') { if (--args < 0) break; continue; }
        if (args) continue;
        if (key === '@') { i++; continue; }
        if (key === '{') {
            stack.push(next);
            next = null;
            seen = true;
        } else if (key === '}') {
            if (!stack.length) { problem = t('Лишняя }','Unexpected }'); break; }
            if (tokens[i-1] === '{') problem ||= t('Выберите поля','Select fields');
            stack.pop();
            next = schema.roots.get('query');
        } else if (key === '...') {
            if (tokens[i+1] === 'on') { next = schema.types.get(tokens[i+2]); i += 2; }
            else if (tokens[i+1] !== '@') i++;
            else next = stack.at(-1);
        } else if (!stack.length) {
            if (key === 'fragment' && tokens[i+2] === 'on') { next = schema.types.get(tokens[i+3]); i += 3; }
            else if (['query','mutation','subscription'].includes(key)) {
                next = schema.roots.get(key);
                if (!next) problem ||= t('Нет операции ','Missing operation ') + key;
                if (graphName(tokens[i+1])) i++;
            }
        } else if (tokens[i+1] === ':') i++;
        else if (graphName(key)) {
            const parent = stack.at(-1);
            if (!parent || key.startsWith('__')) { next = null; continue; }
            if (!indexes.has(parent)) indexes.set(parent,new Map(graphFields(parent).map(f => [f.name,f])));
            const f = indexes.get(parent).get(key);
            if (!f) problem ||= t('Неизвестное поле ','Unknown field ') + parent.name + '.' + key;
            else if (tokens[i+1] !== '(' && list(f.args).some(graphRequired)) problem ||= t('Нужны аргументы для ','Missing arguments for ') + f.name;
            next = f && schema.types.get(graphRef(f.type).name);
        }
    }
    if (!seen || stack.length || args) problem ||= t('Проверьте скобки и набор полей','Check brackets and selection sets');
    return {problem,fields:args ? [] : graphFields(stack.at(-1))};
}

function graphTools(d,n,bar) {
    const missing = () => notify(t('Сначала откройте схему','Open a schema first'));
    const complete = () => {
        const schema = cachedSchema(d);
        if (!schema) return missing();
        const before = n.value.slice(0,n.selectionStart);
        const prefix = before.match(/[_a-zA-Z]\w*$/)?.[0] || '';
        const start = before.length - prefix.length;
        const end = n.selectionEnd + (n.value.slice(n.selectionEnd).match(/^\w+/)?.[0].length || 0);
        const {fields} = graphContext(schema,before.slice(0,start));
        const matches = fields.filter(f => f.name.toLowerCase().startsWith(prefix.toLowerCase()));
        if (!matches.length) return notify(t('Нет подходящих полей в позиции курсора','No matching fields at the cursor'));
        popup(trigger,...matches.slice(0,40).map(f => choice([span('truncate',f.name),space(),span('small',graphRef(f.type).label)],() => {
            n.focus();
            n.setRangeText(f.name,start,end,'end');
            n.dispatchEvent(new Event('input',{bubbles:true}));
        })));
    };
    const trigger = button(t('Подсказки','Suggest'),complete,'bare');
    trigger.title = 'Ctrl+Space';
    n.addEventListener('keydown',e => {
        if (e.ctrlKey && e.code === 'Space') { e.preventDefault(); complete(); }
    });
    bar.append(trigger,button(t('Проверить поля','Check Fields'),() => {
        const schema = cachedSchema(d);
        if (!schema) return missing();
        const {problem} = graphContext(schema,n.value);
        notify(problem || t('Неизвестных полей не найдено','No unknown fields found'));
    },'bare'));
}

function bodyPanel(d) {
    const r = d.r;
    const body = box('payload');
    const guide = {
        soap:'XML · SOAPAction', sse:'text/event-stream', ws:t('Первое сообщение после подключения','Initial message after connecting'),
        mqtt:t('CONNECT открывает сеанс. В настройках можно выбрать версию MQTT, QoS и формат сообщения.','CONNECT opens a session. Choose MQTT version, QoS and message format in Options.'),
        kafka:t('Тема, раздел и смещение в настройках','Set topic, partition and offset in Options'),
        grpc:t('Вставьте .proto в настройках или используйте рефлексию сервера.','Paste .proto in Options or use server reflection.'),
        data:t('PostgreSQL, MySQL или CSV/JSON. Для файла таблица называется data.','PostgreSQL, MySQL or CSV/JSON. Query files as table data.'),
        webhook:t('Тело ответа для входящих запросов. Локальный порт 0 выбирается автоматически.','Reply body for incoming requests. Port 0 selects a free local port.'),
        mcp:mcpHelp(r), ai:t('Промпт или JSON для API. Укажите полный URL.','Prompt or API JSON. Enter a full endpoint URL.')
    }[r.protocol];
    const bar = box('line wrap body-tools');
    if (graph(r) || r.protocol === 'grpc') {
        bar.append(button(graph(r) ? t('Схема','Schema') : t('Методы','Methods'),() => schemaDialog(d),'soft',protocolGlyph(r.protocol)));
        if (r.protocol === 'grpc' && r.options.rpc) bar.append(span('small truncate',r.options.rpc));
    }
    if (r.protocol === 'http') bar.append(select({json:'JSON',raw:'Text / XML',form:'x-www-form-urlencoded',multipart:'form-data',base64:'Base64'},r.bodyType,t('Формат','Format'),key => { r.bodyType = key; requestPane(d); }));
    if (r.protocol === 'webhook') bar.append(select(Object.fromEntries(methods.webhook.map(k => [k,k])),r.method,'Method',v => {r.method=v;}));
    if (r.protocol === 'mcp') {
        const transport = optionInput(r,'transport');
        transport.querySelector('select').addEventListener('change', () => requestPane(d));
        bar.append(transport,button(t('Обзор MCP','Browse MCP'),()=>mcpDialog(d),'soft',protocolGlyph('mcp')));
        if (!['sse','stdio'].includes(r.options.transport)) {
            const label = t('Формы сервера','Server Forms');
            bar.append(el('label','line',check(mcpForms.has(r),label,on=>on ? mcpForms.add(r) : mcpForms.delete(r)),label));
        }
    }
    if (['mqtt','kafka'].includes(r.protocol)) bar.append(select(Object.fromEntries(methods[r.protocol].map(k => [k,k])),r.method,t('Операция','Operation'),v => { r.method = v; }),optionInput(r,'topic'));
    if (r.protocol === 'kafka') bar.append(kafkaSchemaButton(d));
    if (r.protocol === 'ai') bar.append(optionInput(r,'provider'),optionInput(r,'model'),optionInput(r,'stream'));
    if (r.protocol === 'data') bar.append(button('CSV / JSON', () => pickFile(async file => {
        const version = revision;
        const contents = await file.text();
        if (version !== revision || active !== d || page !== 'request') return;
        r.options.fileData = contents;
        r.options.format = file.name.endsWith('.json') ? 'json' : 'csv';
        r.url = 'file:uploaded.' + r.options.format;
        if (!r.body) r.body = 'SELECT * FROM data LIMIT 100';
        d.dirty = true;
        render();
    }),'soft','folder-opened'),optionInput(r,'readOnly'));
    if (guide) bar.append(hint(guide));
    if (bar.childElementCount) body.append(bar);
    if (['form','multipart'].includes(r.bodyType)) body.append(keyValueRows(d,'form'));
    else {
        const n = input(r.body,t('Тело запроса','Request body'), v => { r.body = v; }, 'area',graph(r) ? 'query { … }' : r.bodyType === 'json' ? '{ }' : '');
        n.className = 'code-input';
        body.append(n);
        if (r.protocol === 'kafka' && r.options.asyncApi) kafkaLiveCheck(d,n,bar);
        if (graph(r)) {
            graphTools(d,n,bar);
            body.append(optionInput(r,'variables'));
        }
    }
    return body;
}

function queryAuth(auth) {
    return ['key','jwt'].includes(auth.type) && auth.placement === 'query';
}
function signedAuth(auth) {
    return queryAuth(auth) || ['digest','jwt','oauth1','hawk','edgegrid'].includes(auth.type);
}
function supportsSigning(r) {
    return ['http','graphql','soap','sse'].includes(r.protocol);
}
function authOwner(r,c) {
    return r.auth.type === 'inherit' ? requestFolders(c,r).reverse().find(f=>f.auth && f.auth.type !== 'inherit') || c : r;
}
function actualAuth(r,c) {
    if (noHttpAuth(r)) return {type:'none'};
    return authOwner(r,c)?.auth || {type:'none'};
}

// Keep the one-time authorization URL and handle out of cloned requests, profiles and exports.
const oauthSessions = new WeakMap();
function oauthFields(target, group, refresh) {
    const auth = target.auth;
    const grant = auth.grant || 'manual';
    const code = grant === 'authorization_code';
    const credentials = grant === 'client_credentials';
    const flows = { manual:t('Готовый токен','Access Token'), authorization_code:'Authorization Code · PKCE',
        client_credentials:'Client Credentials', refresh_token:'Refresh Token' };
    const mode = t('Способ получения','Grant Type');
    group.append(field(mode,select(flows,grant,mode,value => {
        auth.grant = value;
        if (value === 'client_credentials' && !['basic','body'].includes(auth.clientAuth)) auth.clientAuth = 'basic';
        oauthSessions.delete(auth);
        refresh();
    })));
    const add = (key,label,type='text',placeholder='') => group.append(field(label,input(auth[key],label,value => {
        auth[key] = value;
        if (key === 'token') delete auth.expiresAt;
    },type,placeholder)));
    const panel = box('auth',group);
    const access = t('Токен доступа','Access Token');
    const help = box('line help',icon('shield'),t('Настройки OAuth и токены хранятся только в этой вкладке.','OAuth settings and tokens stay in this tab only.'));
    if (grant === 'manual') {
        add('token',access,'password');
        panel.append(help);
        return panel;
    }
    const session = oauthSessions.get(auth) || {};
    oauthSessions.set(auth,session);
    const redraw = () => { if (group.isConnected) refresh(); };
    const methods = { ...(credentials ? {} : {none:t('Публичный клиент','Public Client')}),
        basic:'HTTP Basic', body:t('В теле запроса','Request Body') };
    const method = Object.hasOwn(methods,auth.clientAuth) ? auth.clientAuth : credentials ? 'basic' : 'none';
    const client = t('Авторизация клиента','Client Authentication');
    group.append(field(client,select(methods,method,client,value => {
        auth.clientAuth = value;
        oauthSessions.delete(auth);
        refresh();
    })));
    add('clientId','Client ID');
    if (method !== 'none') add('clientSecret','Client Secret','password');
    if (code) add('authorizationUrl',t('URL авторизации','Authorization URL'),'url','https://');
    add('tokenUrl',t('URL токена','Token URL'),'url','https://');
    if (code) add('redirectUri','Redirect URI','url','http://127.0.0.1:8000/callback');
    add('scope',t('Область доступа','Scope'),'text','read write');
    const paste = input('',t('Итоговый URL из адресной строки','Final Redirect URL'),null,'password');
    const perform = async kind => {
        if (session.busy) return;
        if (kind === 'authorization_code' && !paste.value.trim()) return notify(paste.title);
        const request = {protocol:'oauth', grant:kind, clientId:auth.clientId, tokenUrl:auth.tokenUrl,
            clientAuth:method, scope:auth.scope, timeoutMs:state.settings.timeoutMs};
        if (kind !== 'authorize' && method !== 'none') request.clientSecret = auth.clientSecret;
        if (kind === 'authorize') request.authorizationUrl = auth.authorizationUrl;
        if (kind === 'refresh_token') request.refreshToken = auth.refreshToken;
        if (code) request.redirectUri = auth.redirectUri;
        if (kind === 'authorization_code') {
            request.flow = session.flow;
            request.redirectedUrl = paste.value.trim();
            paste.value = '';
        }
        session.busy = true;
        panel.querySelectorAll('input,button,select').forEach(n => n.disabled = true);
        const current = () => target.auth === auth && oauthSessions.get(auth) === session;
        try {
            const result = await auxiliary(request);
            if (!current()) return;
            if (kind === 'authorize') {
                session.url = result.authorizationUrl;
                session.flow = result.flow;
            } else {
                auth.token = result.accessToken;
                auth.refreshToken = result.refreshToken || (kind === 'refresh_token' ? request.refreshToken : '');
                auth.expiresAt = result.expiresIn == null ? null : Date.now() + result.expiresIn * 1000;
                notify(t('Токен получен','Access token received'));
            }
        } catch (error) {
            if (current()) notify(error.message);
        } finally {
            session.busy = false;
            if (kind === 'authorization_code') { delete session.url; delete session.flow; }
            const repaint = session.redraw || redraw;
            delete session.redraw;
            if (current()) repaint();
        }
    };
    if (code) {
        group.append(button(t('Создать ссылку','Generate URL'),() => perform('authorize'),'soft','key'));
        if (session.url) {
            const url = input(session.url,t('Ссылка для входа','Sign-in URL'));
            url.readOnly = true;
            panel.append(hint(t('Откройте ссылку в браузере. После входа вставьте итоговый URL в течение 10 минут.',
                'Open the link in your browser. After signing in, paste the final URL within 10 minutes.')),
                line(url,button(t('Скопировать','Copy URL'),() => post('copy',{body:url.value}),'soft','copy')),
                box('fields',field(paste.title,paste),button(t('Обменять код','Exchange Code'),() => perform('authorization_code'),'primary')));
        }
    } else if (credentials) {
        group.append(button(t('Получить токен','Get Token'),() => perform('client_credentials'),'primary'));
    }
    const tokens = box('fields',field(access,input(auth.token,access,value => {
        auth.token = value;
        delete auth.expiresAt;
    },'password')));
    if (grant === 'refresh_token' || auth.refreshToken) {
        const label = t('Токен обновления','Refresh Token');
        tokens.append(field(label,input(auth.refreshToken,label,v => auth.refreshToken = v,'password')),
            button(t('Обновить токен','Refresh Token'),() => perform('refresh_token'),'soft','refresh'));
    }
    panel.append(tokens);
    if (auth.expiresAt) panel.append(hint(t('Действует до ','Expires ') + new Date(auth.expiresAt).toLocaleString(locale)));
    panel.append(help);
    if (session.busy) {
        panel.querySelectorAll('input,button,select').forEach(n => n.disabled = true);
        session.redraw = redraw;
    }
    return panel;
}

function authPanel(target,shared = false) {
    if (!shared && noHttpAuth(target)) return button(t('Настройки протокола','Protocol Options'),() => {active.tab='options'; requestPane(active);},'bare','settings');
    const auth = target.auth;
    const types = {
        ...(shared && !Object.hasOwn(target,'parentId') ? {} : {inherit:t('Наследовать','Inherit from parent')}),
        none:t('Без авторизации','No auth'), bearer:'Bearer Token', key:'API Key', basic:'Basic Auth', oauth:'OAuth 2.0',
        ...(shared || supportsSigning(target) || auth.type === 'aws' || signedAuth(auth) ?
            {digest:'Digest Auth',jwt:'JWT Bearer',oauth1:'OAuth 1.0',hawk:'Hawk',edgegrid:'Akamai EdgeGrid',aws:'AWS Signature V4'} : {})
    };
    const update = () => {
        if (shared) saveState();
        else active.dirty = true;
    };
    const refresh = () => { update(); if (shared) render(); else requestPane(active); };
    const typeLabel = t('Тип авторизации','Auth type');
    const group = box('fields',field(typeLabel,select(types,auth.type,typeLabel,v => { target.auth = {type:v}; refresh(); })));
    if (auth.type === 'inherit') return box('auth',group,hint(shared ?
        t('Используется ближайшая родительская папка с авторизацией или коллекция.','Uses the nearest parent with an auth setting or the collection.') :
        types[actualAuth(target,collection(active.collectionId)).type] || t('Выберите другой тип авторизации для этого протокола.','Choose a different auth type for this protocol.')));
    if (auth.type === 'none') return group;
    if (auth.type === 'oauth') return oauthFields(target,group,refresh);
    if (auth.type === 'bearer') {
        const choices = { '':t('Только в сеансе','Session only') };
        for (const c of connections) choices[c.name] = c.name + ' · ' + c.origin;
        if (auth.connection && !Object.hasOwn(choices,auth.connection)) choices[auth.connection] = auth.connection + ' · ' + t('Нужен ключ','Missing key');
        const label = t('Подключение','Connection');
        group.append(field(label,select(choices,auth.connection || '',label,v => { auth.connection = v; delete auth.token; refresh(); })));
    }
    const add = (key,label,type='text') => group.append(field(label,input(auth[key],label,v => { auth[key] = v; update(); },type)));
    if (auth.type === 'aws') {
        add('region',t('Регион','Region'));
        add('service',t('Сервис','Service'));
        add('accessKey','Access Key ID','password');
        add('secretKey','Secret Access Key','password');
        add('sessionToken',t('Временный токен (необязательно)','Session Token (optional)'),'password');
        return box('auth',group,box('line help',icon('shield'),t('HTTP, GraphQL, SOAP и SSE без multipart. Ключи остаются в этой вкладке.',
            'HTTP, GraphQL, SOAP and SSE, excluding multipart. Keys stay in this tab.')));
    }
    if (auth.type === 'jwt' || (auth.type === 'key' && (shared || supportsSigning(target) || queryAuth(auth)))) {
        const label = t('Добавить в','Add to');
        group.append(field(label,select({header:t('Заголовок','Header'),query:t('Параметры URL','Query Params')},auth.placement || 'header',label,v => {
            auth.placement = v;
            delete auth.header;
            refresh();
        })));
    }
    if (signedAuth(auth)) return signedFields(auth,group,add,update,refresh);
    if (auth.type === 'basic') add('username',t('Пользователь','User'));
    if (auth.type === 'key') add('header',t('Имя заголовка','Header name'));
    if (!auth.connection) add('token', auth.type === 'basic' ? t('Пароль','Password') : t('Токен','Token'),'password');
    if (auth.type === 'bearer') group.append(button(t('Подключить','Connect'),() => connectionDialog(target),'soft','add'));
    return box('auth',group,box('line help',icon('shield'),auth.connection ?
        t('Ключ привязан к профилю и разрешённому HTTPS-адресу.','The key is restricted to this profile and the allowed HTTPS origin.') :
        t('Значение останется только в памяти этой вкладки.','The value stays in memory in this tab only.')));
}
function signedFields(auth,group,add,update,refresh) {
    const algorithm = items => {
        const label = t('Алгоритм','Algorithm');
        group.append(field(label,select(Object.fromEntries(items.map(k=>[k,k])),auth.algorithm || items[0],label,v => {
            auth.algorithm = v;
            if (auth.type === 'jwt') { delete auth.secretKey; delete auth.isBase64; }
            refresh();
        })));
    };
    const toggle = (key,label,initial) => group.append(field(label,check(auth[key] ?? initial,label,v => {auth[key]=v;update();},true)));
    const privateKey = () => {
        const label = t('Закрытый ключ PKCS#8','PKCS#8 Private Key');
        const key = input(auth.secretKey,label,v => {auth.secretKey=v;update();},'area');
        key.classList.add('sensitive');
        group.append(field(label,key));
    };
    if (queryAuth(auth)) {
        const label = t('Имя параметра','Parameter Name');
        group.append(field(label,input(auth.header,label,v => {auth.header=v;update();},'text',auth.type === 'key' ? 'api_key' : 'token')));
    }
    switch (auth.type) {
    case 'key':
        add('token',t('Значение','Value'),'password');
        break;
    case 'digest':
        add('username',t('Пользователь','User'));
        add('token',t('Пароль','Password'),'password');
        break;
    case 'jwt': {
        algorithm(['HS256','HS384','HS512','RS256','RS384','RS512','PS256','PS384','PS512','ES256','ES384']);
        if ((auth.algorithm || 'HS256').startsWith('HS')) {
            add('secretKey',t('Общий секрет','Shared Secret'),'password');
            toggle('isBase64',t('Секрет в Base64','Base64 Secret'),false);
        } else privateKey();
        add('jwtHeader',t('Заголовок JWT · JSON','JWT Header · JSON'),'area');
        add('payload',t('Данные JWT · JSON','JWT Payload · JSON'),'area');
        if (!queryAuth(auth)) add('prefix',t('Префикс (Bearer)','Prefix (Bearer)'));
        break;
    }
    case 'oauth1':
        algorithm(['HMAC-SHA1','HMAC-SHA256','HMAC-SHA512','RSA-SHA256','RSA-SHA384','RSA-SHA512']);
        add('consumerKey','Consumer Key');
        add('token','Access Token','password');
        if (auth.algorithm?.startsWith('RSA-')) privateKey();
        else {
            add('consumerSecret','Consumer Secret','password');
            add('tokenSecret','Token Secret','password');
        }
        add('realm','Realm');
        toggle('includeVersion',t('Указать версию OAuth','Include OAuth Version'),true);
        break;
    case 'hawk':
        algorithm(['sha256','sha1']);
        add('id','Hawk ID');
        add('secretKey','Hawk Key','password');
        add('ext',t('Расширение (ext)','Extension (ext)'));
        toggle('includeHash',t('Хеш тела запроса','Payload Hash'),true);
        break;
    case 'edgegrid':
        add('clientToken','Client Token','password');
        add('clientSecret','Client Secret','password');
        add('token','Access Token','password');
        add('headersToSign',t('Заголовки через запятую','Headers to Sign (comma separated)'));
        add('maxBody',t('Лимит тела POST в байтах (131072)','POST Byte Limit (131072)'),'number');
        break;
    }
    const panel = box('auth',group,box('line help',icon('shield'),t(
        'Ключи остаются в памяти. Используйте HTTPS или локальный HTTP. Перенаправления отключены.',
        'Keys stay in memory. Use HTTPS or loopback HTTP. Redirects are off.')));
    if (queryAuth(auth)) panel.append(hint(t('Сервер может записать секрет в журнал URL.','A server may log the secret in the URL.')));
    return panel;
}
function connectionDialog(target) {
    let origin = '';
    try { origin = new URL(resolve(target.url,currentEnv())).origin; } catch {}
    const name = input(target.auth.connection,t('Имя подключения','Connection name'));
    const host = input(origin,t('Разрешённый адрес','Allowed origin'));
    const token = input('', t('Токен','Token'),null,'password');
    for (const n of [name,host,token]) n.required = true;
    modal(t('Подключить ключ','Connect a Secret'),[box('line mint',icon('shield'), 'macOS Keychain · ' + profile),
        field(name.title,name),field(host.title,host),field(token.title,token),
        hint(t('Токен можно использовать только по этому адресу. В экспорт попадёт имя подключения.','Restricted to this origin. Exports include only the connection name.'))],
        t('Подключить','Connect'),() => {
            const url = new URL(host.value);
            if (url.protocol !== 'https:' || url.username || url.password || url.search || url.hash || url.pathname !== '/') throw new Error(t('Укажите HTTPS-адрес без пути.','Enter an HTTPS origin without a path.'));
            post('connect',{name:name.value,origin:url.origin,token:token.value});
            token.value = '';
            target.auth = {type:'bearer',connection:name.value};
            if (target.requests || Object.hasOwn(target,'parentId')) saveState();
            render();
        });
}
function environmentDialog(source) {
    const name = input(source?.name,t('Название','Name'));
    name.required = true;
    modal(t('Новое окружение','New Environment'),field(name.title,name),t('Создать','Create'), () => {
        const env = { id: uid(), name: name.value.trim(), variables: clone(source?.variables || []) };
        state.environments.push(env);
        state.environment = env.id;
        saveState();
        navigate('environments');
    });
}
function environments() {
    const env = currentEnv();
    const rows = box('variables');
    const preview = box('pane example');
    const update = () => {
        const url = active ? address(active.r) : '{{base_url}}';
        let resolved;
        try { resolved = resolve(url,env,true); } catch { resolved = url; }
        preview.replaceChildren(line(icon('eye'),heading(t('Подстановка в запросе','Resolved request'))),span('path',url), line(icon('arrow-right'),span('path',resolved)));
    };
    const typeNames = {string:t('Строка','String'),url:'URL',number:t('Число','Number'),secret:t('Секрет','Secret')};
    for (const variable of env.variables) {
        const key = input(variable.key,t('Имя','Name'),v => { variable.key = v; update(); });
        const value = input(variable.value,t('Значение','Value'),v => { variable.value = v; update(); },variable.type === 'secret' ? 'password' : 'text');
        const type = select(typeNames,variable.type,t('Тип','Type'),v => { variable.type = v; saveState(); render(); });
        key.onchange = value.onchange = ()=>{runtimeScopes.delete('e:'+env.id);saveState();};
        rows.append(box('variable', check(enabled(variable),t('Включить переменную','Enable variable'),on=>{variable.on=on;value.onchange();update();}),key,value,type,trash(() => { env.variables.splice(env.variables.indexOf(variable),1); value.onchange(); render(); })));
    }
    update();
    const remove = () => confirmRemoval(t('Удалить окружение?','Remove Environment?'), env.name, () => {
        state.environments.splice(state.environments.indexOf(env),1);
        state.environment = currentEnv().id;
        saveState();
        render();
    });
    return box('page',title('symbol-variable',t('Окружения','Environments'),profile,button(t('Новое окружение','New Environment'), () => environmentDialog(),'soft','add')),
        tabs(state.environments.map(e => [e.id,e.name]),env.id,key => { state.environment = key; saveState(); render(); }),
        box('line folder-title',heading(t('Переменные','Variables')),badge(t('Используется','Active'),true), space(),
            tool('export',t('Экспорт окружения','Export Environment'), () => exportEnvironment(env)),
            tool('copy',t('Дублировать','Duplicate'), () => environmentDialog(env)), state.environments.length > 1 && trash(remove)),
        box('variable labels',span('',''),span('',t('Имя','Name')),span('',t('Значение','Value')),span('',t('Тип','Type'))), rows,
        button(t('Добавить переменную','Add Variable'), () => {
            env.variables.push({key:'',value:'',type:'string'}); render();
            main.querySelector('.variables .variable:last-child input.box')?.focus();
        },'bare mint add','add'), preview,heading(t('Глобальные переменные','Global Variables')),variableEditor(null), hint(t('Секреты доступны только в сеансе. Для привязки токена к серверу используйте вкладку «Авторизация».','Secrets are session-only. Use Auth to bind a bearer token to its server.')));
}
let mock = {};
const mockLabel = () => t('Сервер примеров','Mock Server');
function resetMock() {
    if (mock.id) post('cancel',{id:mock.id});
    mock = {id:null, url:'', log:[]};
}
function mockEvent(m) {
    if (m.kind === 'connected') mock.url = m.url;
    else if (m.kind === 'message') {
        mock.log.unshift({time:new Date().toLocaleTimeString(), body:m.body});
        mock.log.length = Math.min(50,mock.log.length);
        if (page === 'mock') {
            const feed = main.querySelector('.mock-feed');
            if (feed) feed.replaceChildren(...mockRows());
        }
        return;
    } else {
        mock.id = null;
        mock.url = '';
        if (m.kind === 'error') notify(m.body);
    }
    if (page === 'mock') render();
}
function mockRows() {
    return mock.log.map(row=>box('line setting',span('muted',row.time),el('code','',row.body)));
}
function exampleDialog(index,doc) {
    if (mock.id) return notify(t('Сначала остановите сервер примеров','Stop the mock server first'));
    const e = state.examples[index] || {};
    const response = doc?.result;
    let route = '/health';
    if (doc) {
        try { const source = postmanAddress(doc.example?.originalRequest?.url) || address(doc.r);
            const url = new URL(safeUrl(source.replace(/^\{\{[\w.-]+\}\}/,'http://127.0.0.1')));
            route = url.pathname.replace(/%7B%7B([\w.-]+)%7D%7D/gi,':$1') + url.search; } catch { route = '/'; }
    }
    const name = input(e.name ?? (doc ? nameOf(doc.r) : 'Health'),t('Название','Name'));
    const verb = select(Object.fromEntries(commands.map(m=>[m,m])),e.method ?? doc?.r.method ?? 'GET',t('Метод','Method'));
    const path = input(e.path ?? route,t('Путь','Path'));
    const status = input(e.status ?? response?.status ?? 200,t('Статус','Status'),null,'number');
    const delay = input(e.delayMs ?? 0,t('Задержка, мс','Delay, ms'),null,'number');
    const matches = el('details','',el('summary','',t('Правила выбора ответа','Response Matching')));
    const id = input(e.id || doc?.example?.id || uid(),t('ID ответа','Response ID'));
    id.maxLength = 128;
    const headers = input(e.matchHeaders ? JSON.stringify(e.matchHeaders,null,2) : '',t('Заголовки запроса','Request Headers'),null,'area','{"X-Mode":"demo"}');
    const expected = input(e.matchBody ?? '',t('Тело запроса','Request Body'),null,'area');
    const compare = check(e.matchBody != null,t('Сопоставить тело запроса','Match Request Body'),on=>{expected.hidden=!on;});
    expected.hidden = !compare.checked;
    matches.append(field(id.title,id),field(t('Обязательные заголовки запроса в JSON','Required request headers as JSON'),headers),
        el('label','line',compare,compare.title),expected,hint(t('Используйте /items/:id для переменной части пути. У JSON порядок полей не важен.',
        'Use /items/:id for a path parameter. JSON object key order does not affect matching.')));
    const type = input(e.headers?.['Content-Type'] ?? response?.headers?.['content-type'] ?? 'application/json','Content-Type');
    const body = input(e.body ?? response?.body ?? '{"ok":true}',t('Тело ответа','Response Body'),null,'area');
    body.classList.add('script-code');
    status.min = 200; status.max = 599; delay.min = 0; delay.max = 30000;
    name.maxLength = 128; path.maxLength = 4096;
    modal(t('Пример ответа','Response Example'), [
        field(t('Название','Name'),name),line(verb,path),
        line(field(t('Статус','Status'),status),field(t('Задержка, мс','Delay, ms'),delay),field('Content-Type',type)),
        field(t('Тело ответа','Response Body'),body),matches,
        hint(t('Ответ сохранится в профиле. Удалите личные данные и секреты. Пока сервер запущен, примеры доступны локальным приложениям.',
            'Saved to this profile. Remove private data and secrets. Local apps can read the examples while the server is running.'))
    ],saveLabel(),()=>{
        const entry = {name:name.value.trim(),method:verb.value,path:path.value.trim(),status:Number(status.value),
            delayMs:Number(delay.value),headers:{'Content-Type':type.value.trim()},body:body.value,id:id.value.trim()};
        if (!/^[\x21-\x7e]{1,128}$/.test(entry.id) || state.examples.some((x,i)=>i!==index && x.id===entry.id))
            throw Error(t('Укажите уникальный ID латиницей без пробелов','Enter a unique ASCII ID without spaces'));
        if (compare.checked) entry.matchBody = expected.value;
        if (headers.value.trim()) {
            try {
                const pairs = JSON.parse(headers.value);
                const names = new Set();
                if (!pairs || Array.isArray(pairs) || typeof pairs !== 'object' || Object.keys(pairs).length > 16) throw Error();
                for (const [k,v] of Object.entries(pairs)) {
                    const key = k.toLowerCase();
                    if (names.has(key) || !/^[a-z0-9_-]+$/i.test(k) || key.startsWith('x-mock-') || protectedName.test(k)
                        || typeof v !== 'string' || protectedText.test(v) || size(v)>1024 || /[\x00-\x1f\x7f]/.test(v)) throw Error();
                    names.add(key);
                }
                entry.matchHeaders = pairs;
            } catch { throw Error(t('Укажите до 16 заголовков без секретов в виде объекта JSON.','Use a JSON object with up to 16 non-sensitive headers.')); }
        }
        if (size(entry.body)>256*1024 || size(entry.matchBody || '')>256*1024) throw Error(t('Лимит тела — 256 КиБ.','Bodies are limited to 256 KiB.'));
        if (!entry.name || !/^\/(?!\/)[^\s#\\]*$/.test(entry.path) || !entry.method || !type.value.trim() || !status.value ||
            ([204,205,304].includes(entry.status) && entry.body)) throw Error(t('Проверьте название, путь и ответ','Check the name, path and response'));
        if (state.examples.some((x,i)=>i!==index && x.name===entry.name)) throw Error(t('Выберите другое название','Choose a different name'));
        if (protectedText.test(Object.values(entry).join(' ') + ' ' + type.value)) throw Error(t('Удалите секреты из примера','Remove secrets from the example'));
        const before = state.examples;
        if (index < 0 && before.length >= 64) throw Error(t('Максимум 64 примера','Up to 64 examples'));
        state.examples = before.slice();
        state.examples[index < 0 ? before.length : index] = entry;
        if (!saveState()) {
            state.examples = before;
            throw Error(t('В профиле недостаточно места','Not enough space in profile'));
        }
        navigate('mock');
    },'wide');
}
function mockPage() {
    const toggle = button(mock.id ? t('Остановить','Stop') : t('Запустить','Start'),()=>{
        if (mock.id) post(mock.url?'finish':'cancel',{id:mock.id});
        else {
            const id = uid();
            mock = {id,url:'',log:[]};
            post('run',{id,request:{protocol:'mock',method:'GET',url:'http://127.0.0.1:0',headers:{},body:'',
                timeoutMs:300000,options:{examples:state.examples}}});
            render();
        }
    },mock.id?'soft red':'primary',mock.id?'debug-stop':'play');
    toggle.disabled = !mock.id && !state.examples.length;
    return box('page settings mock',title(protocolGlyph('mock'),mockLabel(),
        t('Только на этом компьютере · до 5 минут. Заголовок x-mock-response-name выбирает пример для одинаковых маршрутов.',
        'Localhost only · up to 5 minutes. Use x-mock-response-name to choose between examples on the same route.'),
        !mock.id && button(t('Новый пример','New Example'),()=>exampleDialog(-1),'soft','add'),toggle),
        mock.url && line(el('code','mint',mock.url),tool('copy',t('Скопировать адрес','Copy URL'),()=>post('copy',{body:mock.url}))),
        heading(t('Примеры','Examples')),state.examples.map((e,i)=>box('line setting',
            span('method '+e.method,e.method),box('grow',el('b','',e.name),hint(e.path)),span('muted',ms(e.delayMs)),badge(String(e.status),e.status<400),
            mock.url && button(t('Открыть','Open'),()=>{
                const r=request(); r.method=e.method; setAddress(r,mock.url+e.path.replace(/\/:([\w.-]+)(?=\/|\?|$)/g,'/1'));
                r.headers=[e.id ? pair('x-mock-response-id',e.id) : pair('x-mock-response-name',e.name),
                    ...Object.entries(e.matchHeaders || {}).map(([k,v])=>pair(k,v))];
                r.body=e.matchBody || ''; openRequest(r);
            },'soft'),
            !mock.id && button(t('Изменить','Edit'),()=>exampleDialog(i),'soft'),
            !mock.id && trash(()=>confirmRemoval(mockLabel(),e.name,()=>{state.examples.splice(i,1);saveState();render();})))),
        heading(t('Журнал запросов','Request Log')),box('mock-feed',mockRows()));
}

function settings() {
    const prefs = state.settings;
    const setting = (label,subtitle,control) => box('line setting',box('grow',el('b','',label),hint(subtitle)),control);
    const toggle = (key,label) => check(prefs[key],label,v => { prefs[key] = v; saveState(); },true);
    const timeout = input(prefs.timeoutMs,'Timeout',null,'number');
    timeout.min = '1';
    timeout.max = '300000';
    timeout.onchange = () => {
        prefs.timeoutMs = Math.min(300000,Math.max(1,Number(timeout.value)));
        timeout.value = prefs.timeoutMs;
        saveState();
    };
    return box('page settings',title('settings',t('Настройки Voyager','Voyager Settings'),profile,
        button(t('Сбросить','Reset'), () => { state.settings = {...defaults}; saveState(); render(); },'soft','refresh')),
        heading(t('Запросы','Requests')),
        setting(t('Время ожидания, мс','Timeout, ms'),t('Прервать запрос без ответа.','Cancel if the service takes too long.'), timeout),
        setting(t('Переходить по перенаправлениям','Follow redirects'),t('Только в пределах исходного сервера.','Same origin only.'),toggle('followRedirects','Redirect')),
        setting(t('Cookie сеанса','Session Cookies'),t('Сохранять и отправлять cookie для HTTP-запросов.','Store and send cookies for HTTP requests.'),
            line(button(t('Управление Cookie','Manage Cookies'),orbitCookieManager,'soft'),toggle('useCookies',t('Использовать cookie','Use Cookies')))),
        setting(t('Проверять сертификаты TLS','Verify TLS certificates'),t('Обязательная проверка.','Always enabled.'),badge(t('Включено','Enabled'),true)),
        heading(t('Профиль и данные','Profile and Data')),
        setting(t('Хранить историю','Keep history'),t('До 100 записей в профиле.','Up to 100 entries per profile.'),
            select({0:t('Нет','Off'),1:t('Сутки','1 day'),7:t('7 дней','7 days'),30:t('30 дней','30 days')},prefs.historyDays,'History',v => { prefs.historyDays = +v; saveState(); })),
        setting(t('Записывать тела ответов','Save response bodies'),t('До 8 КиБ на ответ. Ответы могут содержать личные данные.','Up to 8 KiB per response. Responses may contain personal data.'),toggle('recordBodies','Response')),
        setting(t('Подключения','Connections'),t('Связка ключей macOS','macOS Keychain'),button(t('Подключить','Connect'), () => connectionDialog({auth:{}}),'soft','key')),
        connections.map(c => setting(c.name,c.origin,trash(() => confirmRemoval(t('Отключить ключ?','Disconnect Key?'),c.name,() => post('disconnect',{name:c.name}))))));
}
function testEditor(d) {
    const targets = {status:t('Статус','Status'),elapsedMs:t('Время ответа, мс','Response time, ms'), json:'JSONPath',header:t('Заголовок','Header'),body:t('Тело','Body')};
    const ops = {eq:t('равно','equals'),ne:t('не равно','not equal'),lt:t('меньше','less than'),gt:t('больше','greater than'),has:t('содержит','contains')};
    const tests = d.r.tests;
    const refresh = () => { d.dirty = true; requestPane(d); };
    return box('tests',tests.map(test => box('line test',
        check(enabled(test), t('Включить','Enable'), on => { test.on = on; }),
        select(targets,test.target,t('Что проверить','Target'),v => { test.target = v; refresh(); }),
        ['json','header'].includes(test.target) && input(test.path,t('Путь','Path'),v => { test.path = v; }, 'text', test.target === 'json' ? '$.id' : 'Content-Type'),
        select(ops,test.op,t('Условие','Condition'),v => { test.op = v; }),
        input(test.expected,t('Значение','Expected value'),v => { test.expected = v; }),
        trash(() => { tests.splice(tests.indexOf(test),1); refresh(); }))),
        button(t('Добавить проверку','Add Check'),() => { tests.push({target:'status',op:'eq',expected:'200',on:true}); refresh(); },'bare add','add'));
}
function checks(tests,result) {
    return tests.filter(enabled).map(test => {
        const {target,op,path,expected} = test;
        let actual = result[target];
        if (target === 'header') actual = Object.entries(result.headers || {}).find(([k]) => k.toLowerCase() === path?.toLowerCase())?.[1];
        if (target === 'json') {
            try {
                actual = JSON.parse(result.body);
                for (const key of path.replace(/^\$\.?/,'').replace(/\[(\d+)\]/g,'.$1').split('.').filter(Boolean))
                    actual = actual != null && Object.hasOwn(actual,key) ? actual[key] : undefined;
            } catch { actual = undefined; }
        }
        const value = typeof actual === 'object' ? JSON.stringify(actual) : String(actual);
        const ok = actual !== undefined && ({eq:value === expected,ne:value !== expected,lt:+actual < +expected,gt:+actual > +expected,has:value.includes(expected)})[op];
        return {ok,actual:value,assertion:[path || target,({eq:'=',ne:'≠',lt:'<',gt:'>',has:'∋'})[op],expected].join(' ')};
    });
}

// Script changes live in this tab only. Saved values stay under explicit user control.
const runtimeScopes = new Map(), approvals = new Map();
const variableMap = rows => Object.fromEntries(list(rows).filter(named).map(row=>[row.key,row.value]));
function scopesFor(env,c,d) {
    const read = (key,rows) => runtimeScopes.get(key) || variableMap(rows);
    return {
        globals:read('globals',state.globals),
        collectionVariables:read('c:'+c?.id,c?.variables),
        environment:read('e:'+env.id,env.variables),
        iterationData:d.iterationData || {}, variables:{}
    };
}
function expandedEnv(scopes) {
    const all = Object.assign(Object.create(null),scopes.globals,scopes.collectionVariables,scopes.environment,scopes.iterationData,scopes.variables);
    return {expanded:true, variables:Object.entries(all).map(([key,v])=>({key,value:typeof v === 'string'? v:JSON.stringify(v)}))};
}
// Bind consent to both scripts and their owner. An import or source edit cannot
// silently acquire permission from another request with the same display name.
function hasScripts(owner) {
    return !!(text(owner?.preScript).trim() || text(owner?.postScript).trim());
}
function approved(owner) {
    return hasScripts(owner) && approvals.get(owner.id) === JSON.stringify([owner.preScript,owner.postScript]);
}
function scriptEditor(owner, shared=false) {
    const node = box('script-editor');
    let which = owner.preScript || !owner.postScript ? 'preScript' : 'postScript';
    const enable = button('',()=>{
        if (approved(owner)) {
            approvals.delete(owner.id);
            refresh();
            return;
        }
        modal(t('Разрешить скрипты?','Allow Scripts?'),[
            hint(t('Проверьте код обеих вкладок. Скрипты читают переменные и ответ, могут менять параметры запроса. Разрешение действует до правки кода или закрытия Voyager.',
                'Review both scripts. They can read variables and responses and change request data. Access ends when the code changes or Voyager closes.')),
            ...['preScript','postScript'].filter(key=>owner[key]).map(key=>el('pre','sample',owner[key]))
        ],t('Разрешить в этой сессии','Allow for This Session'),()=>{
            approvals.set(owner.id,JSON.stringify([owner.preScript,owner.postScript]));
            refresh();
        });
    });
    const refresh = () => {
        enable.disabled = !hasScripts(owner);
        enable.textContent = approved(owner)? t('Выключить','Disable') : t('Включить','Enable');
        info.textContent = approved(owner)? t('Включены до закрытия Voyager','Enabled for this session') : t('Скрипты выключены','Scripts disabled');
    };
    const info = span('muted','');
    const paint = () => {
        const labels = [['preScript',t('Перед запросом','Pre-request')],['postScript',t('После ответа','Post-response')]];
        const code = input(text(owner[which]),labels.find(it=>it[0]===which)[1],v=>{
            owner[which] = v;
            approvals.delete(owner.id);
            refresh();
        },'area',which==='preScript' ? 'pm.variables.set("id", "42");' : 'pm.test("OK", () => pm.response.to.have.status(200));');
        code.classList.add('script-code');
        code.maxLength = 65536;
        if (shared) code.onchange = saveState;
        node.replaceChildren(box('line wrap',tabs(labels,which,k=>{ which=k; paint(); }),space(),info,enable),code,
            hint(t('JavaScript · pm.test, pm.expect, pm.environment, console.log. Не вставляйте секреты в код.','JavaScript · pm.test, pm.expect, pm.environment, console.log. Keep credentials out of scripts.')));
        refresh();
    };
    paint();
    return node;
}
function variableEditor(c) {
    const rows = c ? (c.variables ||= []) : state.globals;
    const key = c ? 'c:'+c.id : 'globals';
    const reset = () => { runtimeScopes.delete(key); saveState(); };
    const typeNames = {string:t('Строка','String'),secret:t('Секрет','Secret')};
    const redraw = () => { reset(); render(); };
    return box('variables',
        rows.map(item=>{
            const name = input(item.key,t('Имя','Name'),v=>item.key=v);
            const value = input(item.value,t('Значение','Value'),v=>item.value=v,item.type==='secret'?'password':'text');
            name.onchange = value.onchange = reset;
            return box('variable',check(enabled(item),t('Включить переменную','Enable variable'),on=>{item.on=on;reset();}),name,value,select(typeNames,item.type||'string',t('Тип','Type'),v=>{item.type=v;redraw();}),
                trash(()=>{rows.splice(rows.indexOf(item),1);redraw();}));
        }),
        button(t('Добавить переменную','Add Variable'),()=>{rows.push({key:'',value:'',type:'string'});redraw();},'bare add','add'));
}
function scriptInput(r) {
    return {protocol:r.protocol,name:r.name,id:r.sourceId || r.id,method:r.method,url:address(r),body:r.body,
        headers:Object.fromEntries(r.headers.filter(named).map(row=>[row.key,row.value]))};
}
async function scriptPhase(session,phase,response) {
    const {d,r,c,env,scopes} = session;
    const field = phase==='test'?'postScript':'preScript';
    for (const owner of session.scripts) {
        if (!owner[field]) continue;
        if (d.pending !== session.id || session.cancelled) throw new Error(t('Запрос отменён','Cancelled'));
        const request = scriptInput(r);
        if (phase==='test') {
            request.url = session.sent.url;
            request.method = session.sent.method;
            request.body = session.sent.body;
            request.headers = Object.fromEntries(Object.entries(session.sent.headers || {}).filter(([name,value]) =>
                name.toLowerCase() !== session.keyHeader && !protectedName.test(name) && !protectedText.test(value)));
        }
        const data = await auxiliary({protocol:'script',script:owner[field],phase,request,response,...scopes,
            scriptOwnerName:owner.name || nameOf(r),environmentName:env?.name,environmentId:env?.id,collectionName:c?.name,collectionId:c?.id,folderPath:r.folder,
            iteration:d.iteration,iterationCount:d.iterationCount,requestName:nameOf(r)});
        if (session.cancelled || d.pending !== session.id) throw new Error(t('Запрос отменён','Cancelled'));
        for (const [k,target] of [['environment','e:'+env.id],['collectionVariables','c:'+c?.id],['globals','globals'],['variables',null]]) {
            if (target && JSON.stringify(scopes[k]) !== JSON.stringify(data[k])) runtimeScopes.set(target,data[k]);
            scopes[k]=data[k];
        }
        session.tests.push(...data.tests.map(item=>({ok:item.ok,assertion:item.name,actual:item.skipped?t('Пропущено','Skipped'):item.error || ''})));
        session.logs.push(...data.logs);
        if (phase==='test' && Object.hasOwn(data,'visualizer')) session.visualizer = data.visualizer;
        if (session.done && Object.hasOwn(data,'nextRequest')) session.nextRequest = data.nextRequest;
        if (data.skipRequest) { session.skipped = true; return; }
        if (phase==='prerequest') {
            const next = data.request;
            if (next.url !== request.url) setAddress(r,next.url);
            r.method = next.method;
            r.body = next.body;
            r.headers = Object.entries(next.headers).map(([k,v])=>pair(k,v));
        }
    }
}
function stopRequest(id) {
    const session = sessions.get(id);
    if (session) session.cancelled = true;
    post('cancel',{id});
}
// Keep generated fixture formats aligned with crates/scripts/src/sandbox.js.
function sampleVariable(key) {
    if (!key.startsWith('$')) return undefined;
    const random = () => crypto.getRandomValues(new Uint32Array(1))[0] / 4294967296;
    const int = limit => Math.floor(random() * limit);
    const pick = list => list[int(list.length)];
    const first = () => pick(['Alex','Sam','Noa','Luca','Emilia','Sasha','Maya','Kai']);
    const last = () => pick(['Hall','Vega','Lopez','Snow','Bell','Chen','Martin','Ito']);
    const user = () => (first() + '.' + last() + int(1000)).toLowerCase();
    const word = () => pick(['lorem','ipsum','dolor','sit','amet','porta','nulla','neque','erat','mauris']);
    const words = count => Array.from({length:count},word).join(' ');
    const hex = size => int(16 ** size).toString(16).padStart(size,'0');
    const domain = () => word() + int(10000) + '.example.test';
    switch (key) {
        case '$randomBoolean': return int(2) === 1;
        case '$randomAlphaNumeric': return pick('abcdefghijklmnopqrstuvwxyz0123456789');
        case '$randomHexColor': return '#' + hex(6);
        case '$randomColor': return pick(['red','orange','green','blue','teal','black','silver','purple']);
        case '$randomAbbreviation': return pick(['API','CSV','JSON','TCP','SQL','IP','TLS','MAC']);
        case '$randomIP': return '192.0.2.' + (1 + int(254));
        case '$randomIPV6': return '2001:db8:' + Array.from({length:6},() => hex(4)).join(':');
        case '$randomMACAddress': return '02:' + Array.from({length:5},() => hex(2)).join(':');
        case '$randomLocale': return pick(['en','fr','es','it','ru','pt','de','ja']);
        case '$randomFirstName': return first();
        case '$randomLastName': return last();
        case '$randomFullName': return first() + ' ' + last();
        case '$randomPhoneNumber': return '202-555-01' + String(int(100)).padStart(2,'0');
        case '$randomUserName': return user();
        case '$randomEmail': case '$randomExampleEmail': return user() + '@example.test';
        case '$randomDomainName': return domain();
        case '$randomDomainWord': return word() + int(10000);
        case '$randomDomainSuffix': return 'test';
        case '$randomUrl': return 'https://' + domain();
        case '$randomProtocol': return pick(['http','https']);
        case '$randomLoremWord': case '$randomWord': return word();
        case '$randomLoremWords': case '$randomWords': return words(3);
        case '$randomLoremSentence': return words(6 + int(5)).replace(/^./, c => c.toUpperCase()) + '.';
        case '$randomLoremParagraph': return Array.from({length:3}, () => sampleVariable('$randomLoremSentence')).join(' ');
        case '$randomLoremSlug': return words(3).replace(/ /g,'-');
        case '$randomLatitude': return (random() * 180 - 90).toFixed(4);
        case '$randomLongitude': return (random() * 360 - 180).toFixed(4);
        case '$randomDatePast': return new Date(Date.now() - 1 - int(31536000000)).toISOString();
        case '$randomDateFuture': return new Date(Date.now() + 1 + int(31536000000)).toISOString();
        case '$randomDateRecent': return new Date(Date.now() - int(86400000)).toISOString();
    }
}
function resolve(value, env, preview = false) {
    return text(value).replace(/\{\{\s*((?:%24)?[\w.$-]+)\s*\}\}/g, (original,token) => {
        // URLSearchParams percent-encodes '$' in query values. Decode only the
        // dynamic name prefix between braces, leaving all other data intact.
        const encoded = token.startsWith('%24');
        const name = encoded ? '$' + token.slice(3) : token;
        if (name === '$timestamp') return Math.floor(Date.now()/1000);
        if (name === '$isoTimestamp') return new Date().toISOString();
        if (name === '$randomInt') return crypto.getRandomValues(new Uint32Array(1))[0] % 1001;
        if (name === '$guid' || name === '$randomUUID') {
            const b=crypto.getRandomValues(new Uint8Array(16));
            b[6]=(b[6] & 15)|64;
            b[8]=(b[8] & 63)|128;
            return Array.from(b,(v,i)=>([4,6,8,10].includes(i)?'-':'')+v.toString(16).padStart(2,'0')).join('');
        }
        const variable = env.variables.find(v => named(v) && v.key === name);
        if (encoded || (!variable && name.startsWith('$'))) {
            const generated = sampleVariable(name);
            if (encoded && generated === undefined) return original;
            if (!variable && generated !== undefined) return encoded ? encodeURIComponent(generated) : generated;
        }
        if (!variable || variable.value === '') throw new Error(t('Не задана переменная ','Missing variable ') + name);
        if (preview && (variable.type === 'secret' || protectedName.test(variable.key))) return '••••••••';
        return encoded ? encodeURIComponent(variable.value) : variable.value;
    });
}
function prepare(r,c,env) {
    if (!env.expanded) env = expandedEnv(scopesFor(env,c,{}));
    const apply = value => resolve(value,env);
    const url = apply(pathAddress(r,apply));
    if (!url) throw new Error(t('Введите URL','Enter a URL'));
    const headers = noHttpAuth(r) ? {} : Object.fromEntries(r.headers.filter(named).map(row => [row.key,apply(row.value)]));
    const options = { bodyType:r.bodyType, followRedirects:state.settings.followRedirects };
    for (const [k,v] of Object.entries(r.options)) {
        if (v == null || v === '') continue;
        if (r.protocol === 'mqtt' && mqtt5Only(k) && r.options.mqttVersion !== '5') continue;
        if (!fields[r.protocol].includes(k) && !(r.protocol === 'data' && k === 'fileData' && url.startsWith('file:'))) continue;
        const value = typeof v === 'string' && !['fileData','asyncApi','asyncMessage'].includes(k) ? apply(v) : v;
        options[k] = jsonOptions.includes(k) ? JSON.parse(value) : numeric.includes(k) ? Number(value) : value;
    }
    const auth = actualAuth(r,c);
    const compiled = { protocol:r.protocol, url, method:r.method, headers, body:'', options, timeoutMs:r.timeoutMs || state.settings.timeoutMs };
    if (fields[r.protocol].includes('useCookies')) {
        options.useCookies = !auth.connection && !options.unixSocket && auth.type !== 'aws' && !signedAuth(auth) &&
            (options.useCookies ?? state.settings.useCookies ?? true);
    }
    if (r.protocol === 'mcp' && options.transport === 'stdio' && !/^[a-z0-9._-]+$/i.test(url)) throw new Error(mcpHelp(r));
    if (r.protocol === 'webhook' && options.hmacSecret) options.requireSignature = true;
    if (auth.connection) {
        const key = connections.find(item => item.name === auth.connection);
        if (!key || key.origin !== new URL(url).origin) throw new Error(t('Для этого адреса нужен ключ профиля.','A profile key is required for this origin.'));
        compiled.connection = key.name;
        options.followRedirects = false;
    } else if (auth.type === 'aws') {
        if (!supportsSigning(r) || !auth.accessKey || !auth.secretKey || !auth.region || !auth.service)
            throw new Error(t('Укажите параметры AWS Signature V4 для HTTP, GraphQL, SOAP или SSE.','Complete the AWS Signature V4 settings for HTTP, GraphQL, SOAP or SSE.'));
        options.followRedirects = false;
        compiled.aws = Object.fromEntries(['accessKey','secretKey','sessionToken','region','service'].map(k=>[k,auth[k] || '']));
    } else if (signedAuth(auth)) {
        if (!supportsSigning(r)) throw new Error(t('Этот тип авторизации доступен для HTTP, GraphQL, SOAP и SSE.','This auth type requires HTTP, GraphQL, SOAP or SSE.'));
        options.followRedirects = false;
        const keys = {
            key:['token'],
            jwt:['algorithm','secretKey','isBase64','payload','jwtHeader','prefix'],
            digest:['username','token'],
            oauth1:['consumerKey','token','realm','algorithm','includeVersion',...(auth.algorithm?.startsWith('RSA-') ? ['secretKey'] : ['consumerSecret','tokenSecret'])],
            edgegrid:['clientToken','clientSecret','token','headersToSign','maxBody'],
            hawk:['id','secretKey','algorithm','ext','includeHash']
        };
        compiled.signAuth = {type:auth.type};
        for (const k of keys[auth.type]) {
            if (typeof auth[k] === 'string') compiled.signAuth[k] = apply(auth[k]);
            else if (typeof auth[k] === 'boolean') compiled.signAuth[k] = auth[k];
        }
        if (queryAuth(auth)) Object.assign(compiled.signAuth,{placement:'query',header:auth.header || (auth.type === 'key' ? 'api_key' : 'token')});
    } else if (auth.type !== 'none') {
        if (auth.type === 'oauth') {
            options.followRedirects = false;
            if (auth.expiresAt && Date.now() >= auth.expiresAt) throw new Error(t('Обновите токен OAuth.','Refresh the OAuth token.'));
        }
        if (!auth.token) throw new Error(t('Введите ключ на вкладке «Авторизация».','Enter credentials in Auth.'));
        if (auth.type === 'basic' && r.protocol === 'data' && !/^https?:/.test(url)) {
            options.username = auth.username;
            options.password = auth.token;
        } else if (auth.type === 'basic') headers.Authorization = 'Basic ' + btoa(Array.from(utf8.encode((auth.username || '') + ':' + auth.token),n => String.fromCharCode(n)).join(''));
        else if (auth.type === 'key') headers[auth.header || 'X-API-Key'] = auth.token;
        else headers.Authorization = 'Bearer ' + auth.token;
    }
    if (['multipart','form'].includes(r.bodyType)) {
        compiled.body = JSON.stringify(Object.fromEntries(r.form.filter(named).map(row => {
            if (row.file && !row.attachment) throw new Error(t('Прикрепите файл для ','Attach a file for ') + row.key);
            return [row.key, row.file ? row.attachment : apply(row.value)];
        })));
    } else compiled.body = apply(r.body);
    if (size(JSON.stringify(compiled)) > 512 * 1024) throw new Error(t('Запрос больше 512 КиБ','Request exceeds 512 KiB'));
    return compiled;
}
async function run(d,done) {
    if (d.pending) return;
    const r = clone(d.r);
    const env = state.environments.find(e => e.id === d.env) || currentEnv();
    const c = collection(d.collectionId);
    const id = uid(), scopes = scopesFor(env,c,d);
    const scripts = [c,...requestFolders(c,r),r].filter(approved).map(clone);
    const session = {d,c,r,env,done,id,scopes,scripts,tests:[],logs:[],original:clone(r)};
    const begin = () => {
        Object.assign(d,{pending:id,connected:false,mqttReconnecting:false,result:null,events:[],resultTab:'body',start:Date.now(),out:''});
        sessions.set(id,session);
        showResult(d);
    };
    let request;
    try {
        if (scripts.some(s=>s.preScript)) {
            begin();
            const before = address(r);
            await scriptPhase(session,'prerequest');
            if (sessions.get(id) !== session) return;
            if (session.skipped) {
                sessions.delete(id);
                d.pending = null;
                d.result = {kind:'skipped',skipped:true,ok:true,tests:[],nextRequest:session.nextRequest};
                if (done) return done(d.result);
                return showResult(d);
            }
            if (address(r) !== before) {
                if (!['http','soap','graphql','sse','ai'].includes(r.protocol) ||
                    new URL(resolve(before,expandedEnv(scopes))).origin !== new URL(resolve(address(r),expandedEnv(scopes))).origin)
                    throw new Error(t('Скрипт не может менять сервер.','Scripts cannot change the destination server.'));
            }
        }
        request = prepare(r,c,expandedEnv(scopes));
        if (r.protocol === 'mcp' && !done && d === active && page === 'request' && mcpForms.has(d.r) &&
            !['sse','stdio'].includes(request.options.transport)) request.options.elicitation = true;
    } catch (e) {
        if (session.id === d.pending) {
            sessions.delete(id);
            d.pending = null;
            d.result = {kind:'error', body:e.message, tests:[],ok:false};
            showResult(d);
        }
        if (done) return done({kind:'error', body:e.message, tests:[],ok:false});
        const a = actualAuth(r,c);
        if (a.connection && !connections.some(key => key.name === a.connection)) {
            const target = authOwner(d.r,c);
            modal(t('Нужен ключ','Key Required'), [hint(profile + ' · ' + env.name), hint(e.message),hint(t('Запрос не отправлен.','No request was sent.'))],
                t('Подключить ключ','Connect Key'), () => { connectionDialog(target); return false; });
        } else notify(e.message);
        return;
    }
    if (!d.pending) begin();
    // Snapshot the actual auth choice, including inherited credentials. Changing a folder
    // while the request runs must not expose a custom key header or store a server echo.
    const sentAuth = actualAuth(r,c);
    if (sentAuth.type === 'key' && !queryAuth(sentAuth)) session.keyHeader = (sentAuth.header || 'X-API-Key').toLowerCase();
    session.canRecordBody = sentAuth.type === 'none' && !Object.entries(request.headers || {}).some(([k,v]) => protectedName.test(k) || protectedText.test(v));
    session.sent = request;
    post('run',{id,request});
}
function addEvent(d,dir,message) {
    d.events.push({time:Date.now(),dir,message});
    if (d.events.length > 200) d.events.shift();
    if (page === 'request' && active === d && !d.paint) d.paint = requestAnimationFrame(() => {
        d.paint = null;
        if (active !== d || page !== 'request') return;
        const stream = main.querySelector('.stream');
        if (stream) paintEvents(stream,d);
    });
}
// Auxiliary jobs never enter request history or a user-visible response panel.
const helpers = new Map();
function auxiliary(request) {
    return new Promise((resolve,reject) => {
        const id = uid();
        const timer = setTimeout(() => {
            helpers.delete(id);
            post('cancel',{id});
            reject(new Error(t('Превышено время ожидания','Operation timed out')));
        }, Math.min(125000, Math.max(10000,Number(request.timeoutMs) || 30000) + 5000));
        helpers.set(id,{ resolve, reject, timer });
        post('run',{id,request});
    });
}
async function receive(message) {
    if (batch?.load?.id && message.id === batch.load.id) return loadEvent(batch,message);
    if (mock.id && message.id===mock.id) return mockEvent(message);
    const helper = helpers.get(message.id);
    if (helper) {
        if (['connected','message'].includes(message.kind)) return;
        helpers.delete(message.id);
        clearTimeout(helper.timer);
        if (message.kind === 'error') helper.reject(new Error(message.body));
        else helper.resolve(message);
        return;
    }
    if (message.kind === 'init') return initialize(message);
    if (message.kind === 'notice') return notify(message.body);
    if (message.kind === 'connections') {
        connections = list(message.connections);
        if (page === 'settings' || (page === 'request' && active.tab === 'auth') || (page === 'collection' && section === 'auth')) render();
        return;
    }
    const session = sessions.get(message.id);
    if (!session) return;
    const {d,r,env,done} = session;
    if (r.protocol === 'mcp' && message.kind === 'mcpElicit') return mcpElicit(session,message);
    if (['connected','message'].includes(message.kind)) {
        if (r.protocol === 'mqtt' && message.kind === 'connected') {
            d.mqttReconnecting = message.body === 'MQTT · reconnecting';
            if (d.mqttReconnecting) message.body = t('Переподключение к брокеру…','Reconnecting to broker…');
            if (d.connected) showResult(d);
        }
        addEvent(d,message.kind === 'connected' ? 'OPEN' : r.protocol === 'kafka' && message.direction === 'out' ? 'OUT' : 'IN',message);
        if (!d.connected) { d.connected = true; showResult(d); }
        return;
    }
    if (!['result','error'].includes(message.kind)) return;
    session.dismissForm?.();
    if (message.kind === 'result' && session.scripts.some(s=>s.postScript)) {
        try {
            await scriptPhase(session,'test',message);
        } catch (e) {
            session.tests.push({assertion:'JavaScript',ok:false,actual:e.message});
        }
        if (sessions.get(message.id) !== session) return;
    }
    sessions.delete(message.id);
    d.pending = null;
    const tests = [...session.tests,...checks(r.tests,message)];
    let statusOk = validStatus(r.protocol,message.status);
    if (statusOk && r.protocol === 'mcp') {
        try {
            const rpc = JSON.parse(message.body);
            statusOk = !rpc.error && rpc.result?.isError !== true;
        } catch { statusOk = false; }
    }
    const ok = message.kind === 'result' && statusOk && tests.every(test => test.ok);
    d.result = { ...message, tests, visualizer:session.visualizer, logs:session.logs, ok, statusOk, nextRequest:session.nextRequest };
    if (['tests','scripts'].includes(d.tab) && tests.length) d.resultTab = 'tests';
    if (!d.monitor && state.settings.historyDays && d.result.kind === 'result') {
        const request = safeRequest(session.original);
        delete request.examples;
        delete request.preScript;
        delete request.postScript;
        request.body = '';
        request.headers = [];
        request.form = [];
        request.options = {};
        const entry = { request, collectionId:d.collectionId, time:Date.now(), environment:env.name, status:message.status, elapsedMs:message.elapsedMs, ok };
        if (state.settings.recordBodies && session.canRecordBody && size(message.body) <= 8192 && !protectedText.test(message.body)) entry.body = message.body;
        state.history.unshift(entry);
        saveState();
        if (page === 'history') render();
    }
    if (done) done(d.result);
    else showResult(d);
}
function showResult(d) {
    if (page !== 'request' || d !== active) return;
    main.querySelector('.send')?.replaceWith(sendControl(d));
    const method = main.querySelector('.method-button');
    if (method) method.disabled = !!d.pending;
    const target = main.querySelector('.response');
    const result = d.result;
    if (d.pending && d.connected) target.replaceChildren(streamPanel(d));
    else if (d.pending) target.replaceChildren(box('empty waiting',box('stars',...[1,2,3,4,5,6].map(() => span('dot'))),
        heading(t('Ждём ответ','Waiting for response')),button(t('Отменить запрос','Cancel Request'),() => stopRequest(d.pending),'bare','debug-stop')));
    else if (!result) target.replaceChildren(box('empty',icon('orbit',53),heading(t('Здесь появится ответ','Your response will appear here')),
        hint(t('Укажите адрес и отправьте запрос с помощью ⌘↵.','Enter a URL and send your request with ⌘↵.'))));
    else if (result.skipped) target.replaceChildren(box('empty',icon('orbit',53),heading(t('Запрос пропущен скриптом','Skipped by pre-request script'))));
    else if (result.kind === 'error') target.replaceChildren(box('empty',mascot(2210),heading(t('Не удалось выполнить запрос','Request failed')),hint(result.body || result.error),
        line(button(t('Повторить','Retry'), () => run(d),'soft','refresh'),button(envLabel(),() => navigate('environments'),'bare','settings'))));
    else target.replaceChildren(...response(d));
}
// Event objects belong to the bounded stream history. Parse each sample once.
const mqttSamples = new WeakMap();
function mqttSample(message) {
    if (mqttSamples.has(message)) return mqttSamples.get(message);
    const values = new Map();
    function visit(node,path,depth) {
        if (Number.isFinite(node)) values.set(path || '$',node);
        else if (node && typeof node === 'object' && depth < 4) {
            for (const [key,value] of Object.entries(node)) {
                if (values.size >= 32) break;
                visit(value,path ? path+'.'+key : key,depth+1);
            }
        }
    }
    if (!message.encoding) {
        try { visit(JSON.parse(message.body),'',0); } catch { /* Non-numeric messages stay in the timeline. */ }
    }
    mqttSamples.set(message,values);
    return values;
}
function mqttTelemetry(d) {
    const canvas = labelled(el('canvas'),t('Числовые значения по сообщениям','Numeric values per message'));
    canvas.width = 1200;
    canvas.height = 420;
    canvas.style.width = '100%';
    const picker = box('line wrap body-tools'), fields = box('line wrap');
    const info = hint(''), legend = ['mint','blue','amber','purple'];
    let topic = '', type = 'line', previous, keys = [];
    function plot() {
        const samples = d.events.filter(e => e.dir === 'IN' && e.message.topic && mqttSample(e.message).size);
        const topics = [...new Set(samples.map(e => e.message.topic))];
        if (!topics.includes(topic)) topic = topics[0] || '';
        const rows = samples.filter(e => e.message.topic === topic);
        const names = [...new Set(rows.flatMap(e => [...mqttSample(e.message).keys()]))].slice(0,32);
        keys = keys.filter(k => names.includes(k));
        if (!keys.length && names.length) keys = [names[0]];
        const signature = JSON.stringify([topics,topic,names,type,keys]);
        if (signature !== previous) {
            previous = signature;
            picker.replaceChildren(select(Object.fromEntries(topics.map(x => [x,x])),topic,t('Тема','Topic'),v => {topic = v; keys = []; plot();}),
                select({line:t('Линии','Lines'),bars:t('Столбцы','Bars')},type,t('График','Chart'),v => {type = v; plot();}));
            fields.replaceChildren(...names.map(name => {
                const index = keys.indexOf(name);
                const item = check(index >= 0,name,on => { keys = on ? [...keys,name] : keys.filter(k => k !== name); plot(); });
                item.disabled = index < 0 && keys.length >= legend.length;
                return el('label','line '+(legend[index] || 'muted'),item,span('truncate',name));
            }));
        }
        canvas.hidden = picker.hidden = !rows.length;
        if (!rows.length) {
            info.textContent = t('Здесь появятся входящие числа и числовые поля JSON.','Waiting for incoming numbers or numeric JSON fields.');
            return;
        }
        const values = rows.flatMap(e => keys.map(k => mqttSample(e.message).get(k))).filter(Number.isFinite);
        const low = Math.min(...values, ...(type === 'bars' ? [0] : []));
        const high = Math.max(...values, ...(type === 'bars' ? [0] : []));
        const c = canvas.getContext('2d'), style = getComputedStyle(document.documentElement);
        c.clearRect(0,0,canvas.width,canvas.height);
        c.font = '22px system-ui';
        c.lineWidth = 1;
        const width = 1010/rows.length, x = i => 166 + (i + 0.5)*width;
        const y = v => high === low ? 190 : 350 - 320*(v-low)/(high-low);
        const format = v => Number(v.toPrecision(5)).toString();
        for (let i=0;i<5;i++) {
            if (high === low && i !== 2) continue;
            const value = low + (high-low)*i/4;
            c.fillStyle = style.getPropertyValue('--muted');
            c.fillText(format(value),8,y(value)+7,147);
            c.fillStyle = style.getPropertyValue('--hair');
            c.fillRect(166,y(value),1010,2);
        }
        keys.forEach((key,j) => {
            c.fillStyle = c.strokeStyle = style.getPropertyValue('--'+legend[j]);
            c.lineWidth = 4;
            let prev;
            rows.forEach((e,i) => {
                const v = mqttSample(e.message).get(key);
                if (Number.isFinite(v)) {
                    if (type === 'bars') {
                        const w = width/keys.length;
                        c.fillRect(x(i)-width/2+j*w,y(0),Math.max(1,w*0.85),y(v)-y(0));
                    } else {
                        if (Number.isFinite(prev)) {
                            c.beginPath(); c.moveTo(x(i-1),y(prev)); c.lineTo(x(i),y(v)); c.stroke();
                        }
                        c.beginPath(); c.arc(x(i),y(v),3.5,0,Math.PI*2); c.fill();
                    }
                }
                prev = v;
            });
        });
        info.textContent = [rows.length + t(' сообщений',' messages'),timestamp(rows[0].time)+' – '+timestamp(rows.at(-1).time),
            ...keys.map(k => k+' '+(mqttSample(rows.at(-1).message).get(k) ?? '—'))].join(' · ');
    }
    canvas.refreshMQTT = doc => { if (doc === d) plot(); };
    modal(t('Телеметрия MQTT','MQTT Telemetry'),[picker,fields,canvas,info],t('Готово','Done'),()=>{},'wide');
    plot();
}
function mqttTools(d) {
    const open = button(t('Сообщения','Messages'), () => {
        const saved = state.collections.flatMap(c => c.requests.filter(r => r.protocol === 'mqtt' && r.method === 'PUBLISH')
            .map(r => choice(c.name+' · '+nameOf(r), () => {
                d.out = r.body;
                for (const key of ['topic','mqttFormat','binary','qos','retain']) {
                    if (r.options[key] == null) delete d.r.options[key];
                    else d.r.options[key] = r.options[key];
                }
                d.dirty = true;
                requestPane(d);
                showResult(d);
            })));
        popup(open,...(d.pending ? [choice(t('Тема и формат','Topic and Format'), () => {
            const draft = {options:{...d.r.options}};
            modal(t('Тема и формат','Topic and Format'),box('fields',
                ['topic','qos','mqttFormat','retain'].map(key => optionInput(draft,key))),t('Применить','Apply'), () => {
                Object.assign(d.r.options,draft.options);
                d.dirty = true;
                requestPane(d);
            });
        })] : []),choice(t('График телеметрии','Telemetry Chart'), () => mqttTelemetry(d)),
            ...[['',t('Все события','All Events')],['IN',t('Полученные','Received')],['OUT',t('Отправленные','Sent')],['OPEN',t('Соединение','Connection')]]
                .map(([dir,label]) => choice(label, () => {d.mqttDirection = dir; showResult(d);}, (d.mqttDirection || '') === dir)),
            ...(d.pending ? [el('hr'),choice(t('Сохранить сообщение','Save Message'), () => {
                const r = request('mqtt',d.r.url,d.r.options.topic || 'MQTT');
                r.method = 'PUBLISH';
                r.body = d.out;
                r.options = Object.fromEntries(['mqttVersion','topic','mqttFormat','binary','qos','retain']
                    .filter(k => d.r.options[k] != null).map(k => [k,d.r.options[k]]));
                saveRequest({r,collectionId:d.collectionId});
            }),...saved] : []));
    },'soft');
    return open;
}
function mqttDetails(message) {
    const label = ['QoS ' + (message.qos ?? 0),message.retain && 'Retain',message.dup && 'DUP'].filter(Boolean).join(' · ');
    return button(label, () => {
        const {topic,qos,retain,dup,encoding,mqttFormat,mqttProperties,body} = message;
        modal(topic || 'MQTT',syntax(JSON.stringify({topic,qos,retain,dup,encoding,mqttFormat,mqttProperties,body}),true),
            t('Копировать тело','Copy Body'), () => post('copy',{body}));
    },'bare');
}
function paintEvents(stream,d) {
    const follow = stream.scrollTop + stream.clientHeight >= stream.scrollHeight - 8;
    if (d.r.protocol === 'mqtt') dialog.querySelector('canvas')?.refreshMQTT?.(d);
    stream.replaceChildren(...d.events.filter(e => d.r.protocol !== 'mqtt' || !d.mqttDirection || d.mqttDirection === e.dir)
        .filter(e => !d.eventFilter || text(e.message.body).includes(d.eventFilter) ||
        (d.r.protocol === 'mqtt' && text(e.message.topic).includes(d.eventFilter))).map(({time,dir,message}) =>
        box('line item',span('small',timestamp(time)), span(dir === 'IN' ? 'mint' : 'blue',dir),span('muted',message.topic || message.event || ''),
            span('path truncate',message.body),space(),d.r.protocol === 'mqtt' ? dir !== 'OPEN' && mqttDetails(message) : kafkaBadge(message.schemaValidation),tool('copy',t('Копировать','Copy'), () => post('copy',{body:message.body})))));
    if (follow) stream.scrollTop = stream.scrollHeight;
}
function streamPanel(d) {
    const stream = box('stream');
    paintEvents(stream,d);
    const search = input(d.eventFilter,t('Поиск событий','Filter events'),v => { d.eventFilter = v; paintEvents(stream,d); },'search',t('Найти','Search'));
    const options = d.r.options;
    const mqttError = box('error');
    mqttError.setAttribute('role','alert');
    const control = action => {
        const msg = {id:d.pending,body:d.out,topic:options.topic,event:options.event,key:options.key,keyBinary:options.keyBinary,binary:options.binary,ack:options.ack};
        if (d.r.protocol === 'mqtt') {
            const session = sessions.get(d.pending);
            if (!session || d.mqttReconnecting) return;
            const env = expandedEnv(session.scopes);
            mqttError.textContent = '';
            try {
                msg.topic = resolve(options.topic || '',env);
                if (!msg.topic) throw Error(t('Введите тему MQTT','Enter an MQTT topic'));
                msg.qos = Number(options.qos || 0);
                if (action === 'send') {
                    if (/[+#]/.test(msg.topic)) throw Error(t('Укажите тему без + и #','Use a topic without + or #'));
                    msg.mqttFormat = options.mqttFormat || (options.binary ? 'base64' : 'text');
                    msg.retain = !!options.retain;
                    msg.mqttProperties = session.sent.options.mqttVersion === '5' && options.mqttProperties ?
                        JSON.parse(resolve(options.mqttProperties,env)) : null;
                    if (msg.mqttFormat === 'json') JSON.parse(msg.body);
                    if (msg.mqttFormat === 'hex' && !/^(?:[\da-f]{2})*$/i.test(msg.body.replace(/\s/g,'')))
                        throw Error(t('Проверьте шестнадцатеричные пары','Check hexadecimal pairs'));
                    if (msg.mqttFormat === 'base64' && !/^(?:[a-z0-9+/]{4})*(?:[a-z0-9+/]{2}==|[a-z0-9+/]{3}=)?$/i.test(msg.body))
                        throw Error(t('Проверьте Base64','Check Base64'));
                } else msg.body = action.toUpperCase();
            } catch (error) {
                mqttError.textContent = error instanceof SyntaxError ? t('Проверьте JSON сообщения и свойств','Check message and properties JSON') : error.message;
                return;
            }
        }
        post(action,msg);
        addEvent(d,'OUT',msg);
    };
    const composer = box('line wrap composer');
    if (['mqtt','kafka','ws','socketio','grpc'].includes(d.r.protocol)) {
        if (d.r.protocol === 'socketio') composer.append(...['event','ack','binary'].map(key => optionInput(d.r,key)));
        const n = input(d.out,t('Сообщение','Message'),v => { d.out = v; }, 'area',t('Сообщение','Message'));
        const send = button(t('Отправить','Send'),() => control('send'),'primary','send');
        if (d.r.protocol === 'mqtt') {
            n.style.flexBasis = '190px';
            const actions = box('line wrap',button(t('Подписаться','Subscribe'), () => control('subscribe')),
                button(t('Отписаться','Unsubscribe'), () => control('unsubscribe')),send);
            for (const action of actions.children) action.disabled = !!d.mqttReconnecting;
            composer.append(n,actions);
        } else composer.append(n,send);
    }
    const status = d.r.protocol === 'mqtt' && d.mqttReconnecting ? badge(t('Переподключение','Reconnecting'),false) : badge(t('Подключено','Connected'),true);
    if (d.r.protocol === 'mqtt') search.style.flex = '1 1 95px';
    const stop = d.r.protocol === 'mqtt' ? tool('debug-stop',t('Отключиться','Disconnect'), () => post('finish',{id:d.pending})) :
        button(cancel(), () => stopRequest(d.pending),'bare');
    return box('events',box('line wrap',status,search,d.r.protocol === 'mqtt' ? mqttTools(d) : space(),
        trash(() => { d.events = []; paintEvents(stream,d); }),stop),stream,d.r.protocol === 'mqtt' && mqttError, composer);
}
function syntax(raw,pretty) {
    const view = el('pre','syntax');
    let body = raw;
    if (pretty) try { body = JSON.stringify(JSON.parse(body),null,2); } catch {}
    if (body.length > 65536 || !pretty) { view.textContent = body; return view; }
    let i = 0;
    for (const row of body.split('\n')) {
        const node = box('code-row',span('ln',String(++i)));
        const parts = row.matchAll(/"(?:[^"\\]|\\.)*"|\b(?:true|false|null)\b|-?\b\d+(?:\.\d+)?\b/g);
        let cursor = 0;
        for (const {0:token,index} of parts) {
            const end = index + token.length;
            const cls = token.startsWith('"') ? (row[end] === ':' ? 'blue' : 'mint') : isNaN(+token) ? 'purple' : 'coral';
            node.append(row.slice(cursor,index),span(cls,token));
            cursor = end;
        }
        node.append(row.slice(cursor));
        view.append(node);
    }
    return view;
}
// A deliberately small JSONPath grammar. Filters compare JSON literals. No JS,
// user regexes or prototype traversal. Limit visits even when no path matches.
function responseMatches(root,query) {
    const invalid = () => { throw new Error(t('Проверьте выражение JSONPath.','Check your JSONPath expression.')); };
    const limit = () => { throw new Error(t('Слишком много данных. Уточните путь или условие.','Too much data. Narrow the path or filter.')); };
    const literal = s => {
        try {
            return s.startsWith("'") && s.endsWith("'")
                ? JSON.parse('"'+s.slice(1,-1).replaceAll("\\'","'").replaceAll('"','\\"')+'"')
                : JSON.parse(s);
        } catch { invalid(); }
    };
    let tail = query.trim();
    if (tail.length > 512) limit();
    if (!tail.startsWith('$')) invalid();
    tail = tail.slice(1);
    const steps = [];
    while (tail) {
        if (steps.length === 32) limit();
        const member = /^(\.\.?)(\*|[\p{L}_$][\p{L}\p{N}_$-]*)/u.exec(tail);
        const bracket = /^\[\s*(\*|-?\d+|"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*')\s*\]/.exec(tail);
        const filter = /^\[\?\s*(\()?\s*@((?:\.[\p{L}\p{N}_$-]+)*)(?:\s*(==|!=|<=|>=|<|>)\s*("(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|true|false|null|[-+\d.eE]+))?\s*(\))?\s*\]/u.exec(tail);
        if (member) steps.push({deep:member[1]==='..',all:member[2]==='*',key:member[2]});
        else if (bracket) {
            const token = bracket[1];
            if (token==='*') steps.push({all:true});
            else if (/^['"]/.test(token)) steps.push({key:literal(token)});
            else if (Number.isSafeInteger(+token)) steps.push({index:+token});
            else invalid();
        } else if (filter && !!filter[1]===!!filter[5]) {
            const path = filter[2].split('.').slice(1), op = filter[3], rhs = op && literal(filter[4]);
            steps.push({test(value) {
                for (const key of path) {
                    if (!value || typeof value!=='object' || !Object.hasOwn(value,key)) return false;
                    value = value[key];
                }
                if (!op) return true;
                if (op==='==') return value===rhs;
                if (op==='!=') return value!==rhs;
                if (typeof value!==typeof rhs || !['number','string'].includes(typeof rhs)) return false;
                return op==='>' ? value>rhs : op==='<' ? value<rhs : op==='>=' ? value>=rhs : value<=rhs;
            }});
        } else invalid();
        tail = tail.slice((member || bracket || filter)[0].length);
    }
    const matches = [];
    let budget = 60000;
    function walk(value,path,i,depth) {
        if (--budget<0 || depth>64 || path.length>2048) limit();
        const step = steps[i];
        if (!step) {
            if (matches.length===2000) limit();
            matches.push({path,value});
            return;
        }
        if (!value || typeof value!=='object') return;
        const array = Array.isArray(value);
        const childPath = k => array ? path+'['+k+']' : /^[a-zA-Z_$][\w$]*$/.test(k) ? path+'.'+k : path+'['+JSON.stringify(k)+']';
        if (step.deep || step.all || step.test) {
            for (const key of Object.keys(value)) {
                if (--budget<0) limit();
                if (step.all || step.test?.(value[key]) || key===step.key) walk(value[key],childPath(key),i+1,depth+1);
                if (step.deep && value[key] && typeof value[key]==='object') walk(value[key],childPath(key),i,depth+1);
            }
        } else if (array === (step.index!==undefined)) {
            const k = array ? step.index < 0 ? value.length+step.index : step.index : step.key;
            if (Object.hasOwn(value,k)) walk(value[k],childPath(k),i+1,depth+1);
        }
    }
    walk(root,'$',0,0);
    return matches;
}

const responseQueries = new WeakMap();
function responseExplorer(result) {
    let root;
    try { root = JSON.parse(result.body); }
    catch { return notify(t('Ответ не является JSON.','The response is not valid JSON.')); }
    const output = box('field'), count = span('mint'), error = box('error');
    count.setAttribute('role','status');
    let matches = [], timer;
    const query = input(responseQueries.get(result) || '$','JSONPath',()=>{
        copyAll.disabled = true;
        clearTimeout(timer);
        timer = setTimeout(refresh,120);
    },'text','$.items[?(@.active == true)].name');
    query.maxLength = 512;
    const change = value => { query.value = value; refresh(); query.focus(); };
    const copy = body => {
        if (size(body)>512*1024) error.textContent = t('Выборка больше 512 КиБ. Уточните путь.','Over 512 KiB. Narrow the selection.');
        else post('copy',{body});
    };
    const copyAll = button(t('Копировать массив','Copy as Array'),()=>{
        try {
            const values = [];
            let length = 2;
            for (const hit of matches) {
                const json = JSON.stringify(hit.value);
                length += json.length+1;
                if (length>512*1024) throw new Error();
                values.push(json);
            }
            copy('['+values.join(',')+']');
        } catch { error.textContent = t('Слишком большой результат для копирования.','The result is too large to copy.'); }
    },'soft','copy');
    function paint(start) {
        output.replaceChildren();
        const end = Math.min(start+12,matches.length);
        for (const hit of matches.slice(start,end)) {
            const json = JSON.stringify(hit.value);
            const preview = span('truncate grow small',json.length>180 ? json.slice(0,180)+'…' : json);
            const path = button(span('truncate blue',hit.path),()=>change(hit.path),'bare');
            path.title = hit.path;
            const row = box('line item',path,preview,
                tool('copy',t('Копировать значение','Copy Value'),()=>copy(json)));
            if (json.length>75) {
                const more = el('details','',el('summary','path',t('Показать значение','Show Value')));
                more.ontoggle = () => {
                    if (more.open && !more.querySelector('pre')) more.append(el('pre','sample',json));
                };
                output.append(row,more);
            } else output.append(row);
        }
        if (matches.length>12) output.prepend(line(
            start>0 && button(t('Назад','Previous'),()=>paint(start-12),'bare'),
            span('small',(start+1)+'–'+end),space(),
            end<matches.length && button(t('Далее','Next'),()=>paint(end),'bare')));
    }
    function refresh() {
        clearTimeout(timer);
        if (!query.isConnected) return;
        output.replaceChildren();
        error.textContent = count.textContent = '';
        copyAll.disabled = true;
        try {
            matches = responseMatches(root,query.value || '$');
            responseQueries.set(result,query.value);
            paint(0);
            count.textContent = matches.length ? t('Найдено ','Matches ')+matches.length : t('Совпадений нет','No matches');
            copyAll.disabled = !matches.length;
        } catch (e) {
            output.replaceChildren();
            error.textContent = e instanceof RangeError ? t('Слишком глубокий JSON.','JSON is nested too deeply.') : e.message;
        }
    }
    query.onkeydown = event => {
        if (event.key==='Enter') { event.preventDefault(); refresh(); }
    };
    modal(t('Поиск по ответу','Explore Response'),[
        field('JSONPath',query),line(button('$',()=>change('$'),'soft'),button('$[*]',()=>change('$[*]'),'soft'),
            button('$..id',()=>change('$..id'),'soft'),space(),count),
        span('path','$.items[?(@.active == true)].name'),error,output
    ],t('Готово','Done'),()=>{},'wide');
    dialog.querySelector('.footer .bare').replaceWith(copyAll);
    query.focus();
    query.select();
    refresh();
}

function timings(result) {
    const stripe = box('timing');
    for (const [label,duration] of Object.entries(result.timing || {})) {
        const bar = el('i');
        bar.style.flexGrow = Math.max(0,duration);
        bar.title = label + ' · ' + ms(duration);
        stripe.append(bar);
    }
    return stripe;
}
// Construct a small, inert tree. Never pass service data or templates to an
// HTML parser, an attribute, a script evaluator or the webview message bridge.
function renderVisualizer({template,data}) {
    const invalid = () => { throw new Error(t('Неподдерживаемый шаблон. Разрешены текст, таблицы, списки, each и if.',
        'Unsupported template. Use text, tables, lists, each and if.')); };
    const limited = () => { throw new Error(t('Слишком много данных для визуализации.','Too much data to visualize.')); };
    const root = {nodes:[]}, stack = [root];
    const tags = new Set('h1 h2 h3 h4 p b i em strong code pre span div br table thead tbody tfoot th tr td ul ol li small'.split(' '));
    const path = /^(?:(?:\.\.\/)*(?:[\w$-]+|@root|@index|@key|@first|@last)(?:\.[\w$-]+)*|\.)$/u;
    if (typeof template !== 'string' || template.length>32768) invalid();
    const token = /\{\{([^{}]*)\}\}|<(\/?)([a-zA-Z][a-zA-Z0-9]*)(?:\s+[^<>]*)?\s*\/?>|([^<{]+|\{(?!\{))/y;
    while (token.lastIndex < template.length) {
        const match = token.exec(template);
        if (!match) invalid();
        const [,expr,close,tag,raw] = match;
        const parent = stack.at(-1);
        const nodes = parent.otherwise || parent.nodes;
        const open = node => { if (stack.length>=32) limited(); nodes.push(node); stack.push(node); };
        if (tag) {
            const name = tag.toLowerCase();
            if (!tags.has(name)) invalid();
            if (close) {
                if (parent.tag !== name) invalid();
                stack.pop();
            } else if (name==='br') nodes.push({tag:name,nodes:[]});
            else open({tag:name,nodes:[]});
        } else if (raw) nodes.push({raw});
        else {
            const command = expr.trim();
            if (command.startsWith('!')) continue;
            if (command==='else') {
                if (!parent.block || parent.otherwise) invalid();
                parent.otherwise = [];
            } else if (command.startsWith('/')) {
                if (parent.block !== command.slice(1)) invalid();
                stack.pop();
            } else if (command.startsWith('#')) {
                const parts = command.slice(1).split(/\s+/);
                if (parts.length!==2 || !['each','if','unless'].includes(parts[0]) || !path.test(parts[1])) invalid();
                open({block:parts[0],key:parts[1],nodes:[]});
            } else {
                if (!path.test(command)) invalid();
                nodes.push({key:command});
            }
        }
    }
    if (stack.length!==1) invalid();
    let remaining = 12000, chars = 256*1024;
    function resolve(key,context) {
        if (key.length>256) invalid();
        while (key.startsWith('../')) { context=context?.parent; key=key.slice(3); }
        if (!context) return;
        const parts = key.split('.');
        let value = context.value;
        if (parts[0]==='@root') { parts.shift(); value=data; }
        else if (parts[0].startsWith('@')) value=context[parts.shift().slice(1)];
        else if (parts[0]==='this' || key==='.') parts.shift();
        for (const part of parts) {
            if (!part) continue;
            if (value==null || !Object.hasOwn(value,part)) return;
            value=value[part];
        }
        return value;
    }
    function draw(target,nodes,context) {
        if (--remaining < 0) limited();
        for (const node of nodes) {
            if (--remaining < 0) limited();
            if (node.tag) {
                const element = el(node.tag);
                draw(element,node.nodes,context);
                target.append(element);
                continue;
            }
            const value = node.raw ?? resolve(node.key,context);
            if (node.block==='each') {
                const keys = value && typeof value==='object' ? Object.keys(value) : [];
                if (keys.length>remaining) limited();
                if (!keys.length) draw(target,node.otherwise || [],context);
                keys.forEach((key,index)=>draw(target,node.nodes,{value:value[key],key,index,first:index===0,last:index===keys.length-1,parent:context}));
            } else if (node.block) {
                const match = !!value && (!Array.isArray(value) || value.length>0);
                draw(target,match !== (node.block==='unless') ? node.nodes : node.otherwise || [],context);
            } else if (value!=null) {
                const str = typeof value==='object' ? JSON.stringify(value) : String(value);
                if ((chars-=str.length)<0) limited();
                target.append(document.createTextNode(str));
            }
        }
    }
    const result = box('visualizer');
    draw(result,root.nodes,{value:data});
    return result;
}

function response(d) {
    const result = d.result;
    const {headers={},cookies=[],tests,body,status,statusText,elapsedMs,bytes} = result;
    const title = status + ' ' + (statusText || '');
    const passed = tests.filter(test => test.ok).length;
    const show = key => { d.resultTab = key; showResult(d); };
    const header = box('line result-head', heading(t('Ответ','Response')),badge(title,result.statusOk),
        button([icon('clockface',15),ms(elapsedMs)], () => show('headers'),'bare'),span('small', (bytes ?? size(body)) + t(' Б',' B')),
        result.timing && labelled(button(timings(result), () => show('headers'),'bare breakdown'),t('Время ответа','Timing')),
        space(),d.r.protocol === 'http' && tool('orbit-mock',t('Сохранить пример','Save as Example'),()=>exampleDialog(-1,d)),
        tool('history',t('История','History'), () => navigate('history')),tool('copy',t('Копировать','Copy'), () => post('copy',{body})),
        tool('download',t('Экспорт','Export'), () => post('export',{name:'response.txt',body})));
    const items = [['body',t('Тело','Body')],['headers',t('Заголовки','Headers'),Object.keys(headers).length],['cookies','Cookies',cookies.length],
        ['tests',t('Проверки','Tests'),tests.length && passed + '/' + tests.length]];
    if (result.visualizer) items.splice(1,0,['visualizer',t('Визуализация','Visualize')]);
    if (result.logs?.length) items.push(['console',t('Консоль','Console'),result.logs.length]);
    if (d.events.length) items.push(['events',t('События','Events'),d.events.length]);
    if (!items.some(([key])=>key===d.resultTab)) d.resultTab='body';
    const nav = box('line result-nav',tabs(items,d.resultTab,show),space());
    const content = box('result-body');
    if (d.resultTab === 'body') {
        if (result.schemaValidation) content.append(box('line wrap item',kafkaBadge(result.schemaValidation),
            span('path',kafkaDiagnostic(result.schemaValidation))));
        if (status === 401) content.append(box('line alert', icon('lock'), t('Требуется авторизация','Authentication required'),space(),
            button(t('Сменить ключ','Change Key'), () => { d.tab = 'auth'; requestPane(d); })));
        const format = select({pretty:result.encoding === 'base64' ? 'Base64' : 'JSON',raw:'Raw'},d.raw ? 'raw' : 'pretty',t('Формат','Format'),key => { d.raw = key === 'raw'; show('body'); });
        const find = () => {
            const inputBox = input('',t('Найти','Find'));
            modal(inputBox.title,inputBox,inputBox.title,() => {
                const term = inputBox.value;
                closeDialog();
                if (term) window.find?.(term,false,false,true);
            });
        };
        nav.append(format);
        if (result.encoding!=='base64' && (/^\s*[\[{]/.test(body) || /json/i.test(headers['content-type'] || '')))
            nav.append(tool('symbol-variable','JSONPath',()=>responseExplorer(result)));
        nav.append(tool('search',t('Найти','Find'),find),tool('split-horizontal',t('Разделить','Split'), () => { d.split = !d.split; render(); }));
        let table;
        if (d.r.protocol === 'data' && !d.raw) {
            try {
                const data = JSON.parse(body);
                if (Array.isArray(data.columns) && Array.isArray(data.rows)) {
                    const tr = row => el('tr','',row.map(v => el('td','',typeof v === 'object' ? JSON.stringify(v) : String(v))));
                    table = box('table', el('table','',el('thead','',tr(data.columns)),el('tbody','',data.rows.map(tr))),data.truncated && hint(t('Часть строк скрыта','Rows truncated')));
                }
            } catch {}
        }
        content.append(table || syntax(body,!d.raw));
    } else if (d.resultTab === 'headers') {
        content.append(box('duo',box('headers',Object.entries(headers).map(([k,v]) => box('line item',span('blue',k),span('path',protectedName.test(k) ? '••••••••' : v)))),
            box('pane',line(heading(t('Время ответа','Timing')),space(),span('mint',ms(elapsedMs))),timings(result),Object.entries(result.timing || {}).map(([k,v]) => line(k,space(),ms(v))))));
    } else if (d.resultTab === 'cookies') {
        for (const cookie of cookies) {
            const [name,...tags] = cookie.split(';');
            content.append(box('line wrap item',name.split('=')[0], '••••••••',span('muted',tags.join(' · '))));
        }
        content.append(button(t('Управление Cookie','Manage Cookies'),orbitCookieManager,'soft'));
    } else if (d.resultTab === 'visualizer') {
        try { content.append(renderVisualizer(result.visualizer)); }
        catch (error) { content.append(span('error',error.message)); }
    } else if (d.resultTab === 'console') {
        content.append(...result.logs.map(entry=>line(badge(entry.level,!['error','warn'].includes(entry.level)),el('pre','sample',entry.body))));
    } else if (d.resultTab === 'events') {
        if (d.r.protocol === 'mqtt') nav.append(mqttTools(d));
        const stream = box('stream');
        paintEvents(stream,d);
        content.append(stream);
    } else {
        content.append(line(badge(passed + t(' успешно',' passed'),true),badge(tests.length - passed + t(' ошибок',' failed'),false),
            space(),button(t('Проверки','Tests'), () => { d.tab = 'tests'; requestPane(d); },'bare','edit')));
        for (const test of tests) content.append(box('line item ' + (test.ok ? 'mint':'red'),icon(test.ok ? 'pass-filled':'error'),test.assertion,space(),span('path truncate',test.actual)));
    }
    return [header,nav,content];
}

function historyPage() {
    const options = prop => Object.fromEntries(state.history.map(h => [prop(h),prop(h)]));
    const change = key => value => { filter[key] = value; render(); };
    const filtered = () => state.history.filter(h => (!filter.search || [h.request.url,h.request.name].join(' ').toLowerCase().includes(filter.search.toLowerCase()))
        && (!filter.environment || h.environment === filter.environment)
        && (!filter.method || methodName(h.request) === filter.method) && (!+filter.days || h.time > Date.now() - filter.days * 86400000));
    const rows = box('history-results',historyRows(filtered()));
    const find = t('Найти запрос','Find a request');
    const query = input(filter.search,find,value => {
        filter.search = value;
        rows.replaceChildren(historyRows(filtered()));
    },'search',find);
    return box('page',title('history',t('История запросов','Request History'),profile,trash(() => confirmRemoval(t('Очистить историю?','Clear History?'),
        t('Коллекции останутся в профиле.','Saved collections will stay in this profile.'), () => { state.history = []; saveState(); render(); }))),
        box('line wrap filters',query,
            select({'':t('Все методы','All methods'),...options(h => methodName(h.request))},filter.method,'Method',change('method')),
            select({'':t('Все окружения','All environments'), ...options(h => h.environment)},filter.environment,envLabel(),change('environment')),
            select({0:t('Всё время','All time'),1:t('Сутки','Past day'),7:t('За неделю','Past week')},filter.days,'Time',change('days'))),
        rows);
}
function historyRows(items) {
    const rows = box('history');
    if (!items.length) rows.append(hint(t('История пуста','No history yet')));
    let day = '';
    for (const h of items) {
        const date = new Date(h.time).toLocaleDateString(locale,{dateStyle:'long'});
        if (date !== day) rows.append(heading(date));
        day = date;
        rows.append(button([span('small',timestamp(h.time)),method(h.request),span('truncate path',address(h.request)),space(),
            span('muted',h.environment),badge(h.status,h.ok),span('small',ms(h.elapsedMs)),icon('arrow-right',16)], () => historyDialog(h),'flat item'));
    }
    return rows;
}
function historyDialog(h) {
    const r = h.request;
    modal(t('Запрос из истории','History Entry'), [line(method(r),span('truncate',nameOf(r)),space(),badge(h.status,h.ok)),
        line(timestamp(h.time),h.environment,ms(h.elapsedMs)),span('path',address(r)),
        h.body && syntax(h.body,true),hint(t('Перед повтором проверьте тело, заголовки и ключ текущего профиля.','Review the body, headers and current profile key before replay.'))],
        t('Открыть в редакторе','Open in Editor'), () => {
            const c = collection(h.collectionId);
            const saved = c?.requests.find(item => item.id === r.id);
            openRequest({...saved,...r, body:saved?.body || '', headers:saved?.headers || [], form:saved?.form || [],options:saved?.options || {}}, c,true);
        },'wide');
}
function iterationRows(raw) {
    const source = raw.replace(/^\uFEFF/,'').trimEnd();
    const invalid = () => { throw new Error(t('Нужны строки CSV с заголовком или массив объектов JSON.','Expected CSV with a header row or a JSON array of objects.')); };
    if (!source || size(source) > 512 * 1024) invalid();
    let rows;
    if (source.trimStart().startsWith('[')) {
        rows = JSON.parse(source);
    } else {
        // CSV quoted fields can span lines. Only accept quotes at the start of a field.
        const first = source.split(/\r?\n/,1)[0];
        const delimiter = first.includes(',') ? ',' : first.includes('\t') ? '\t' : first.includes(';') ? ';' : ',';
        const records = [];
        let quoted = false, afterQuote = false, row = [], cell = '';
        for (let i=0; i<=source.length; i++) {
            const ch = source[i];
            if (quoted) {
                if (ch === undefined) invalid();
                if (ch === '"') {
                    if (source[i+1] === '"') { cell += '"'; i++; }
                    else { quoted = false; afterQuote = true; }
                } else cell += ch;
            } else if (ch === delimiter || ch === '\r' || ch === '\n' || ch === undefined) {
                if (ch === '\r' && source[i+1] === '\n') i++;
                if (ch === delimiter || row.length || cell || afterQuote) row.push(cell);
                if (ch !== delimiter && row.length) {
                    records.push(row);
                    if (records.length > 1001) invalid();
                    row = [];
                }
                afterQuote = false;
                cell = '';
            } else if (afterQuote) invalid();
            else if (ch === '"' && !cell) quoted = true;
            else cell += ch;
        }
        const keys = records.shift()?.map(k => k.trim());
        if (!keys?.length || keys.includes('') || new Set(keys).size !== keys.length) invalid();
        rows = records.map(values => {
            if (values.length !== keys.length) invalid();
            return Object.fromEntries(keys.map((key,i) => [key,values[i]]));
        });
    }
    if (!rows.length || rows.length > 1000 || rows.some(row => !row || Array.isArray(row) || typeof row !== 'object'
        || Object.keys(row).some(k => !k || ['__proto__','prototype','constructor'].includes(k)))) invalid();
    return rows;
}
function iterationDialog(job) {
    const data = input('', t('Данные итераций','Iteration data'),null,'area','id,city\n1,London\n2,Paris');
    const read = async file => { data.value = await file.text(); };
    modal(data.title,[hint(t('Одна строка на итерацию. Подставляйте значения через {{id}}. Данные не сохраняются в коллекции.',
        'One row per iteration. Use {{id}} to insert values. Rows stay out of the collection.')),
        button(t('Выбрать CSV или JSON','Choose CSV or JSON'), () => pickFile(read),'soft','folder-opened'),data],
        t('Загрузить','Load Data'),() => {
            job.data = iterationRows(data.value);
            job.repeat = job.data.length;
            render();
        });
}
function exportReport(job) {
    // Omit resolved URLs, scripts, iteration data, raw failures, and server-controlled response text.
    const results = job.results.map(({iteration,r,status,elapsedMs,ok,checks,failed,skipped}) =>
        ({iteration,request:r.name,protocol:r.protocol,method:r.method,status:status ?? null,elapsedMs:elapsedMs ?? 0,ok,checks,failed,skipped}));
    const skipped = results.filter(r=>r.skipped).length;
    const report = {
        collection:job.collection.name,started:new Date(job.started).toISOString(),
        durationMs:job.ended - job.started,iterations:job.repeat,delayMs:job.delay,planned:job.total,
        completed:results.length,passed:job.passed,failed:results.length - job.passed - skipped,skipped,stopped:job.stopRequested,results
    };
    exportJSON('voyager-run.json',report);
}
function startRunner(c) {
    if (!batch?.running && !batch?.monitor?.active && !(batch?.collection === c && batch.monitor?.history.length)) batch = {
        collection:c, entries:c.requests.map(r => ({r,on:true})), repeat:1, delay:250, data:[],
        shape:'fixed', users:2, seconds:10, latency:500, errorRate:1,
        interval:5, count:5, stop:false, running:false, results:[], env:collectionEnv(c)?.id || state.environment
    };
    navigate('runner');
}
// Scheduled work belongs to this editor session only. Never serialize the job or its timers.
function cancelMonitor() {
    if (!batch) return;
    if (batch.load?.id) post('cancel',{id:batch.load.id});
    clearTimeout(batch.timer);
    batch.stopRequested = true;
    if (batch.monitor) {
        clearTimeout(batch.monitor.timer);
        batch.monitor.active = false;
        batch.monitor.next = null;
    }
}
function stopRunner(job) {
    if (job !== batch) return;
    cancelMonitor();
    if (job.doc?.pending) stopRequest(job.doc.pending);
    else if (job.running) finishBatch(job);
    else render();
}
function monitorBar(job) {
    const m = job.monitor;
    const options = {latest:t('Последний запуск','Latest run')};
    for (const [i,entry] of m.history.entries()) {
        options['run'+i] = '#' + (i+1) + ' · ' + timestamp(entry.started) + ' · ' + entry.passed + '/' + entry.results.length;
    }
    const status = !m.active ? t('Мониторинг завершён','Monitoring ended') :
        m.next ? t('Следующий запуск ','Next run ') + new Date(m.next).toLocaleString(locale,{month:'short',day:'numeric',hour:'2-digit',minute:'2-digit',second:'2-digit'}) :
            t('Мониторинг','Monitoring');
    return box('line wrap help',icon('history'),span('mint',status),
        span('',m.history.length + '/' + job.count + ' · ' + job.interval + t(' мин',' min')),space(),
        m.history.length > 0 && select(options,m.view,t('История запусков','Run history'),value => { m.view = value; render(); }));
}
function performanceSettings(job,num) {
    const profiles = {fixed:t('Постоянная','Fixed'),ramp:t('Разгон','Ramp up'),spike:t('Всплеск','Spike'),peak:t('Плато','Peak')};
    const shape = t('Нагрузка','Load profile');
    return box('load-settings',heading(t('Локальный нагрузочный тест','Local Performance Test')),
        hint(t('Выберите выше до 50 запросов GET или HEAD на 127.0.0.1 или [::1]. Отправляем только адрес и метод, без скриптов, заголовков, cookies и перенаправлений. До 1000 запросов с паузой 250 мс на пользователя.',
            'Select up to 50 GET or HEAD requests to 127.0.0.1 or [::1] above. Only the URL and method are used. No scripts, headers, cookies or redirects. Up to 1,000 requests with a 250 ms pause per user.')),
        box('fields',field(shape,select(profiles,job.shape,shape,v=>job.shape=v)),
            num('users',t('Пользователи (1–4)','Virtual users (1–4)'),1,4),
            num('seconds',t('Длительность, с (5–120)','Duration, s (5–120)'),5,120),
            num('latency',t('Предел p95, мс','p95 limit, ms'),1,3000),
            num('errorRate',t('Допустимо ошибок, %','Error limit, %'),0,100),
            button(t('Проверить нагрузку','Test Performance'),()=>startPerformance(job),'soft','play')));
}
function startPerformance(job) {
    if (batch !== job || job.running || job.monitor?.active) return;
    const rows = job.entries.filter(e=>e.on).map(e=>e.r);
    if (!rows.length || rows.length > 50) return notify(t('Выберите от 1 до 50 запросов.','Select 1–50 requests.'));
    const env = state.environments.find(e=>e.id===job.env) || currentEnv();
    const scope = expandedEnv(scopesFor(env,job.collection,{}));
    let targets;
    try {
        const apply = s => resolve(s,scope);
        targets = rows.map(r=>{
            const url = new URL(apply(pathAddress(r,apply)));
            if (r.protocol !== 'http' || !['GET','HEAD'].includes(r.method) ||
                !['127.0.0.1','[::1]'].includes(url.hostname) || !['http:','https:'].includes(url.protocol) ||
                url.username || url.password || url.port === '0') throw new Error();
            return {url:url.href,method:r.method};
        });
    } catch {
        return notify(t('Проверьте все адреса. Только локальные GET и HEAD на 127.0.0.1 или [::1].','Check all URLs. Only local GET and HEAD requests to 127.0.0.1 or [::1] are allowed.'));
    }
    const request = {protocol:'performance',targets,profile:job.shape,seconds:job.seconds,users:job.users,timeoutMs:(job.seconds+5)*1000};
    if (size(JSON.stringify(request)) > 512*1024) return notify(t('Адреса занимают больше 512 КиБ.','URLs exceed 512 KiB.'));
    const id = uid();
    job.load = {id,labels:rows.map(r=>r.name),samples:[],elapsed:0,users:0};
    job.running = true;
    job.stopRequested = false;
    post('run',{id,request});
    render();
}
function loadEvent(job,message) {
    const load = job.load;
    if (message.kind === 'message') {
        load.samples.push(...message.samples);
        load.users = message.users;
    } else {
        job.running = false;
        load.id = null;
        if (message.kind === 'error') {
            if (!job.stopRequested) load.error = message.body;
        } else {
            load.samples = message.samples;
            load.capped = message.capped;
        }
    }
    load.elapsed = message.elapsed ?? message.elapsedMs ?? load.elapsed;
    if (page !== 'runner') return;
    const panel = main.querySelector('.load-stats');
    if (job.running && panel) panel.replaceChildren(...loadMetrics(job));
    else render();
}
function loadSummary(samples,elapsed) {
    const values = samples.map(s=>s.latency).sort((a,b)=>a-b);
    const count = values.length;
    const percentile = n=>values[Math.ceil(count*n/100)-1] ?? null;
    const errors = samples.filter(s=>!(s.status >= 200 && s.status < 300)).length;
    return {count,errors,errorRate:count ? errors*100/count : null,rps:count*1000/Math.max(1,elapsed),
        p50:percentile(50),p90:percentile(90),p95:percentile(95),p99:percentile(99)};
}
function loadReport(job) {
    const {samples,labels,elapsed,capped,error} = job.load;
    const summary = loadSummary(samples,elapsed);
    return {profile:job.shape,users:job.users,durationSeconds:job.seconds,elapsed,capped:!!capped,
        thresholds:{p95:job.latency,errorRate:job.errorRate},summary,stopped:job.stopRequested,
        passed:!job.running && !job.stopRequested && !error && !capped && summary.count>0 && summary.p95<=job.latency && summary.errorRate<=job.errorRate,
        requests:labels.map((name,index)=>({name,...loadSummary(samples.filter(s=>s.index===index),elapsed)})),samples};
}
function loadMetrics(job) {
    const {summary:s,requests,elapsed,samples} = loadReport(job);
    const metric = (label,value)=>box('',hint(label),heading(value));
    const time = n=>n==null?'—':ms(n);
    const bars = Array.from({length:job.seconds},()=>[]);
    for (const sample of samples) bars[Math.min(job.seconds-1,Math.floor(sample.at/1000))].push(sample);
    const chart = box('load-chart',bars.map((group,i)=>{
        const stats = loadSummary(group,1000);
        const bar = span(stats.errors?'bad':'','');
        bar.style.height = Math.min(100,stats.count*5)+'%';
        bar.title = (i+1)+t(' с',' s')+' · '+stats.count+' req · p95 '+time(stats.p95);
        return bar;
    }));
    return [box('pane',box('line wrap report',metric(t('Запросы','Requests'),s.count),metric('RPS',s.rps.toFixed(1)),
        metric(t('Ошибки','Errors'),s.count?s.errorRate.toFixed(1)+'%':'—'),...[50,90,95,99].map(n=>metric('p'+n,time(s['p'+n])))),
        chart,line(span('muted',t('Ответы в секунду','Responses per second')),space(),
            job.running && span('mint',job.load.users+t(' польз.',' users')),span('',(elapsed/1000).toFixed(1)+' / '+job.seconds+t(' с',' s')))),
        ...requests.map(r=>box('line item',span('truncate',r.name),space(),span('muted',r.count+' req'),
            span('', 'p95 '+time(r.p95)),span(r.errors?'red':'mint',r.errors+t(' ош.',' errors'))))];
}
function loadPage(job) {
    const report = loadReport(job);
    const stop = ()=>{job.stopRequested=true;post('cancel',{id:job.load.id});};
    return box('page',title('run-all',t('Нагрузочный тест','Performance Test'),job.collection.name,
        job.running ? button(cancel(),stop,'soft red','debug-stop') : button(t('Изменить запуск','Edit Run'),()=>{job.load=null;render();},'soft','edit'),
        !job.running && button(t('Экспорт отчёта','Export Report'),()=>exportJSON('voyager-performance.json',report),'soft','export')),
        box('line wrap help',!job.running && badge(job.stopRequested?t('Остановлено','Stopped'):job.load.capped?t('Лимит запросов','Request limit'):
            report.passed?t('Проверка пройдена','Passed'):t('Проверка не пройдена','Failed'),report.passed),
            'p95 ≤ '+ms(job.latency)+' · '+t('Ошибки','Errors')+' ≤ '+job.errorRate+'%'),
        job.load.error && hint(job.load.error),box('load-stats',loadMetrics(job)));
}
function runner() {
    if (batch.load) return loadPage(batch);
    const current = batch, m = current.monitor;
    const job = m?.view.startsWith('run') ? m.history[Number(m.view.slice(3))] : current;
    const c = current.collection;
    const runLabel = t('Запустить','Run');
    if (job.started) {
        const ok = job.passed;
        const skipped = job.results.filter(r=>r.skipped).length;
        const elapsed = (job.ended || Date.now()) - job.started;
        const avg = job.duration / (job.results.length || 1);
        const ring = box('ring',el('b','',ok + '/' + job.results.length));
        ring.style.setProperty('--pass',ok / (job.results.length || 1) * 100 + '%');
        const offset = job.running ? Math.max(0,job.results.length - 50) : job.offset;
        const results = job.results.slice(offset,offset+50);
        const show = start => { job.offset = Math.max(0,start); render(); };
        return box('page',title('run-all',job.running ? t('Запуск коллекции','Collection Runner') : t('Результаты запуска','Run Results'),c.name,
            current.running || m?.active ? button(m ? t('Остановить мониторинг','Stop Monitor') : cancel(),() => stopRunner(current),'soft red','debug-stop') :
                button(t('Изменить запуск','Edit Run'),() => { current.started = null; current.monitor = null; render(); },'soft','edit'),
            !job.running && button(t('Экспорт отчёта','Export Report'),() => exportReport(job),'soft','export'),
            !current.running && !m && button(t('Повторить запуск','Run Again'), () => execute(current),'primary','refresh')),
            m && monitorBar(current),
            box('line wrap pane report',ring,box('grow',heading(job.stopRequested ? t('Остановлено','Stopped') : job.results.length + ' / ' + job.total),
                line(span('mint',ok + t(' успешно',' passed')),skipped > 0 && span('muted',skipped+t(' пропущено',' skipped')),
                    span('red',(job.results.length - ok - skipped) + t(' ошибок',' failed')))),
                box('',hint(t('Всего','Total')),heading(ms(elapsed))),box('',hint(t('В среднем','Average')),heading(ms(avg)))),
            !job.running && job.results.length > 50 && line(offset > 0 && button('‹',() => show(offset-50)),
                (offset+1) + '–' + (offset+results.length) + ' / ' + job.results.length,
                offset+results.length < job.results.length && button('›',() => show(offset+50))),
            results.map(result => {
                const bar = el('meter');
                bar.max = job.maxMs;
                bar.value = result.elapsedMs || 0;
                return box('line item wrap',span('small','#' + result.iteration),method(result.r),result.r.name,
                    result.skipped ? span('muted',t('Пропущено','Skipped')) : badge(result.status ?? '—', result.ok),space(),bar,ms(result.elapsedMs),
                    !result.ok && span('red truncate',result.failure));
            }));
    }
    const num = (key,label,min,max) => {
        const n = input(job[key],label,null,'number');
        n.min = min;
        n.max = max;
        n.onchange = () => { job[key] = Math.min(max,Math.max(min,Math.floor(+n.value))); n.value = job[key]; };
        return field(label,n);
    };
    const order = job.entries.map((entry,i) => {
        const move = dir => {
            const j = i + dir;
            if (j < 0 || j >= job.entries.length) return;
            job.entries.splice(i,1);
            job.entries.splice(j,0,entry);
            render();
        };
        return box('line item',tool('arrow-up',t('Вверх','Move Up'),() => move(-1)),tool('arrow-down',t('Вниз','Move Down'),() => move(1)),
            check(entry.on,entry.r.name,v => {entry.on = v;}),method(entry.r),span('truncate',entry.r.name),space(),span('path truncate',address(entry.r)));
    });
    return box('page',title('run-all',t('Запуск коллекции','Collection Runner'),c.name,button(runLabel, () => execute(job),'primary','play')),
        box('fields',field(envLabel(),select(envNames(),job.env,envLabel(),v => {job.env=v;})),num('repeat',t('Повторения','Iterations'),1,job.data.length || 1000),num('delay',t('Пауза, мс','Delay, ms'),0,60000)),
        box('line wrap help',button(t('Данные итераций','Iteration Data'),() => iterationDialog(job),'soft','database'),
            job.data.length > 0 && [badge(job.data.length + t(' строк',' rows'),true),span('truncate', Object.keys(job.data[0]).join(' · ')),
                trash(() => { job.data=[]; job.repeat=1; render(); })]),
        heading(t('Порядок запросов','Run Order')),order,
        el('label','line help',check(job.stop,'Stop',v => {job.stop=v;},true),t('Остановить при первой ошибке','Stop on first failure')),
        performanceSettings(job,num),
        heading(t('Локальный мониторинг','Local Monitoring')),
        hint(t('Первый запуск сразу. Пауза между запусками от 1 до 1440 минут. Работает только в этой вкладке до смены профиля.',
            'Starts now. Waits 1–1440 minutes after each run. Closing this tab or switching profiles stops monitoring.')),
        box('fields',num('interval',t('Интервал, мин','Interval, min'),1,1440),num('count',t('Запуски (2–100)','Runs (2–100)'),2,100),
            button(t('Начать мониторинг','Start Monitor'),() => execute(job,true),'soft','play')));
}
function finishBatch(job) {
    clearTimeout(job.timer);
    job.running = false;
    job.ended = Date.now();
    job.doc = null;
    const m = job.monitor;
    if (m) {
        const {started,ended,passed,duration,total,repeat,delay,maxMs,stopRequested,results} = job;
        m.history.push({started,ended,passed,duration,total,repeat,delay,maxMs,stopRequested,results,offset:0,collection:job.collection});
        if (job.stopRequested || m.history.length >= job.count) m.active = false;
        if (m.active) {
            const delayMs = job.interval * 60000;
            m.next = Date.now() + delayMs;
            m.timer = setTimeout(() => {
                if (job !== batch || !m.active || job.monitor !== m || m.revision !== revision) return;
                m.next = null;
                execute(job,true);
            },delayMs);
        }
    }
    if (page === 'runner' && job === batch) render();
}
function execute(job,monitor = false) {
    if (job !== batch || job.running) return;
    const rows = job.entries.filter(item => item.on);
    if (!rows.length) return notify(t('Выберите запросы','Select requests'));
    if (!state.environments.some(e => e.id === job.env) || collection(job.collection.id) !== job.collection) {
        cancelMonitor();
        if (page === 'runner') render();
        return notify(t('Проверьте коллекцию и окружение','Check the collection and environment'));
    }
    if (monitor && !job.monitor) job.monitor = {active:true,revision,history:[],view:'latest'};
    Object.assign(job,{started:Date.now(),ended:null,running:true,stopRequested:false,total:rows.length * job.repeat,results:[],passed:0,maxMs:1,duration:0,offset:0});
    let cursor = 0, iteration = 0, jumps = 0;
    const next = () => {
        if (batch !== job || job.stopRequested || !job.running) return;
        if (monitor && (!job.monitor.active || job.monitor.revision !== revision ||
            collection(job.collection.id) !== job.collection || !state.environments.some(e => e.id === job.env))) {
            cancelMonitor();
            return finishBatch(job);
        }
        const r = rows[cursor].r;
        job.doc = {r,collectionId:job.collection.id,env:job.env,iteration,iterationCount:job.repeat,iterationData:job.data[iteration] || {},monitor};
        run(job.doc, result => {
            if (batch !== job || !job.running) return;
            // Only jump to a request explicitly selected for this run.
            const target = result.nextRequest;
            cursor++;
            if (target === null) cursor = rows.length;
            else if (target !== undefined) {
                const exact = rows.filter(({r}) => r.id === target || r.sourceId === target);
                const choices = exact.length ? exact : rows.filter(({r}) => r.name === target);
                if (choices.length !== 1 || ++jumps > 50) {
                    const reason = choices.length !== 1 ? t('Цель перехода не найдена или неоднозначна','Missing or ambiguous target') :
                        t('Лимит в 50 переходов за итерацию','Limit of 50 jumps per iteration');
                    result = {...result,ok:false,skipped:false,tests:[...list(result.tests),{ok:false,assertion:reason}]};
                    job.stopRequested = true;
                } else cursor = rows.indexOf(choices[0]);
            }
            const tests = list(result.tests);
            const failed = tests.filter(test => !test.ok);
            const failure = failed.map(test => test.assertion).join(', ') || result.statusText || (result.kind === 'error' ? result.body : '');
            const elapsedMs = Number(result.elapsedMs) || 0;
            job.duration += elapsedMs;
            job.maxMs = Math.max(job.maxMs,elapsedMs);
            if (result.ok && !result.skipped) job.passed++;
            const summary = {name:r.name,method:r.method,protocol:r.protocol};
            job.results.push({r:summary,iteration:iteration+1,ok:result.ok,skipped:result.skipped,status:result.status,elapsedMs,failure:result.ok ? '' : text(failure).slice(0,512),checks:tests.length,failed:failed.length});
            if (!result.ok && job.stop) job.stopRequested = true;
            if (cursor >= rows.length) { iteration++; cursor=0; jumps=0; }
            if (target !== undefined) job.total = job.results.length + (job.repeat - iteration) * rows.length - cursor;
            if (job.stopRequested || iteration >= job.repeat) return finishBatch(job);
            if (page === 'runner') render();
            job.timer = setTimeout(next,job.delay);
        });
    };
    if (page === 'runner') render();
    next();
}

// Read shell quoting only. No expansion, file reads, redirects, or process invocation.
function curlWords(raw) {
    const words = [];
    let quote = '', word = '', started = false;
    for (let i=0; i<raw.length; i++) {
        const ch = raw[i];
        if (!quote && /\s/.test(ch)) {
            if (started) words.push(word);
            started = false;
            word = '';
        } else if (ch === '\\' && quote !== "'") {
            if (raw[i+1] === '\n') { i++; continue; }
            if (raw.slice(i+1,i+3) === '\r\n') { i+=2; continue; }
            if (!quote || /["\\$]/.test(raw[i+1])) {
                if (++i === raw.length) throw new Error(t('Незаконченная команда','Incomplete command'));
                word += raw[i];
            } else word += ch;
            started = true;
        } else if (ch === quote) quote = '';
        else if (!quote && (ch === '"' || ch === "'")) { quote = ch; started = true; }
        else { word += ch; started = true; }
    }
    if (quote) throw new Error(t('Закройте кавычки','Unclosed quote'));
    if (started) words.push(word);
    return words;
}
function fromCurl(raw) {
    const args = curlWords(raw);
    const r = request();
    r.bodyType = 'raw';
    let method, url, asQuery = false, json = false;
    const data = [], params = [];
    const fail = () => { throw new Error(t('Проверьте команду cURL','Check the cURL command')); };
    if (args[0]?.toLowerCase() !== 'curl') fail();
    for (let i=1;i<args.length;i++) {
        let key = args[i];
        if (['--location','--silent','--show-error','--compressed','--include','--verbose','--fail','--http1.1','--http2'].includes(key)) continue;
        if (/^-[LsSivfGI]+$/.test(key)) {
            if (key.includes('G')) asQuery = true;
            if (key.includes('I')) method = 'HEAD';
            continue;
        }
        if (key === '-G' || key === '--get') { asQuery = true; continue; }
        if (key === '-I' || key === '--head') { method = 'HEAD'; continue; }
        if (!key.startsWith('-')) {
            if (url) fail();
            url = key;
            continue;
        }
        let value;
        const split = key.startsWith('--') ? key.indexOf('=') : 2;
        if (split > 0 && split < key.length) {
            value = key.slice(split + Number(key.startsWith('--')));
            key = key.slice(0,split);
        } else value = args[++i];
        if (value === undefined) fail();
        if (key === '-X' || key === '--request') method = value.toUpperCase();
        else if (key === '--url') { if (url) fail(); url = value; }
        else if (key === '-H' || key === '--header') {
            const j = value.indexOf(':');
            if (j <= 0) fail();
            r.headers.push(pair(value.slice(0,j),value.slice(j+1).trim()));
        } else if (key === '--user' || key === '-u') {
            const j = value.indexOf(':');
            if (j < 0) fail();
            r.auth = {type:'basic',username:value.slice(0,j),token:value.slice(j+1)};
        } else if (key === '--oauth2-bearer') r.auth = {type:'bearer',token:value};
        else if (key === '-A' || key === '--user-agent') r.headers.push(pair('User-Agent',value));
        else if (key === '-b' || key === '--cookie') {
            if (!value.includes('=')) fail();
            r.headers.push(pair('Cookie',value));
        } else if (key === '--max-time' || key === '-m') {
            if (!(+value > 0 && +value <= 300)) fail();
            r.timeoutMs = Math.ceil(+value * 1000);
        } else if (['-F','--form','--form-string'].includes(key)) {
            const j = value.indexOf('=');
            if (j <= 0) fail();
            const file = key !== '--form-string' && /^[@<]/.test(value.slice(j+1));
            r.form.push({...pair(value.slice(0,j),file ? '' : value.slice(j+1)),file});
        } else if (key === '--data-urlencode' || key === '--url-query') {
            const j = value.indexOf('=');
            if (j <= 0) fail();
            const k = value.slice(0,j), v = value.slice(j+1);
            if (key === '--url-query') params.push(pair(k,v));
            else data.push(stringifyParams([[k,v]]));
        } else if (['-d','--data','--data-ascii','--data-raw','--data-binary','--json'].includes(key)) {
            if (key !== '--data-raw' && value.startsWith('@')) throw new Error(t('Прикрепите файл вручную.','Attach the file manually.'));
            data.push(value);
            json ||= key === '--json';
        } else throw new Error(t('Неизвестный параметр cURL ','Unsupported cURL option ') + key);
    }
    if (!url || (method && !commands.includes(method)) || (r.form.length && data.length)) fail();
    setAddress(r,url);
    r.params.push(...params);
    if (asQuery) r.params.push(...Array.from(new URLSearchParams(data.join('&')),([k,v]) => pair(k,v)));
    else if (data.length) {
        const content = r.headers.find(h => h.key.toLowerCase() === 'content-type');
        r.body = data.join(json ? '' : '&');
        if (json || content?.value.includes('application/json')) r.bodyType = 'json';
        if (json && !r.headers.some(h => h.key.toLowerCase() === 'accept')) r.headers.push(pair('Accept','application/json'));
        if (!content && !json) r.headers.push(pair('Content-Type','application/x-www-form-urlencoded'));
    }
    if (r.form.length) r.bodyType = 'multipart';
    r.method = method || (r.form.length || (!asQuery && data.length) ? 'POST' : 'GET');
    return r;
}

const importValue = v => v == null ? '' : typeof v === 'string' ? v : JSON.stringify(v);
const description = d => text(d?.content ?? d);
const parseRows = rows => list(rows).map(row => ({
    ...pair(text(row.key),importValue(row.value),description(row.description)),on:row.on !== false && row.enabled !== false && !row.disabled, file:row.file === true || row.type === 'file'
}));
function requestFolders(c,r) {
    if (!r.folderId || !c?.folders?.length) return [];
    const folders = new Map(c.folders.map(f=>[f.id,f]));
    const chain = [];
    for (let id=r.folderId; id;) {
        const f = folders.get(id);
        if (!f || chain.length >= 20) return [];
        chain.unshift(f);
        id = f.parentId;
    }
    // Saving a request under another path must detach it from its old credentials.
    return chain.map(f=>f.name).join('/') === r.folder ? chain : [];
}
function assignFolder(c,r) {
    if (requestFolders(c,r).length) return;
    if (r.folderId) delete r.order;
    delete r.folderId;
    if (!r.folder || !c.folders?.length) return;
    const paths = new Map(), matches = [];
    for (const f of c.folders) {
        const path = f.parentId ? paths.get(f.parentId)+'/'+f.name : f.name;
        paths.set(f.id,path);
        if (path === r.folder) matches.push(f.id);
    }
    // Never guess which same-named sibling should supply authorization.
    if (matches.length === 1) r.folderId = matches[0];
}
function pathAddress(r,apply) {
    if (!r.pathVariables?.length) return address(r);
    const vars = new Map(r.pathVariables.filter(named).map(row=>[row.key,row.value]));
    const url = r.url.replace(/\/:([\w.-]+)(?=\/|#|$)/g,(part,key) => {
        if (!vars.has(key)) return part;
        const value = vars.get(key);
        if (value === '') throw new Error(t('Не задан параметр пути ','Missing path parameter ') + key);
        const resolved = apply(value);
        return '/' + (reference(resolved) ? resolved : encodeURIComponent(resolved));
    });
    return address({...r,url});
}
function itemMetadata(item) {
    const meta = {};
    if (text(item.sourceId)) meta.sourceId = item.sourceId.slice(0,512);
    if (text(item.description)) meta.description = item.description;
    if (Number.isSafeInteger(item.order) && item.order >= 0) meta.order = item.order;
    if (list(item.disabledEvents).length) meta.disabledEvents = item.disabledEvents
        .filter(e=>['prerequest','test'].includes(e?.listen) && text(e.source))
        .map(e=>({listen:e.listen,source:e.source}));
    return meta;
}
function collectionMetadata(c) {
    const meta = itemMetadata(c);
    if (list(c.folders).length) meta.folders = c.folders.map(f=>({
        ...itemMetadata(f),id:f.id,parentId:f.parentId,name:f.name,auth:safeAuth(f.auth),
        preScript:text(f.preScript),postScript:text(f.postScript)
    }));
    return meta;
}
function responseExample(example) {
    const header = parseRows(example.header).filter(h=>h.key && !protectedName.test(h.key) && !protectedText.test(h.value));
    const body = text(example.body);
    const value = {
        name:text(example.name),code:example.code,status:text(example.status),
        header,body:protectedText.test(body) ? '' : body
    };
    if (text(example.id)) value.id = example.id.slice(0,512);
    if (text(example._postman_previewlanguage)) value._postman_previewlanguage = example._postman_previewlanguage;
    if (example.originalRequest) {
        // Never keep a raw imported request: it can contain headers, file paths or credentials.
        const source = example.originalRequest;
        const r = readPostmanRequest({requests:[]},source,'','');
        value.originalRequest = writePostmanRequest(safeRequest(r));
    }
    return value;
}
function requestMetadata(r) {
    const meta = itemMetadata(r);
    if (text(r.folderId)) meta.folderId = r.folderId;
    if (list(r.pathVariables).length) meta.pathVariables = parseRows(r.pathVariables).map(row=>({...row,value:cleanValue(row.key,row.value)}));
    if (list(r.examples).length) meta.examples = r.examples.filter(e=>Number.isInteger(e?.code) && e.code>=100 && e.code<=599).map(responseExample);
    if (['text','json','javascript','html','xml'].includes(r.rawLanguage)) meta.rawLanguage = r.rawLanguage;
    return meta;
}
function importedVariables(entries) {
    const variables = [];
    for (const row of list(entries)) {
        const key = text(row?.key || row?.id || row);
        if (!key) continue;
        const value = importValue(row.value);
        const secret = row.type === 'secret' || protectedName.test(key) || protectedText.test(value);
        const v = {key, value:secret ? '' : value,type:secret ? 'secret' : ['url','number'].includes(row.type) ? row.type : 'string'};
        if (row.enabled === false || row.disabled || row.on === false) v.on = false;
        variables.push(v);
    }
    return variables;
}
function importEnvironment(name,entries) {
    const env = {id:uid(),name,variables:importedVariables(entries)};
    state.environments.push(env);
    return env;
}
function exportEnvironment(env) {
    const include = check(false,t('Включить значения','Include values'));
    const scope = select({environment:env.name,globals:t('Глобальные переменные','Global Variables')},'environment',t('Область','Scope'));
    modal(t('Экспорт окружения','Export Environment'),[
        field(scope.title,scope),el('label','line',include,include.title),
        hint(t('По умолчанию сохраняются только имена. Секреты и значения сеанса исключаются.',
            'Only names are included by default. Secrets and session values are excluded.'))
    ],t('Экспортировать','Export'),()=>{
        const globals = scope.value === 'globals';
        const values = scrubVariables(globals ? state.globals : env.variables).map(v=>({
            key:v.key,value:include.checked ? v.value : '',enabled:enabled(v),type:v.type === 'secret' ? 'secret' : 'default'
        }));
        return exportJSON('voyager.postman_'+scope.value+'.json',{name:globals ? 'Globals' : env.name,_postman_variable_scope:scope.value,values});
    });
}
function importRequest(c,name,method,url,folder,protocol='http') {
    if (c.requests.length >= 500) throw new Error(t('Не более 500 запросов','Limit of 500 requests'));
    const m = text(method || 'GET').toUpperCase();
    if (!Object.hasOwn(protocols,protocol) || (methods[protocol] && !methods[protocol].includes(m))) throw new Error(t('Неизвестный метод','Unsupported method'));
    const r = request(protocol,'', text(name) || m);
    setAddress(r,text(url));
    r.method = m;
    r.folder = text(folder);
    c.requests.push(r);
    return r;
}
function importAuth(auth) {
    const kind = text(auth?.type);
    if (!kind || kind === 'inherit') return {type:'inherit'};
    if (['bearer','apikey'].includes(kind) && auth['x-orbit-jwt']?.type === 'jwt') return safeAuth(auth['x-orbit-jwt']);
    const field = key=>list(auth[kind]).find(e => e?.key === key)?.value;
    if (kind === 'apikey') {
        return {type:'key',header:text(field('key')),placement:field('in') === 'query' ? 'query' : 'header'};
    }
    // Imported collections cannot select a named key from the receiving profile.
    if (['bearer','basic','key','oauth','aws','digest','jwt','oauth1','hawk','edgegrid'].includes(kind)) {
        const algorithm = text(auth.algorithm || field(kind==='oauth1' ? 'signatureMethod' : 'algorithm'));
        return safeAuth({...auth,algorithm,connection:''});
    }
    if (kind === 'awsv4') return {type:'aws'};
    if (kind === 'oauth2') return {type:'oauth'};
    return {type:'none'};
}
function importEvents(owner,events) {
    // Disabled source from Postman stays separate even when active scripts receive consent.
    for (const event of list(events)) {
        if (!['prerequest','test'].includes(event?.listen)) continue;
        const exec = event.script?.exec;
        const source = Array.isArray(exec) ? exec.map(text).join('\n') : text(exec);
        if (!source) continue;
        if (event.disabled && !event['x-orbit-disabled']) {
            (owner.disabledEvents ||= []).push({listen:event.listen,source});
            continue;
        }
        const key = event.listen === 'prerequest' ? 'preScript' : 'postScript';
        owner[key] = owner[key] ? owner[key] + '\n' + source : source;
    }
}
function postmanAddress(url) {
    if (typeof url === 'string') return url;
    if (url?.raw) return text(url.raw);
    const join = (v,sep) => Array.isArray(v) ? v.map(o => text(o?.value ?? o)).join(sep) : text(v);
    return (url?.protocol ? url.protocol + '://' : '') + join(url?.host,'.') + (url?.port ? ':' + url.port : '') +
        (url?.path ? '/' + join(url.path,'/').replace(/^\//,'') : '');
}
function postmanBody(r,body) {
    r.bodyType = 'raw';
    if (!body || body.disabled) return;
    if (body.mode === 'graphql') {
        r.protocol = 'graphql';
        r.body = text(body.graphql?.query);
        r.options.variables = importValue(body.graphql?.variables);
    } else if (body.mode === 'formdata' || body.mode === 'urlencoded') {
        r.bodyType = body.mode === 'formdata' ? 'multipart' : 'form';
        r.form = parseRows(body[body.mode]);
    } else if (body.mode === 'file') r.bodyType = 'base64';
    else {
        r.body = text(body.raw);
        r.rawLanguage = text(body.options?.raw?.language);
        if (body.options?.raw?.language === 'json' || r.headers.some(h => /^content-type$/i.test(h.key) && h.value.includes('json'))) r.bodyType = 'json';
    }
}
function readPostmanRequest(c,req,name,folder) {
    const url = req.url || req;
    const r = importRequest(c,name,req.method,postmanAddress(url),folder);
    r.description = description(req.description);
    r.pathVariables = parseRows(url.variable);
    const defined = new Set(r.pathVariables.map(row=>row.key));
    for (const [,key] of r.url.matchAll(/\/:([\w.-]+)(?=\/|#|$)/g)) {
        if (!defined.has(key)) r.pathVariables.push(pair(key,'{{'+key+'}}'));
        defined.add(key);
    }
    if (Array.isArray(url.query)) r.params = parseRows(url.query);
    r.headers = typeof req.header === 'string' ? req.header.split(/\r?\n/).filter(h => h.includes(':')).map(h => pair(h.slice(0,h.indexOf(':')),h.slice(h.indexOf(':')+1).trim())) : parseRows(req.header);
    r.auth = importAuth(req.auth);
    postmanBody(r,req.body);
    return r;
}
function importPostman(c,data,variables) {
    c.description = description(data.info?.description);
    c.sourceId = text(data.info?._postman_id);
    c.auth = data.auth ? importAuth(data.auth) : {type:'none'};
    importEvents(c,data.event);
    variables.push(...list(data.variable));
    c.folders = [];
    let remaining = 2 * 1024 * 1024;
    function walk(items,path=[],parentId='') {
        if (path.length > 20) throw new Error(t('Слишком много вложенных папок','Folder nesting limit exceeded'));
        for (const [order,item] of items.entries()) {
            if (Array.isArray(item?.item)) {
                if (c.folders.length >= 500) throw new Error(t('Не более 500 папок','Limit of 500 folders'));
                const f = {id:uid(),sourceId:text(item.id),parentId,order,name:text(item.name),
                    description:description(item.description),auth:importAuth(item.auth)};
                importEvents(f,item.event);
                c.folders.push(f);
                walk(item.item,[...path,f.name],f.id);
                continue;
            }
            const req = item?.request;
            if (!req) continue;
            const r = readPostmanRequest(c,req,item.name,path.join('/'));
            r.order = order;
            r.folderId = parentId;
            r.description ||= description(item.description);
            r.sourceId = text(item.id);
            importEvents(r,item.event);
            r.examples = list(item.response);
            remaining -= size(JSON.stringify(r));
            if (remaining < 0) throw new Error(t('Коллекция слишком велика','Collection is too large'));
        }
    }
    walk(data.item);
}

function importOpenApi(c,spec,variables) {
    // Resolve only in-document JSON Pointers. Imported schemas never trigger network or file reads.
    function deref(value) {
        const seen = new Set();
        while (value?.$ref) {
            const ref = text(value.$ref);
            if (!ref.startsWith('#/')) throw new Error(t('Поддерживаются только внутренние ссылки $ref.','Only local $ref pointers are supported.'));
            if (seen.has(ref)) return {};
            seen.add(ref);
            value = spec;
            for (const part of ref.slice(2).split('/')) {
                const key = decodeURIComponent(part).replaceAll('~1','/').replaceAll('~0','~');
                if (!value || !Object.hasOwn(value,key)) throw new Error(t('Неверная ссылка $ref','Unresolved $ref'));
                value = value[key];
            }
        }
        return value || {};
    }
    const example = value => value.example ?? value.default ?? list(value.enum)[0] ??
        (Array.isArray(value.examples) ? value.examples[0] : deref(Object.values(value.examples || {})[0]).value);
    let remaining = 2 * 1024 * 1024, sampleBudget = 5000;
    function sample(schema,depth=0) {
        if (depth > 10) return null;
        if (--sampleBudget < 0) throw new Error(t('Схема слишком велика','Schema is too large'));
        const obj = deref(schema);
        const value = example(obj);
        if (value !== undefined) {
            sampleBudget -= Math.floor(size(JSON.stringify(value)) / 1024);
            if (sampleBudget < 0) throw new Error(t('Схема слишком велика','Schema is too large'));
            return value;
        }
        if (obj.oneOf || obj.anyOf) return sample((obj.oneOf || obj.anyOf)[0],depth+1);
        if (obj.allOf) return Object.fromEntries(list(obj.allOf).flatMap(entry => Object.entries(sample(entry,depth+1) || {})));
        if (obj.type === 'array') return [sample(obj.items,depth+1)];
        if (obj.properties) return Object.fromEntries(Object.entries(obj.properties).filter(([,v]) => !deref(v).readOnly)
            .map(([k,v]) => [k,protectedName.test(k) ? '' : sample(v,depth+1)]));
        return obj.type === 'boolean' ? false : ['integer','number'].includes(obj.type) ? 0 : '';
    }
    const template = url => url.replace(/(?<!\{)\{([\w.-]+)\}(?!\})/g,'{{$1}}');
    function serverUrl(server) {
        for (const [key,v] of Object.entries(server?.variables || {})) variables.push({key,value:v.default});
        let url = text(server?.url);
        if (!url && spec.host) url = (spec.schemes?.[0] || 'https') + '://' + spec.host + text(spec.basePath);
        if (!url || url.startsWith('/')) {
            variables.push({key:'base_url',type:'url'});
            url = '{{base_url}}' + url;
        }
        return template(url.replace(/\/$/,''));
    }
    function security(r,security) {
        for (const requirement of list(security)) {
            for (const key of Object.keys(requirement)) {
                const scheme = deref(spec.components?.securitySchemes?.[key] || spec.securityDefinitions?.[key]);
                if (scheme.type === 'apiKey') {
                    if (scheme.in === 'query') r.params.push(pair(text(scheme.name),''));
                    else if (scheme.in === 'header') r.auth = {type:'key',header:text(scheme.name)};
                    else r.headers.push(pair('Cookie',''));
                } else if (scheme.type === 'oauth2') r.auth = {type:'oauth'};
                else if (scheme.type === 'basic' || scheme.scheme === 'basic') r.auth = {type:'basic'};
                else if (scheme.scheme === 'bearer') r.auth = {type:'bearer'};
            }
            break;
        }
    }
    c.description = description(spec.info?.description);
    for (const [path,pathItem] of Object.entries(spec.paths || {})) {
        const ops = deref(pathItem);
        for (const [key,op] of Object.entries(ops)) {
            if (!commands.includes(key.toUpperCase())) continue;
            const server = op.servers?.[0] || ops.servers?.[0] || spec.servers?.[0];
            const base = serverUrl(server);
            const r = importRequest(c,op.summary || op.operationId || path,key,base + template(path),op.tags?.[0]);
            const params = new Map();
            for (const raw of [...list(ops.parameters),...list(op.parameters)]) {
                const p = deref(raw);
                params.set(p.in + ':' + p.name,p);
            }
            for (const p of params.values()) {
                const schema = deref(p.schema);
                const value = example(p) ?? example(schema);
                const row = {...pair(text(p.name),importValue(value),description(p.description)),on:!!p.required || value !== undefined};
                if (p.in === 'query') r.params.push(row);
                if (p.in === 'header') r.headers.push(row);
                if (p.in === 'cookie') r.headers.push(pair('Cookie','',p.name));
                if (p.in === 'path') variables.push(row);
                if (p.in === 'body') r.body = JSON.stringify(value ?? sample(schema),null,2);
                if (p.in === 'formData') {
                    r.bodyType = (op.consumes || spec.consumes || []).includes('multipart/form-data') ? 'multipart' : 'form';
                    r.form.push({...row,file:p.type === 'file'});
                }
            }
            const content = deref(op.requestBody).content || {};
            const mime = Object.keys(content).find(k => k === 'application/json') || Object.keys(content)[0];
            if (mime) {
                const media = content[mime];
                const schema = deref(media.schema);
                const value = example(media) ?? sample(schema);
                if (mime === 'multipart/form-data' || mime === 'application/x-www-form-urlencoded') {
                    r.bodyType = mime.startsWith('multipart') ? 'multipart' : 'form';
                    for (const [k,v] of Object.entries(value || {})) {
                        r.form.push({...pair(k,importValue(v)),file:deref(schema.properties?.[k]).format === 'binary'});
                    }
                } else {
                    r.bodyType = mime.includes('json') ? 'json' : 'raw';
                    r.body = r.bodyType === 'json' ? JSON.stringify(value,null,2) : importValue(value);
                    r.headers.push(pair('Content-Type',mime));
                }
            }
            security(r,op.security ?? spec.security);
            remaining -= size(JSON.stringify(r));
            if (remaining < 0) throw new Error(t('Коллекция слишком велика','Collection is too large'));
        }
    }
}
function importOrbit(c,data,variables,examples) {
    Object.assign(c,itemMetadata(data));
    c.description = text(data.description);
    if (data.auth) c.auth = importAuth(data.auth);
    c.preScript = text(data.preScript);
    c.postScript = text(data.postScript);
    variables.push(...list(data.variables));
    const folders = new Map();
    c.folders = [];
    const saved = new Map();
    for (const ex of list(examples)) {
        if (!text(ex?.id) || !Number.isInteger(ex.status)) continue;
        if (!saved.has(ex.id)) saved.set(ex.id,[]);
        saved.get(ex.id).push({name:String(ex.status),code:ex.status,body:text(ex.body)});
    }
    for (const f of list(data.folders)) {
        const parent = folders.get(f.parentId);
        const depth = (parent?.depth || 0) + 1;
        if (!text(f.id) || folders.has(f.id) || (f.parentId && !parent) || depth > 20 || folders.size >= 500) {
            throw new Error(t('Неверная структура папок','Invalid folder hierarchy'));
        }
        const id = uid();
        folders.set(f.id,{id,depth});
        c.folders.push({...itemMetadata(f),id,parentId:parent?.id || '',name:text(f.name),auth:importAuth(f.auth),
            preScript:text(f.preScript),postScript:text(f.postScript)});
    }
    for (const item of data.requests) {
        if (item.folderId && !folders.has(item.folderId)) throw new Error(t('Неверная папка запроса','Invalid request folder'));
        const r = importRequest(c,item.name,item.method,item.url,item.folder,item.protocol);
        Object.assign(r,requestMetadata(item));
        r.folderId = folders.get(item.folderId)?.id || '';
        if (r.folderId && !requestFolders(c,r).length) throw new Error(t('Неверный путь папки запроса','Invalid request folder path'));
        if (saved.has(item.id)) {
            (r.examples ||= []).push(...saved.get(item.id));
            saved.delete(item.id);
        }
        r.headers = parseRows(item.headers);
        r.body = text(item.body);
        r.params.push(...parseRows(item.params));
        r.form = parseRows(item.form);
        if (['json','raw','base64','form','multipart'].includes(item.bodyType)) r.bodyType = item.bodyType;
        r.tests = list(item.tests).map(test => ({ target:text(test.target),path:text(test.path),expected:text(test.expected),op:text(test.op),on:test.on !== false }));
        for (const k of fields[r.protocol]) {
            const value = item.options?.[k];
            if (['string','number','boolean'].includes(typeof value) && !sessionOnly.has(k)) r.options[k] = value;
        }
        r.auth = importAuth(item.auth);
        r.preScript = text(item.preScript);
        r.postScript = text(item.postScript);
        if (Number.isInteger(item.timeoutMs) && item.timeoutMs > 0 && item.timeoutMs <= 300000) r.timeoutMs = item.timeoutMs;
    }
}
// HAR input is a recording, not an instruction to issue a request. Discard
// browser credentials, cookies and arbitrary headers even with payloads enabled.
function importArchive(c,log,includeData) {
    c.name = 'HAR · ' + (text(log.creator?.name).trim().slice(0,64) || t('Трафик','Traffic'));
    for (const entry of log.entries) {
        const req = entry?.request;
        if (!commands.includes(req?.method) || !text(req.url)) continue;
        let url;
        try { url = new URL(req.url); } catch { continue; }
        if (!['http:','https:'].includes(url.protocol)) continue;
        const r = request('http','',req.method+' '+url.pathname);
        r.auth = {type:'none'};
        r.method = req.method;
        r.folder = url.host;
        r.url = url.origin + url.pathname;
        r.params = Array.from(url.searchParams,([k,v])=>pair(k,includeData?cleanValue(k,v):''));
        const allowed = h=>/^accept(-language)?$|^content-type$/i.test(h?.name) &&
            typeof h.value==='string' && !/[\r\n]/.test(h.value) && !protectedText.test(h.value);
        r.headers = list(req.headers).filter(allowed).map(h=>pair(h.name,h.value));
        const post = req.postData;
        const mime = text(post?.mimeType).split(';')[0].trim().toLowerCase();
        if (includeData && post && /^(?:application\/(?:[\w.+-]*json|xml|x-www-form-urlencoded)|text\/[\w.+-]+)$/.test(mime)) {
            if (mime==='application/x-www-form-urlencoded') {
                r.bodyType='form';
                const fields = list(post.params).length ? post.params.filter(p=>text(p?.name) && !p.fileName).map(p=>[p.name,text(p.value)]) :
                    Array.from(new URLSearchParams(text(post.text)));
                r.form=fields.map(([k,v])=>pair(k,cleanValue(k,v)));
            } else {
                r.bodyType=mime.endsWith('json')?'json':'raw';
                r.body=protectedText.test(text(post.text))?'':text(post.text);
            }
            if (!r.headers.some(h=>h.key.toLowerCase()==='content-type')) r.headers.push(pair('Content-Type',mime));
        }
        const res = entry.response;
        if (includeData && Number.isInteger(res?.status) && res.status>=200 && res.status<=599 &&
            !res.content?.encoding && typeof res.content?.text==='string' && !protectedText.test(res.content.text)) {
            const header = list(res.headers).filter(allowed).map(h=>pair(h.name,h.value));
            r.examples=[{name:'HAR '+res.status,code:res.status,status:'',header,body:res.content.text}];
        }
        c.requests.push(r);
        if (c.requests.length>500) throw Error(t('Разделите HAR на части до 500 запросов.','Split the HAR into files of up to 500 requests.'));
    }
    if (!c.requests.length) throw Error(t('В HAR нет подходящих HTTP-запросов.','No supported HTTP requests found in HAR.'));
}
function importData(parsed,includeData=false) {
    if (!parsed || typeof parsed !== 'object') throw new Error(t('Неверный формат','Invalid format'));
    const data = parsed.collection || parsed;
    const c = library(text(data.info?.name || data.info?.title || data.name) || 'Voyager');
    const vars = [];
    if (Array.isArray(data.log?.entries)) importArchive(c,data.log,includeData);
    else if (data.openapi || data.swagger) importOpenApi(c,data,vars);
    else if (Array.isArray(data.item)) importPostman(c,data,vars);
    else if (Array.isArray(data.requests)) importOrbit(c,data,vars,parsed.examples);
    else if (data._postman_variable_scope === 'globals' && Array.isArray(data.values)) {
        // Never allow an imported file to replace existing global values.
        const keys = new Set(state.globals.map(v=>v.key));
        const rows = importedVariables(data.values);
        const added = new Map(rows.filter(v=>!keys.has(v.key)).map(v=>[v.key,v]));
        state.globals.push(...added.values());
        runtimeScopes.delete('globals');
        saveState();
        navigate('environments');
        return notify(t('Добавлено глобальных переменных ','Global variables added ') + added.size + ' / ' + rows.length);
    } else if (Array.isArray(data.values) || Array.isArray(data.variables) || data._postman_variable_scope === 'environment') {
        const env = importEnvironment(c.name,data.values || data.variables);
        state.environment = env.id;
        saveState();
        return navigate('environments');
    } else throw new Error(t('Нужны Voyager, Postman или OpenAPI.','Expected Voyager, Postman or OpenAPI.'));
    c.variables = [...new Map(importedVariables(vars).map(v => [v.key,v])).values()];
    const sanitized = safeCollection(c);
    state.collections.push(sanitized);
    saveState();
    navigate('collection',sanitized);
}
function importDialog() {
    const editor = input('', t('Из буфера','Paste JSON, YAML or cURL'), null,'area',t('Вставьте JSON, YAML или cURL','Paste JSON, YAML or cURL'));
    const payload = check(false,t('Включить данные HAR','Include HAR payloads'));
    const disclosure = el('label','line help',payload,t('HAR — включить значения параметров, текстовые тела и примеры ответов. Проверьте файл на секреты.','HAR only · Include query values, text bodies and examples. Check for secrets first.'));
    const refresh = () => {
        payload.checked = false;
        disclosure.hidden = !/"log"\s*:/.test(editor.value);
    };
    editor.addEventListener('input',refresh);
    refresh();
    const read = async file => { editor.value = await file.text(); refresh(); };
    const drop = box('drop',icon('cloud-download',38),heading(t('Перетащите файл сюда','Drop a File Here')),
        hint('Voyager · Postman 2.1 · OpenAPI JSON / YAML · HAR · cURL'),
        hint(t('Коллекции, окружения и глобальные переменные. Существующие глобальные значения сохраняются. Скрипты будут выключены.',
            'Collections, environments and globals. Existing globals are kept. Imported scripts stay disabled.')),
        button(t('Выбрать файл','Choose File'),() => pickFile(read),'soft','folder-opened'));
    drop.ondragover = event => event.preventDefault();
    drop.ondrop = event => {event.preventDefault(); readFile(event.dataTransfer.files[0],read);};
    modal(t('Импорт','Import'),[drop,field(editor.title,editor),disclosure], t('Импортировать','Import'), () => {
        const raw = editor.value.trim();
        if (!raw || size(raw) > 512*1024) throw new Error(t('Укажите данные до 512 КиБ.','Provide up to 512 KiB of input.'));
        if (/^curl\s/i.test(raw)) return openRequest(fromCurl(raw),null,true);
        if (raw.startsWith('{') || raw.startsWith('[')) return importData(JSON.parse(raw),payload.checked);
        const id = uid();
        const submit = dialog.querySelector('.primary');
        submit.disabled = true;
        const cleanup = () => {
            window.removeEventListener('message',onMessage);
            dialog.removeEventListener('close',cleanup);
        };
        const onMessage = event => {
            const message = event.data;
            if (message?.id !== id || !['yaml','error'].includes(message.kind)) return;
            cleanup();
            if (!editor.isConnected) return;
            submit.disabled = false;
            try {
                if (message.error || message.kind === 'error') throw new Error(message.error || message.body);
                importData(message.data);
                closeDialog();
            } catch (e) { dialog.querySelector('.error').textContent = e.message; }
        };
        window.addEventListener('message',onMessage);
        dialog.addEventListener('close',cleanup);
        post('parseYaml',{id,body:raw});
        return false;
    });
}

function postmanAuth(auth) {
    if (!auth || auth.type === 'inherit') return undefined;
    const type = ({none:'noauth',key:'apikey',oauth:'oauth2',aws:'awsv4'})[auth.type] || auth.type;
    const attr = (key,value) => ({key,value,type:'string'});
    // The v2.1 schema has no JWT type. Other clients can supply a pre-signed token.
    if (type === 'jwt') return {...postmanAuth(auth.placement === 'query' ? {type:'key',placement:'query',header:auth.header || 'token'} : {type:'bearer'}),
        'x-orbit-jwt':safeAuth(auth)};
    if (type === 'apikey') return {type,apikey:[attr('key',auth.header || 'X-API-Key'),attr('value','{{api_key}}'),attr('in',auth.placement === 'query' ? 'query' : 'header')]};
    if (type === 'bearer') return {type,bearer:[attr('token','{{token}}')]};
    if (type === 'basic' || type === 'digest') return {type,[type]:[attr('username','{{username}}'),attr('password','{{password}}'),
        ...(auth.algorithm ? [attr('algorithm',auth.algorithm)] : [])]};
    if (auth.algorithm && ['hawk','oauth1'].includes(type)) return {type,[type]:[attr(type==='oauth1'?'signatureMethod':'algorithm',auth.algorithm)]};
    return {type};
}
const postmanRows = entries => entries.map(row => ({key:row.key,value:row.value,description:row.description,disabled:!enabled(row)}));
function writePostmanRequest(r) {
    const match = r.url.match(/^(?:([\w+.-]+):\/\/)?([^/?#]+)(?:\/([^?#]*))?/);
    const url = {raw:address(r),query:postmanRows(r.params)};
    if (r.pathVariables) url.variable = postmanRows(r.pathVariables);
    if (match) {
        if (match[1]) url.protocol = match[1];
        const authority = match[2].match(/^(.*?)(?::(\d+|\{\{[\w.-]+\}\}))?$/);
        url.host = [authority[1]];
        if (authority[2]) url.port = authority[2];
        if (match[3]) url.path = match[3].split('/');
    }
    const req = {method:r.method,header:postmanRows(r.headers),url,auth:postmanAuth(r.auth),description:r.description};
    if (r.protocol === 'graphql') req.body = {mode:'graphql',graphql:{query:r.body,variables:r.options.variables || ''}};
    else if (r.bodyType === 'form') req.body = {mode:'urlencoded',urlencoded:postmanRows(r.form)};
    else if (r.bodyType === 'multipart') req.body = {mode:'formdata',formdata:postmanRows(r.form).map((row,i) =>
        r.form[i].file ? {...row,type:'file',src:null} : {...row,type:'text'})};
    else if (r.bodyType === 'base64') req.body = {mode:'file',file:{src:null}};
    else if (r.body) req.body = {mode:'raw',raw:r.body,options:{raw:{language:r.bodyType === 'json' ? 'json' : r.rawLanguage || 'text'}}};
    return req;
}
function postmanExport(c,variables,examples,includeScripts = false) {
    const events = owner => {
        if (!includeScripts) return;
        const scripts = [['prerequest',owner.preScript],['test',owner.postScript]].filter(([,source]) => source)
            .map(([listen,source]) => ({listen,source,orbit:true}));
        scripts.push(...list(owner.disabledEvents));
        if (!scripts.length) return;
        return scripts.map(({listen,source,orbit}) => ({listen,disabled:true,'x-orbit-disabled':orbit,
            script:{type:'text/javascript',exec:source.split('\n')}}));
    };
    const data = {
        info:{_postman_id:c.sourceId,name:c.name,description:c.description,schema:'https://schema.getpostman.com/json/collection/v2.1.0/collection.json'},
        auth:postmanAuth(c.auth),event:events(c),variable:[
            ...c.variables.map(v => ({key:v.key,value:v.value,type:'string',disabled:!enabled(v)})),
            ...variables.filter(key => !c.variables.some(v => v.key === key)).map(key => ({key,value:'',type:'string'}))
        ]
    };
    const convert = ({folder,children,request:r}) => {
        if (folder) return {id:folder.sourceId,name:folder.name,description:folder.description,
            auth:postmanAuth(folder.auth),event:events(folder),item:children.map(convert)};
        const req = writePostmanRequest(r);
        const response = list(r.examples).map(ex=>({...ex,header:postmanRows(ex.header)}));
        response.push(...examples.filter(h => h.id === r.id).map(h => ({name:String(h.status),code:h.status,body:h.body,header:[]})));
        return {id:r.sourceId || r.id,name:r.name,request:req,response,event:events(r)};
    };
    data.item = grouped(c).map(convert);
    return data;
}
function exportJSON(name,data) {
    let body = JSON.stringify(data,null,2);
    const tooBig = () => size(JSON.stringify({action:'export',name,body})) > 800 * 1024;
    if (tooBig()) body = JSON.stringify(data);
    if (tooBig()) {
        const msg = t('Файл превышает лимит экспорта 800 КиБ.','File exceeds the 800 KiB export limit.');
        if (dialog.open) throw new Error(msg);
        notify(msg);
        return false;
    }
    post('export',{name,body});
}
function exportDialog(c) {
    const includeVars = check(true,'Variables');
    const includeExamples = check(false,'Examples');
    const includeScripts = check(false,t('Включить скрипты в файл','Include scripts in file'));
    const format = select({orbit:'Voyager JSON',postman:'Postman v2.1'},'orbit',t('Формат','Format'));
    const warning = box('',hint(t('Экспорт HTTP и GraphQL. Скрипты помечаются как выключенные. Перед запуском проверьте, как их обработал другой клиент.',
        'Exports HTTP and GraphQL. Scripts are marked disabled. Other clients may ignore this flag. Review before running.')),
        el('label','line',includeScripts,includeScripts.title));
    warning.hidden = true;
    format.onchange = () => {
        warning.hidden = format.value !== 'postman';
        includeScripts.checked = false;
        dialog.querySelector('#only-http')?.closest('label').remove();
    };
    modal(t('Экспорт коллекции','Export Collection'),[line(icon('layers'),c.name),field(format.title,format),warning,el('label','line',includeVars,t('Имена переменных окружения','Environment variable names')),
        el('label','line',includeExamples,t('Сохранённые примеры ответов','Saved response examples')),hint(t('Перед передачей проверьте скрипты и примеры. Значения окружения, секретные переменные и вложения исключены.','Review scripts and examples before sharing. Environment values, secret values and attachments are excluded.'))],
        t('Экспортировать','Export'), () => {
            const sanitized = safeCollection(c);
            for (const owner of [sanitized,...list(sanitized.folders),...sanitized.requests]) delete owner.auth.connection;
            if (!includeExamples.checked) for (const r of sanitized.requests) delete r.examples;
            const vars = includeVars.checked ? [...new Set(currentEnv().variables.map(v => v.key))] : [];
            const examples = includeExamples.checked ? state.history.filter(h => h.collectionId === c.id && h.body && !protectedText.test(h.body)).map(h => ({id:h.request.id,status:h.status,body:h.body})) : [];
            if (format.value === 'postman') {
                const excluded = sanitized.requests.filter(r => !['http','graphql'].includes(r.protocol));
                if (excluded.length) {
                    const allow = dialog.querySelector('#only-http');
                    if (!allow) {
                        const opt = check(false,'Skip');
                        opt.id = 'only-http';
                        warning.after(el('label','line',opt,t('Пропустить несовместимые запросы','Skip unsupported requests') + ' (' + excluded.length + ')'));
                    }
                    if (!allow?.checked) return false;
                    sanitized.requests = sanitized.requests.filter(r => !excluded.includes(r));
                }
                return exportJSON('voyager.postman_collection.json',postmanExport(sanitized,vars,examples,includeScripts.checked));
            }
            const exported = {version:1,collection:sanitized};
            if (includeVars.checked) exported.variables = vars;
            if (includeExamples.checked) exported.examples = examples;
            return exportJSON('voyager.json',exported);
        });
}

// Build one checked template. Keep credentials, cookies and resolved variables
// out of generated source regardless of the selected language.
function snippetRequest(d) {
    const source = d.r, r = safeRequest(source), auth = actualAuth(source,collection(d.collectionId));
    const unsupported = () => { throw new Error(t('Для этого запроса нет точного примера. Используйте HTTP с текстом, JSON или полями формы.','No equivalent snippet for this request. Use HTTP with text, JSON or URL-encoded fields.')); };
    const sensitive = () => { throw new Error(t('Замените секретные значения переменными перед генерацией кода.','Replace sensitive values with variables before generating code.')); };
    if (auth.type === 'aws') throw new Error(t('Подпись AWS вычисляется для каждого запроса. Используйте AWS SDK.', 'AWS signs each request separately. Use the AWS SDK.'));
    if (signedAuth(auth)) throw new Error(t('Генерация кода для этого типа авторизации пока недоступна.', 'Code generation is unavailable for this auth type.'));
    if (source.protocol !== 'http' || !commands.includes(r.method) || !['none','bearer','basic','key','oauth'].includes(auth.type) ||
        ['unixSocket','proxyUrl','clientKey','clientCert','caPem','identityPem'].some(k => source.options[k])) unsupported();
    const timeout = r.timeoutMs || state.settings.timeoutMs;
    if (!Number.isSafeInteger(timeout) || timeout < 1 || timeout > 300000) unsupported();
    const url = pathAddress(r,v=>v);
    if (!url) throw new Error(t('Введите URL','Enter a URL'));
    if (url !== pathAddress(source,v=>v) || protectedText.test(url)) sensitive();
    if (!/^(?:https?:\/\/|\{\{[\w.-]+\}\})/i.test(url) || /[\s\\\x00-\x1f]/.test(url)) unsupported();
    if (!url.includes('{{')) {
        let parsed;
        try { parsed = new URL(url); } catch { unsupported(); }
        if (parsed.username || parsed.password) sensitive();
    }
    const raw = source.headers.filter(row => named(row) && /^(authorization|x-api-key)$/i.test(row.key));
    if (raw.length > 1 || (raw.length && auth.type !== 'none')) unsupported();
    const token = auth.type !== 'none' || !!raw.length;
    const name = auth.type === 'key' ? auth.header || 'X-API-Key' : raw[0]?.key || 'Authorization';
    const prefix = auth.type === 'basic' || /^Basic /i.test(raw[0]?.value) ? 'Basic ' :
        auth.type === 'key' || /^x-api-key$/i.test(name) ? '' : 'Bearer ';
    if (raw.length && /^authorization$/i.test(name) && !/^(Basic|Bearer) /i.test(raw[0].value)) unsupported();
    const headers = [], seen = new Set();
    function header(key,value,emit=true) {
        const lower = key.toLowerCase();
        if (!/^[\w!#$%&'*+.^|~-]+$/.test(key) || seen.has(lower) ||
            /^(host|connection|content-length|expect|upgrade|transfer-encoding|proxy-authorization|__proto__)$/i.test(key) ||
            /[^\x20-\x7e]/.test(value) || !value || value.trim() !== value) unsupported();
        seen.add(lower);
        if (emit) headers.push([key,value]);
    }
    for (const row of source.headers.filter(named)) {
        if (raw.includes(row)) continue;
        if (cleanValue(row.key,row.value) !== row.value) sensitive();
        header(row.key,row.value);
    }
    if (token) header(name,'ORBIT_TOKEN',false);
    let body = r.body;
    if (r.bodyType === 'form') {
        const fields = source.form.filter(named);
        if (fields.some(row => row.file) || new Set(fields.map(row=>row.key)).size !== fields.length) unsupported();
        if (fields.some(row=>cleanValue(row.key,row.value) !== row.value)) sensitive();
        body = stringifyParams(fields.map(row=>[row.key,row.value]));
        if (!seen.has('content-type')) header('Content-Type','application/x-www-form-urlencoded');
    } else {
        if (!['json','raw','text',''].includes(r.bodyType)) unsupported();
        if (body !== source.body) sensitive();
        if (body && r.bodyType === 'json' && !seen.has('content-type')) header('Content-Type','application/json');
    }
    if (body && ['GET','HEAD'].includes(r.method)) unsupported();
    const parts = [url,body,name,...headers.flat()];
    if (parts.some(s => /[\u0000\ud800-\udfff\u202a-\u202e\u2066-\u2069]/u.test(s) || size(s) > 48000)) unsupported();
    if ([auth.token,raw[0]?.value?.replace(/^(Basic|Bearer) /i,'')].some(secret =>
        secret && !reference(secret) && parts.some(value => value.includes(secret)))) sensitive();
    return {method:r.method,url,headers,body,timeout,token,name,prefix};
}

function snippetSources({method,url,headers,body,timeout,token,name,prefix}) {
    const q = value => "'" + value.replaceAll("'","'\\''") + "'";
    const str = JSON.stringify;
    const rust = value => '"' + Array.from(value,c => c < ' ' && !'\n\t\r'.includes(c) ?
        '\\u{' + c.codePointAt(0).toString(16) + '}' : str(c).slice(1,-1)).join('') + '"';
    const lines = (...v) => v.flat().filter(x => x !== false).join('\n');
    const data = !!body;
    const contentType = headers.some(([k]) => k.toLowerCase() === 'content-type');
    return {
        cURL: [token && 'test -n "$ORBIT_TOKEN" &&', 'curl --disable --globoff --proto "=http,https" --max-time ' + timeout / 1000 +
            (method === 'HEAD' ? ' --head' : ' --request ' + method),
            '  --url ' + q(url),headers.map(([k,v]) => '  --header ' + q(k + ': ' + v)),
            token && '  --header ' + q(name + ': ' + prefix) + '"$ORBIT_TOKEN"',
            data && !contentType && "  --header 'Content-Type:'",data && '  --data-raw ' + q(body)].flat().filter(Boolean).join(' \\\n'),
        Python: lines('import http.client',token && 'import os','from urllib.parse import urlsplit','',
            'url = urlsplit(' + str(url) + ')','headers = ' + str(Object.fromEntries(headers)),
            token && 'headers[' + str(name) + '] = ' + str(prefix) + ' + os.environ["ORBIT_TOKEN"]',
            'client = http.client.HTTPSConnection if url.scheme == "https" else http.client.HTTPConnection',
            'conn = client(url.hostname, url.port, timeout=' + timeout / 1000 + ')',
            'path = (url.path or "/") + ("?" + url.query if url.query else "")','try:',
            '    conn.request(' + str(method) + ', path, headers=headers' + (data ? ', body=' + str(body) + '.encode("utf-8")' : '') + ')',
            '    print(conn.getresponse().read().decode("utf-8", errors="replace"))','finally:','    conn.close()'),
        JavaScript: lines('const headers = Object.fromEntries(' + str(headers) + ');',
            token && 'if (!process.env.ORBIT_TOKEN) throw new Error("Set ORBIT_TOKEN");',
            token && 'headers[' + str(name) + '] = ' + str(prefix) + ' + process.env.ORBIT_TOKEN;',
            'const response = await fetch(' + str(url) + ', {','  method: ' + str(method) + ', headers, redirect: "manual",',
            data && '  body: Buffer.from(' + str(body) + '),','  signal: AbortSignal.timeout(' + timeout + ')','});',
            'console.log(await response.text());'),
        Go: lines('package main','','import (','    "io"','    "net/http"','    "os"',data && '    "strings"','    "time"',')','',
            'func main() {','    req, err := http.NewRequest(' + str(method) + ', ' + str(url) + ', ' + (data ? 'strings.NewReader(' + str(body) + ')' : 'nil') + ')',
            '    if err != nil { panic(err) }',headers.map(([k,v]) => '    req.Header.Set(' + str(k) + ', ' + str(v) + ')'),
            token && '    token := os.Getenv("ORBIT_TOKEN")',token && '    if token == "" { panic("Set ORBIT_TOKEN") }',
            token && '    req.Header.Set(' + str(name) + ', ' + str(prefix) + ' + token)',
            '    client := http.Client{','        Timeout: ' + timeout + ' * time.Millisecond,',
            '        CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },',
            '    }','    response, err := client.Do(req)','    if err != nil { panic(err) }','    defer response.Body.Close()',
            '    if _, err := io.Copy(os.Stdout, response.Body); err != nil { panic(err) }','}'),
        Java: lines('import java.net.URI;', 'import java.net.http.*;', 'import java.time.Duration;', '',
            'class VoyagerRequest {','    public static void main(String[] args) throws Exception {',
            token && '        String token = System.getenv("ORBIT_TOKEN");',
            token && '        if (token == null || token.isEmpty()) throw new IllegalStateException("Set ORBIT_TOKEN");',
            '        var request = HttpRequest.newBuilder(URI.create(' + str(url) + '))',
            '            .timeout(Duration.ofMillis(' + timeout + '))',
            headers.map(([k,v]) => '            .header(' + str(k) + ', ' + str(v) + ')'),
            token && '            .header(' + str(name) + ', ' + str(prefix) + ' + token)',
            '            .method(' + str(method) + ', HttpRequest.BodyPublishers.' + (data ? 'ofString(' + str(body) + ')' : 'noBody()') + ')',
            '            .build();','        var response = HttpClient.newHttpClient().send(request, HttpResponse.BodyHandlers.ofString());',
            '        System.out.println(response.body());','    }','}'),
        Rust: lines('#[tokio::main(flavor = "current_thread")]','async fn main() -> Result<(), Box<dyn std::error::Error>> {',
            '    let response = reqwest::Client::builder()','        .redirect(reqwest::redirect::Policy::none())',
            '        .timeout(std::time::Duration::from_millis(' + timeout + '))','        .build()?',
            '        .request(reqwest::Method::' + method + ', ' + rust(url) + ')',
            headers.map(([k,v]) => '        .header(' + rust(k) + ', ' + rust(v) + ')'),
            token && '        .header(' + rust(name) + ', format!("' + prefix + '{}", std::env::var("ORBIT_TOKEN")?))',
            data && '        .body(' + rust(body) + ')','        .send().await?;', '    println!("{}", response.text().await?);','    Ok(())','}')
    };
}
function codeDialog(d) {
    let model;
    try { model = snippetRequest(d); } catch (error) { return notify(error.message); }
    const snippet = snippetSources(model);
    const instructions = {
        cURL:'sh',Python:'python3 request.py',JavaScript:'node request.mjs · Node.js 18+',
        Java:'java VoyagerRequest.java · Java 11+',Go:'go run request.go',
        Rust:'cargo add reqwest && cargo add tokio --features macros,rt'
    };
    const body = box('code-dialog');
    const renderCode = key => body.replaceChildren(tabs(Object.keys(snippet).map(k => [k,k]),key,renderCode),
        hint(instructions[key]),el('pre','sample',snippet[key]),
        hint(t('Замените переменные. Без скриптов, cookie сеанса и переходов по ссылкам.',
            'Replace variables. Scripts, session cookies and redirects are omitted.')),
        model.token ? hint(model.prefix === 'Basic ' ? t('ORBIT_TOKEN — пара логин:пароль в Base64.','Set ORBIT_TOKEN to the Base64-encoded username:password pair.') :
            t('Задайте ORBIT_TOKEN в окружении.','Set ORBIT_TOKEN in the environment.')) : '');
    renderCode('cURL');
    modal(t('Код запроса','Generate Code'),body,t('Копировать','Copy'), () => post('copy',{body:body.querySelector('pre').textContent}),'wide');
}
window.addEventListener('keydown', event => {
    if (!state || dialog.open || event.isComposing) return;
    if (event.key === 'Escape' && !libraryPanel.hidden) {
        event.preventDefault();
        event.stopPropagation();
        return closeLibrary(true);
    }
    if (!event.metaKey && !event.ctrlKey) {
        if (event.key === 'Enter' && event.target.matches('.url')) run(active);
        return;
    }
    if (event.key === 'Enter' && page === 'request') run(active);
    else if (event.code === 'KeyL' && page === 'request') main.querySelector('.url')?.select();
    else if (event.code === 'KeyN') newRequest();
    else if (event.code === 'KeyI') importDialog();
    else if (event.code === 'KeyS' && page === 'request') saveRequest(active);
    else if (event.code === 'KeyF') openLibrary();
    else return;
    event.preventDefault();
    event.stopPropagation();
});
function dismissLibrary(event) {
    if (!libraryPanel.hidden && !dialog.open && !event.target.closest('#library, .nav-collections, dialog')) closeLibrary();
}
window.addEventListener('pointerdown',dismissLibrary);
window.addEventListener('focusin',dismissLibrary);
window.addEventListener('message',event => {
    if (event.data && typeof event.data === 'object') receive(event.data);
});
post('ready');

// Vesper's explorer. Draw at any size and time, including on an alpha canvas.
// Coordinates relative to the scarf. Timestamps are in seconds.
const REACTION_MS=4800, SHRUG_MS=3080;
const cycle=REACTION_MS/1000;
function explorerFigure(c){
  const {sin,cos,abs,min,max,sqrt,pow}=Math, TAU=2*Math.PI;
  function paint(g,colors){colors.forEach((v,i)=>g.addColorStop(i/(colors.length-1),v));return g}
  const linear=(a,b,d,e,...colors)=>paint(c.createLinearGradient(a,b,d,e),colors);
  const radial=(x,y,r,...stops)=>paint(c.createRadialGradient(x,y,0,x,y,r),stops);
  function disk(x,y,r,f,ry=r,angle=0){c.beginPath();c.ellipse(x,y,r,ry,angle,0,TAU);c.fillStyle=f;c.fill()}
  function path(d,f,s,w=1){const p=new Path2D(d);if(f){c.fillStyle=f;c.fill(p)}if(s){c.strokeStyle=s;c.lineWidth=w;c.stroke(p)}}
  function box(x,y,w,h,r,fill){c.beginPath();c.roundRect(x,y,w,h,r);c.fillStyle=fill;c.fill()}
  function glow(x,y,r,rgb,alpha){disk(x,y,r,radial(x,y,r,'rgba('+rgb+','+alpha+')','rgba('+rgb+','+alpha*.27+')','rgba('+rgb+',0)'))}
  function glint(x,y,r,color){c.save();c.translate(x,y);c.scale(r,r);path('M0 -1.32 Q.09 -.13 1 0 Q.09 .12 0 1.32 Q-.08 .11 -1 0 Q-.08 -.1 0 -1.32Z',color);c.restore()}
  // Keep the focal area free of sparkles. Broad, rounded tips echo the mark.
  function twinkle(x,y,r,ink,angle=0) {
    c.save();c.translate(x,y);c.rotate(angle);c.scale(r,r);
    path('M-.12 -1.05 Q0 -1.31 .12 -1.05 Q.25 -.29 .89 -.13 Q1.15 0 .89 .13 Q.25 .29 .12 1.05 Q0 1.31 -.12 1.05 Q-.25 .29 -.89 .13 Q-1.15 0 -.89 -.13 Q-.25 -.29 -.12 -1.05Z',ink);
    c.restore();
  }

  const lerp=(a,b,u)=>a+(b-a)*u;
  function smooth(u){u=min(1,max(0,u));return u*u*(3-2*u)}
  function at(t,...points){
    let v=points[1];
    for(let i=2;i<points.length;i+=2){
      if(t<points[i])return lerp(v,points[i+1],smooth((t-points[i-2])/(points[i]-points[i-2])));
      v=points[i+1];
    }
    return v;
  }
  const ivory=()=>linear(-14,0,14,0,'#ffc586','#fff2d6','#f6f5f2','#c6ceee','#8192c3');
  const jade=()=>linear(-16,0,16,0,'#41828e','#8bf5d0','#58c5b7','#2f6482');
  const bone=()=>radial(-9,-12,32,'#fffdf1','#ffedd2','#c6cbe8','#747faa');
  const rim='#434365',mint='#99fcda',amber='#ffce8f';
  function ribbon(phase,k,energy,shrug) {
    // The wave reaches the two tips at different times.
    let top=[],bottom=[];
    for(let j=0;j<=48;j++){
      const u=j/48;
      const x=18+u*(k?101:130)-5*energy*u;
      const y=1-u*(k?34:54)-shrug*(k?32:22)*sin(u*2.56)+u*(13+5*energy)*sin(6*u-phase+k*.8)+u*energy*7;
      const w=(k?6:9.5)+2*sin(5*u-phase)-1.9*u;
      top.push([x,y-w]);bottom.unshift([x,y+w]);
    }
    const contour='M'+top.join('L')+'L'+bottom.join('L')+'Z';
    path(contour,k?'#31858c':linear(21,0,148,-38,'#357286','#56d3b6','#92f7cb','#55c7b1','#86efcc'));
    path('M'+top.join('L'),null,k?'#68c4b8':'#c6ffe0',1.45);
    if(!k)for(let i=0;i<5;i++){
      const [x,y]=top[48],d=y+(bottom[0][1]-y)*(i+.5)/5;
      path('M'+x+' '+d+'l4 -1',null,'#94ead7',1.5);
    }
  }
  function boot(side,p){
    const kick=side>0?p.kick:p.trail;
    c.save();c.translate(side*14,49);
    c.rotate(-side*(.4+kick*.4)+p.sway*.12);
    box(-14,-4,28,37,12,ivory());disk(0,22,14.4,'#615a76',5.5);
    c.translate(0,23);c.rotate(side*(.3+kick*.31)+.17*p.sway);
    box(-14,-6,28,34,11,ivory());
    path('M-13 0q12 4 26 0M-13 4q12 4 26 0',null,'#86819a88',1.3);
    box(-14,10,28,7,2,jade());path('M-12 10H12',null,'#cefbe2',1);
    c.translate(0,22);c.rotate(-side*(.1+kick*.54));c.scale(side,1);
    box(-15,-4,38,21,9,'#424363');
    box(-15,-6,39,19,9,linear(-3,-8,4,14,'#fffaf0','#ffe9c0','#b3bde0','#8585b0'));
    path('M-13 12Q4 14 21 12',null,'#f2ba87',2);
    path('M-3 -4Q0 1 11 1',null,'#ffffffaa',1.7);
    c.restore();
  }
  function suit(p){
    box(-38,-3,76,53,13,linear(-34,4,36,19,'#efd2ab','#8c7691','#514966'));
    box(-39,11,7,30,3,'#9b8991');box(32,11,7,30,3,'#b49585');
    boot(-1,p);boot(1,p);
    path('M-32 10Q-28 -7 0 -7Q28 -7 32 10Q39 32 30 55Q0 67 -30 55Q-39 33 -32 10Z',radial(-22,19,60,'#ffdea7','#fff8e4','#ede6eb','#9fa9cf','#666b98'),rim,1.3);
    path('M-31 45Q0 51 31 45',null,'#634f6a',8);
    path('M-31 43Q0 49 31 43',null,'#d4ae8e',4);
    box(-8,42,16,10,3,'#6a637a');box(-5,44,10,4,1,amber);
    c.save();c.translate(4*p.yaw,0);
    box(-19,15,38,25,6,'#716477');box(-19,13,38,25,6,linear(-18,10,18,40,'#ffdea5','#e6cbab','#ae9a9c'));
    box(-15,16,30,18,3.8,linear(-13,15,8,35,'#253148','#37536b'));
    c.save();c.translate(-12,18);c.scale(.124,.124);
    path('M7 59L43 22H76L40 59ZM7 106L90 22H122L39 106ZM54 106L122 36V72L88 106Z',mint);c.restore();
    for(let i=0;i<2;i++)disk(9,22+6*i,1.8,i?'#ffa375':mint);
    c.restore();
    path('M-40 -11 C-34 -21 26 -18 37 -10 Q46 0 34 8 Q1 21 -36 7 Q-44 3 -40 -11Z',linear(-38,0,35,3,'#ddffdb','#88edc7','#4ed7b8','#3a9c9b','#2d6585'));
    path('M-37 0 Q-10 14 31 1 M-29 7 Q-2 17 26 7',null,'#315a686f',2.2);
  }
  function joint(a,b,width,fore){
    const h=Math.hypot(b.x-a.x,b.y-a.y);
    c.save();c.translate(a.x,a.y);c.rotate(-Math.atan2(b.x-a.x,b.y-a.y));
    box(-width/2-1,-width/2-1,width+2,h+width, width*.49,'#494768');
    box(-width/2,-width/2,width,h+width-1,width*.49,ivory());
    if(fore){
      path('M-11 0 Q0 5 11 0 M-11 5 Q0 10 11 5',null,'#887b88a8',1.5);
      box(-12,h-15,24,7,2,'#645b78');box(-12,h-14,24,3,1,amber);
    }else{
      box(-13,1,26,6,1.5,jade());path('M-11 1H11',null,'#d5ffe0',1);
    }
    c.restore();
  }
  function reach(s,p,hand,shrug){
    // The wrist leads. Let the elbow trail outside the torso as the arm rises.
    const a={x:s*28,y:14-6*shrug};
    const raise=smooth((41-hand.y)/52);
    const elbow={
      x:s*(41+11*raise+3*shrug+.29*(s*hand.x-52)),
      y:33-raise*16+shrug*6
    };
    joint(a,elbow,26,false);
    joint(elbow,hand,23,true);
  }
  function glove(s,hand,shrug,grip){
    c.save();c.translate(hand.x,hand.y);c.scale(s,1);
    c.rotate(lerp(.42-.46*grip,-.22,shrug));
    disk(0,0,13.3,'#514866',12.1);disk(0,-1,12.7,bone(),11.5);
    if(shrug>.001){
      c.save();c.scale(1,.82+.18*shrug);
      for(let j=0;j<3;j++){
        const w=(17-j*1.6)*shrug;
        const y=-6+j*4;
        c.save();c.translate(5,y);c.rotate((-.43+j*.13)*shrug);
        box(-3,-4,w+6,8.2,4,linear(3,-4,3,5,'#fffce9','#efe2d3','#a9accc'));c.restore();
      }
      c.restore();
    }
    c.save();c.translate(-6,-5-3*shrug);c.rotate(-.63+.32*shrug-.37*grip);
    disk(0,-1,5.3,linear(-6,-6,4,9,'#fff8dd','#f8e6d8','#a7afd0'),8.2+shrug*1.5);
    c.restore();
    if(shrug<.55)path('M1 -6Q9 -5 11 -2 M1 -2Q8 0 11 2',null,'#8f809571',1.35);
    c.restore();
  }
  function earpiece(s,p){
    c.save();c.translate(55*s+5*p.yaw,3);c.scale(s*(.75-.36*p.yaw*s),1);
    disk(0,0,15,'#504563',18);disk(0,-1,14,radial(-2,-8,25,'#ffedcd','#bfaa99','#6d617b'),16.2);
    disk(0,-1,10.6,radial(0,-9,18,'#acfbe1','#62adad','#305577'),12);
    path('M-5 -8Q1 -13 7 -6',null,'#edffeeaf',1.4);
    c.restore();
  }
  function helmet(p){
    c.save();c.translate(p.hx,p.hy);c.rotate(p.tilt);
    disk(0,0,62,radial(-34,-37,110,'#ffdeac','#fff9ec','#fff2d8','#c0c6e5','#808abd'),56);
    path('M-41 -39 Q-14 -64 22 -51',null,'#fff8de',3);
    c.save();c.translate(6*p.yaw,0);
    path('M-26 -50Q-46 -41 -50 -17M26 -50Q46 -41 50 -17',null,'#b5998377',1.6);c.restore();
    earpiece(-1,p);earpiece(1,p);
    c.save();c.translate(10*p.yaw,3+p.nod);c.scale(1-.077*p.yaw*p.yaw,1);
    disk(0,1.5,53,'#79667d',46.1);
    disk(0,0,53.1,linear(-46,-27,46,26,'#fee8b4','#edab69','#ffdc99','#e7bb91','#ae7c71'),46.1);
    disk(0,-.8,50.4,'#22203d',43.2);
    disk(0,.35,49.5,radial(-25,-26,83,'#476484','#21335b','#101733','#111534','#343054','#925c72'),42);
    c.save();c.clip();c.translate(-p.yaw*5,0);
    path('M-44 -13 Q-33 -35 -6 -37 Q-26 -32 -36 -15 Q-41 -9 -44 -13Z','#fffce4ab');
    disk(-3,-33.5,4.6,'#fff7e2a2',1.9,-.15);
    path('M39 4Q38 16 31 22Q43 18 39 4','#83d3d72e');
    path('M29 -23Q47 -11 43 7',null,'#b9d5ff33',2.5);
    for(let i=0;i<19;i++){
      const tx=41*sin(4.5*i),ty=29*cos(i*1.7);
      if(ty<-12||abs(tx)>33)disk(tx,ty,i%4?.54:1.04,'#b9daf184');
    }
    glow(-33,-21,17,'255,197,122',.43);twinkle(-33,-21,4.5+.7*p.look,'#fff5cd');
    path('M-47 14Q-44 21 -37 27',null,'#ffbc7490',2);c.restore();
    c.save();c.translate(10*p.gaze,3+p.eyeY);
    for(const s of [-1,1]){
      c.save();c.translate(15*s,-p.puzzle*(s===1?1.7:0));c.rotate(-s*.3*p.puzzle);
      glow(0,0,13,'121,255,207',.32-.2*p.blink);
      const h=(5.4+.9*p.look-1.14*p.puzzle)*(1-p.blink);
      const bw=4.2*p.blink;
      c.beginPath();c.moveTo(-bw,-h);c.quadraticCurveTo(0,-3*p.blink,bw,h);
      c.strokeStyle='#b1ffdf';c.lineCap='round';c.lineWidth=6.2-2.2*p.blink;c.stroke();
      c.restore();
    }
    c.restore();c.restore();c.restore();
  }

  function glass(p){
    const l=p.lens;
    if(l.size<.01)return;
    c.save();c.translate(l.x,l.y);c.rotate(l.rot);c.scale(l.size,l.size);
    // The lens samples the drawing underneath, so the eye magnifies as it crosses the rim.
    const m=c.getTransform(), px=Math.hypot(m.a,m.b);
    c.save();c.rotate(-Math.atan2(m.b,m.a));
    c.beginPath();c.arc(0,0,20,0,TAU);c.clip();
    const r=20*px/1.49;
    c.drawImage(c.canvas,m.e-r,m.f-r,2*r,2*r,-20,-20,40,40);
    disk(0,0,20,linear(-10,-23,10,19,'#9bffef77','#7ddbff0e','#50bff43d'));
    c.restore();
    c.save();c.rotate(.76);box(-5.3,18,10.6,38,5,'#434262');
    box(-4,18,8,35,3.8,linear(-5,25,4,25,'#d7c6bf','#fff2c2','#ce8970'));box(-5.6,29,11.2,28,5,jade());c.restore();
    c.beginPath();c.arc(0,0,21.5,0,TAU);c.lineWidth=7;c.strokeStyle='#273354';c.stroke();
    c.strokeStyle=linear(-21,-17,13,23,'#ddffee','#87f7d8','#56d3bb','#3295a1');c.lineWidth=4.8;c.stroke();
    path('M-16 -5 Q-13 -13 -6 -15',null,'#f5fff6',2.4);disk(-2,-15.8,1.3,'#e5ffff');
    c.restore();
  }
  function reactionMarks(t){
    const a=at(t,0,0,2.1,0,2.28,1.18,2.42,.96,2.6,1,3.37,1,3.54,1.055,3.87,0);
    const pop=at(t,0,0,1.95,0,2.03,1,2.26,0);
    if(pop>.01)twinkle(-135,-76,11*pop,'#9ff6db');
    if(a>.01){
      c.save();c.translate(-94,-82+(1-a)*10);c.rotate(-.235+.11*(1-a));c.scale(a,a);
      glow(1,0,25,'255,197,122',.18);
      path('M-10 -7 C-10 -21 12 -21 11 -8 C11 1 1 -2 1 6',null,'#ffdea2',6);
      disk(1,16,3.6,'#ffe6b4');c.restore();
    }
    const fleck=at(t,0,0,2.04,0,2.25,1,2.57,0);
    if(fleck>.01){
      c.save();c.globalAlpha=fleck;
      for(let s of [-1,1]){
        c.save();c.scale(s,1);c.translate(104+6*fleck,0);
        path('M0 0l8 -5M0 7l7 3',null,'#b2ffe5',3);c.restore();
      }
      c.restore();
    }
  }
  function pose(t){
    const k=(...v)=>at(t,...v);
    const look=k(0,0,.13,.06,.47,1,1.27,1,1.6,0);
    const yaw=k(0,-.16,.11,.08,.54,-.84,.77,-.7,1.12,.77,1.28,.72,1.57,-.07,1.78,-.47,1.95,.36,2.1,-.12,2.38,.05,2.87,0,3.3,0,3.66,-.32,4.14,.06,cycle,-.16);
    const gaze=k(0,0,.12,-.49,.38,-.97,.75,-.91,1.01,.92,1.24,.84,1.49,-.08,1.69,-.52,1.91,.36,2.08,0,3.23,0,3.51,-.47,3.91,.07,4.38,0);
    const shrug=k(0,0,1.9,0,2.08,.24,2.28,1.06,2.49,.93,2.73,1,3.42,1,4.19,0);
    const puzzle=k(0,0,1.54,0,1.75,.4,2.02,.52,2.25,1,2.56,.86,2.97,.92,3.34,.92,3.92,0);
    const tilt=k(0,-.08,.15,.13,.52,-.18,.74,-.12,1.12,.17,1.28,.11,1.6,-.05,1.84,.05,2,-.08,2.26,.205,2.54,.105,2.98,.14,3.35,.14,3.68,.06,4.23,-.111,cycle,-.08);
    const blink=max(...[.158,.862,1.61,1.925,2.655,3.835].map(a=>k(a-.063,0,a,1,a+.074,0)));
    const nod=k(0,0,.15,3,.43,-1,1.27,-1,1.68,2,2,3,2.26,-1,2.7,.5,3.43,.5,3.85,3,4.3,-1,cycle,0);
    const eyeY=k(0,0,.18,2,.4,-1,1.24,-1,1.49,3,1.87,1,2.25,-1,2.6,.5,3.26,.5,3.52,-2.5,3.93,2,4.43,0);
    const x=k(0,0,.17,4,.63,-16,.8,-14,1.22,15,1.43,11,1.88,-4,2.29,1,2.71,-1,3.08,0,3.73,-4,4.3,1,cycle,0);
    const y=k(0,0,.16,7,.54,-6,.82,-4,1.22,-8,1.66,5,1.997,9,2.27,-8,2.67,1,3.08,-1,3.52,-4,4.03,4,4.51,-2,cycle,0);
    const lean=k(0,-.06,.17,.04,.68,-.1,1.26,.09,1.78,-.055,2.27,-.06,2.7,0,3.08,-.021,3.71,-.07,4.22,-.035,cycle,-.06);
    const sway=k(0,0,.31,.26,.91,-.9,1.54,.81,2,-.3,2.44,-.54,2.95,.13,3.62,.31,4.26,-.33,cycle,0);
    const kick=k(0,.35,.3,.06,.7,.98,1.43,.07,1.89,.32,2.28,.06,2.57,.79,3.08,.52,3.62,.34,4.26,.54,cycle,.35);
    const trail=k(0,.02,.28,.36,.91,.05,1.44,.95,1.94,.39,2.28,.09,2.62,.36,3.08,.17,3.74,.44,4.28,.13,cycle,.02);
    const hx=5*yaw,hy=-47+nod-shrug*1.6;
    const ex=10*yaw+(10*gaze-15)*(1-.077*yaw*yaw),ey=6+eyeY+nod;
    const x0=hx+ex*cos(tilt)-ey*sin(tilt),y0=hy+ex*sin(tilt)+ey*cos(tilt);
    const travel=k(0,0,.14,.12,.485,1,1.3,1,1.62,0);
    const release=k(0,0,1.595,0,2.045,1,3.97,1,4.52,0);
    const lens={
      x:lerp(-86,x0,travel)-49*release,
      y:lerp(-5,y0,travel)-71*release-12*sin(travel*Math.PI),
      size:k(0,0,.055,0,.225,1.085,.34,1,1.65,1,1.97,.17,2.06,0),
      rot:lerp(-1.28,.12-.29*yaw,travel)-1.4*release
    };
    return {look,yaw,gaze,shrug,puzzle,tilt,blink,nod,eyeY,x,y,lean,sway,kick,trail,hx,hy,lens};
  }
  function draw(ms,{sky=true}={}){
    const t=min(REACTION_MS,max(0,ms))/1000,p=pose(t);
    const k=(...v)=>at(t,...v);
    c.save();c.setTransform(c.canvas.width/420,0,0,c.canvas.height/258,0,0);
    c.clearRect(0,0,420,258);c.lineJoin='round';c.lineCap='round';c.translate(210,130);
    if(sky){
      glow(0,-19,141,'114,137,231',.22);
      for(let j=1;j<=43;j++){
        const sx=40+j*117%145, sy=-95+j*79%201;
        disk((j%2?1:-1)*sx,sy,j%4?.85:1.55,j%4?'#b4ccf777':'#c7cdef99');
      }
      const beat=sin(t*TAU/cycle)*sin(t*TAU*2/cycle);
      twinkle(-155,-34,6+beat*1.4,'#ffde9a',.15);twinkle(143,27,5-beat,'#b4affb');
      twinkle(-91,71,3.8-beat,'#a4f5dc',-.2);twinkle(101,86,3.7+beat,'#f6d5aa');
      twinkle(87,-96,3.8+beat*.4,'#b9b9fa');
    }
    c.save();c.translate(p.x,p.y);c.rotate(p.lean);
    // Three whole waves keep both position and velocity continuous at the seam.
    const phase=3*TAU*t/cycle;
    ribbon(phase,1,p.sway,p.shrug);ribbon(phase,0,p.sway,p.shrug);
    const l=p.lens,grip=k(0,0,.23,1,1.58,1,1.74,0);
    const left=k(0,0,1.87,0,2.075,.29,2.25,1,2.45,.9,2.7,.96,3.48,.96,3.64,1,4.26,0);
    const right=k(0,0,1.95,0,2.12,.27,2.32,1,2.56,.91,2.87,.96,3.39,.96,3.55,1,4.17,0);
    const take=k(0,0,.25,1,1.586,1,1.75,0);
    const handL={x:lerp(-52-29*left,l.x-43*sin(.76+l.rot),take),y:lerp(51-58*left,l.y+43*cos(.76+l.rot),take)};
    const handR={x:48+34*right+p.sway*5+p.look*9,y:50-57*right-16*p.look+p.sway*4};
    suit(p);
    reach(1,p,handR,right);glove(1,handR,right,0);
    reach(-1,p,handL,left);
    helmet(p);
    glass(p);glove(-1,handL,left,grip);
    c.restore();reactionMarks(t);c.restore();
  }
  return {draw,pose};
}

})();
