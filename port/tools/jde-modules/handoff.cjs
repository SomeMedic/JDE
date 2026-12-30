// Invoked with one live sandbox session by links_smoke.rs. Use the actual
// signed HTML and initial message, plus the same CSP and bridge as JDE.
// Chromium substitutes for WebKit here. No user browser profile is used.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { spawnSync } = require('node:child_process');

// This function runs inside the panel. Keep every postMessage local, including
// any requests to connect to a database, navigate, run Docker or read a file.
function exercise(id, state) {
    const root = document.documentElement;
    let failed = false;
    function phase(value, error = false) {
        if (!failed) root.setAttribute('data-smoke', value);
        failed ||= error;
    }
    phase('waiting-for-panel');
    window.addEventListener('error', () => phase('script-error', true));
    window.addEventListener('unhandledrejection', () => phase('unhandled-rejection', true));
    const host = '127.0.0.1';
    const url = 'http://127.0.0.1:8080/probe';
    const session = 'a'.repeat(32);
    const resource = (type, key) => ['mission', 'resource', { type, id: key, label: 'Probe' }];
    const incoming = {
        'jde.orbit': ['horizon', 'request', { method: 'GET', url }],
        'jde.relay': ['mission', 'branch', { task: 'JDE-1', branch: 'task/jde-1' }],
        'jde.strata': ['buran', 'connection', { engine: 'postgres', host, port: 15432, name: 'probe' }],
        'jde.nexus': ['buran', 'connection', { engine: 'mongodb', host, port: 27017, name: 'probe' }],
        'jde.pioneer': resource('server', 'missing'),
        'jde.buran': ['pioneer', 'docker', { session, name: 'Probe' }],
        'jde.mission': ['apollo', 'attach', { type: 'branch', id: 'main', label: 'Probe' }],
        'jde.horizon': ['buran', 'open', { url }],
        'jde.cassini': resource('document', '1:docs/probe.pdf'),
    };
    const deliver = data => window.dispatchEvent(new MessageEvent('message', { data }));
    let ready = false;
    const sent = [];
    function handoff() {
        const [source, type, data] = incoming[id];
        phase('delivering');
        deliver({ kind: 'jde_link', source, type, data });
        setTimeout(() => {
            const dialog = document.querySelector('dialog[open]');
            const effects = {
                'jde.orbit': () => document.querySelector('.url')?.value === url,
                // This clean project has no Git repository and no saved servers.
                'jde.relay': () => /Open a Git project|Откройте проект с репозиторием Git/.test(document.body.innerText),
                'jde.pioneer': () => /Server no longer saved|нет такого сервера/.test(document.body.innerText),
                'jde.strata': () => !!dialog,
                'jde.nexus': () => !!dialog,
                'jde.mission': () => dialog?.querySelector('input[name="title"]')?.value === 'Probe',
                'jde.horizon': () => sent.some(m => m.op === 'load' && m.url === url),
                'jde.cassini': () => document.getElementById('busy')?.textContent.includes('probe.pdf'),
                'jde.buran': () => sent.some(m => m.action === 'jde_link' && m.target === 'pioneer'
                    && ['dockerRequest', 'dockerClosed'].includes(m.type) && m.data.session === session),
            };
            if (!effects[id]()) return phase('missing-effect', true);
            phase('received');
        }, 100);
    }
    const api = {
        getState() {}, setState() {},
        postMessage(message) {
            sent.push(message);
            if (message.action === 'ready') {
                phase('waiting-for-bridge');
                setTimeout(() => deliver(state), 0);
            } else if (message.action === 'relay' && message.operation === 'status') {
                setTimeout(() => deliver({ kind: 'response', id: message.id, ok: false, error: 'git_not_repository' }), 0);
            } else if (message.action === 'jde_links_ready') {
                if (ready || message.version !== 1) return phase('invalid-link-protocol', true);
                ready = true;
                setTimeout(handoff, 0);
            }
        }
    };
    window.acquireVsCodeApi = () => api;
}

function run(id, locale) {
    const html = fs.readFileSync('view.html', 'utf8');
    const state = JSON.parse(fs.readFileSync('state.json', 'utf8'));
    assert.equal(state.locale, locale);
    const host = path.resolve(__dirname, '../../../native/crates/app/src/workbench/jde_modules');
    const read = name => fs.readFileSync(path.join(host, name), 'utf8');
    const args = JSON.stringify([id, state]).replaceAll('<', '\\u003c');
    const harness = '<meta charset="utf-8">' + read('panel_csp.html') + '<script nonce="JDE_NONCE">'
        + read('links/bridge.js') + '\n;(' + exercise.toString() + ')(...' + args + ');</script>';
    assert.equal(html.split('<!--CSP-->').length, 2);
    const file = path.resolve('handoff.html');
    fs.writeFileSync(file, html.replace('<!--CSP-->', () => harness), { flag: 'wx', mode: 0o600 });
    const chrome = process.env.CHROMIUM || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
    const result = spawnSync(chrome, [
        '--headless', '--disable-background-networking', '--disable-sync', '--disable-extensions',
        '--disable-default-apps', '--no-first-run', '--no-default-browser-check', '--disable-gpu',
        '--host-resolver-rules=MAP * ~NOTFOUND', '--user-data-dir=' + path.resolve('browser'),
        '--virtual-time-budget=1200', '--dump-dom', pathToFileURL(file).href,
    ], { encoding: 'utf8', timeout: 15000, maxBuffer: 8 * 1024 * 1024 });
    if (result.error) throw result.error;
    assert.equal(result.status, 0, 'Headless Chrome failed');
    // Test the root element only. Never print the DOM or module state in CI.
    const status = result.stdout.match(/<html\b[^>]*\bdata-smoke="([^"]+)"/i)?.[1];
    assert.equal(status, 'received', id + ' ' + locale + ': missing handoff effect');
}

if (require.main === module) run(...process.argv.slice(2));
