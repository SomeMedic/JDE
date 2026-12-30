/* Optional real Chromium check. Supply RELAY_PLAYWRIGHT_PATH and RELAY_CHROMIUM. */
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const assert = require('node:assert/strict');
const { pathToFileURL } = require('node:url');
const { chromium } = require(process.env.RELAY_PLAYWRIGHT_PATH || 'playwright');
const read = name => fs.readFileSync(path.join(__dirname, name), 'utf8');
const temporary = fs.mkdtempSync(path.join(os.tmpdir(), 'jde-relay-browser-'));
const screenshotDir = process.env.RELAY_SCREENSHOT_DIR;
const distribution = values => { const sorted = values.slice().sort((a, b) => a - b); return { min: sorted[0], median: sorted[Math.floor(sorted.length / 2)], p95: sorted[Math.min(sorted.length - 1, Math.ceil(sorted.length * .95) - 1)], max: sorted.at(-1), samples: sorted.length }; };
const html = read('index.html').replace('<!--CSP-->', '').replace('<!--LOGO-->', fs.readFileSync(path.join(__dirname, '../../../port/preview/icons/pebble/relay.svg'), 'utf8')).replace('<!--STYLE-->', '<style>' + read('style.css') + '\n:root { --vscode-font-family: "JDE Halo Sans", system-ui, sans-serif; --vscode-font-size: 14px; --vscode-editor-font-family: "JDE Halo Mono", monospace; }</style>').replace('<!--MODEL-->', '<script>' + read('model.js') + '</script>').replace('<!--SCRIPT-->', '<script>' + read('app.js') + '</script>');
fs.writeFileSync(path.join(temporary, 'index.html'), html);

(async () => {
    let browser;
    try {
        browser = await chromium.launch({ executablePath: process.env.RELAY_CHROMIUM, headless: true });
        const page = await browser.newPage({ viewport: { width: 1280, height: 800 }, reducedMotion: 'reduce' });
        const errors = [], externalRequests = []; page.on('pageerror', value => errors.push(value.message));
        const contextAction = async name => { await page.getByRole('button', { name: /^(Действия репозитория|Repository Actions)( ·|$)/ }).click(); await page.getByRole('button', { name, exact: true }).click(); };
        page.on('request', request => { if (/^https?:/i.test(request.url())) externalRequests.push(request.url()); });
        await page.addInitScript(() => {
            // Fixture RPC is test-only. Production does not invent Git state.
            window.fixture = { messages: [], active: 0, concurrent: false, saved: null, staged: true, failCommit: true, globalStaged: 20000, globalConflicts: 0, allUnstaged: false };
            window.jdeLinks = {
                bind(host, receive) {
                    if (!host.postMessage || window.fixture.receive) throw Error('Invalid link binding');
                    window.fixture.receive = receive;
                },
                send(target, type, data) { window.fixture.link = { target, type, data }; }
            };
            const imageBytes = Array.from(atob('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aLuoAAAAASUVORK5CYII='), char => char.charCodeAt(0));
            const createUrl = URL.createObjectURL, revokeUrl = URL.revokeObjectURL;
            const imageUrls = new Set(); window.fixture.imageUrls = imageUrls;
            URL.createObjectURL = value => { const url = createUrl(value); imageUrls.add(url); return url; };
            URL.revokeObjectURL = value => { imageUrls.delete(value); revokeUrl(value); };
            const patch = 'diff --git a/file.rs b/file.rs\n--- a/file.rs\n+++ b/file.rs\n@@ -1,10000 +1,10000 @@\n' + Array.from({ length: 10000 }, (_, i) => '-old-' + i + '\n+new-' + i).join('\n') + '\n';
            const records = Array.from({ length: 20000 }, (_, i) => ({ path: i ? 'src/file-' + i + '.rs' : '<img src=x onerror=alert(1)>.rs', indexStatus: 'M', worktreeStatus: 'M', staged: true, unstaged: true }));
            records[1].path = 'art/planet.png';
            const state = args => ({ initialized: true, repository: { path: '.', name: 'Apollo Fixture', branch: 'main', ahead: 2, behind: 0, ...window.fixture.repository }, repositories: [{ path: '.', name: 'Apollo Fixture' }], files: args.conflictsOnly ? [{ path: 'src/conflict.rs', conflict: true, indexStatus: 'U', worktreeStatus: 'U' }] : records.slice(args.offset || 0, (args.offset || 0) + (args.limit || 500)).map(value => window.fixture.allUnstaged ? { ...value, staged: false, indexStatus: ' ' } : value), total: args.conflictsOnly ? 1 : records.length, totalAll: records.length, stagedTotal: window.fixture.globalStaged, conflictTotal: window.fixture.globalConflicts, hasMore: args.conflictsOnly ? false : (args.offset || 0) + (args.limit || 500) < records.length, branches: [{ name: 'main', current: true }, { name: 'feature', current: false }], remotes: [{ name: 'origin', url: 'https://github.com/example/relay.git' }] });
            window.fixture.pushStatus = () => window.dispatchEvent(new MessageEvent('message', { data: { kind: 'state', state: state({}) } }));
            const reply = (message, result, error) => window.dispatchEvent(new MessageEvent('message', { data: { kind: 'response', id: message.id, ok: !error, result, error } }));
            window.acquireVsCodeApi = () => ({ getState: () => ({}), setState: value => { window.fixture.viewState = value; }, postMessage: message => {
                window.fixture.messages.push(message);
                if (message.action === 'ready') { setTimeout(() => window.dispatchEvent(new MessageEvent('message', { data: { kind: 'state', locale: 'ru', state: { initialized: false, repository: { path: '.', name: 'Apollo Fixture', branch: 'main' }, files: [], drafts: { '.': { summary: 'Восстановленный черновик', description: '', coauthors: '' } }, preferences: { diffMode: 'unified' } } } })), 0); return; }
                if (message.action === 'persist') { window.fixture.saved = message.state; return; }
                if (message.action !== 'relay') return;
                const op = message.operation, args = message.args || {};
                if (op !== 'cancel') { window.fixture.active++; if (window.fixture.active > 1) window.fixture.concurrent = true; }
                const respond = () => {
                    if (op !== 'cancel') window.fixture.active--;
                    if (op === 'status' && window.noGit) reply(message, null, 'git_not_repository');
                    else if (op === 'status') reply(message, state(args));
                    else if (op === 'diff') reply(message, window.fixture.emptyDiff ? { patch: '' } : args.path.endsWith('.png') ? { binary: true } : { patch });
                    else if (op === 'image_blob') { const bytes = imageBytes.slice(args.offset, args.offset + 17); reply(message, { bytes, mime: 'image/png', identity: 'fixture-image-' + args.source, offset: args.offset, total: imageBytes.length, hasMore: args.offset + bytes.length < imageBytes.length }); }
                    else if (op === 'commit' && window.fixture.failCommit) reply(message, null, 'git_test_commit_rejected');
                    else if (op === 'create_branch' && args.name === 'already-exists') reply(message, null, 'git_branch_exists');
                    else if (op === 'revert') {
                        window.dispatchEvent(new MessageEvent('message', { data: { kind: 'state', state: { ...state({}), files: [{ path: 'notes.md', indexStatus: '?', worktreeStatus: '?' }], total: 1, totalAll: 1, hasMore: false, stagedTotal: 0 } } }));
                        reply(message, null, 'git_worktree_not_clean');
                    }
                    else if (op === 'branches_page') reply(message, { items: Array.from({ length: 500 }, (_, i) => ({ name: i === 1 ? 'feature/' + 'long-branch-name/'.repeat(16) : i ? 'feature-' + ((args.offset || 0) + i) : 'main', current: !i })), hasMore: (args.offset || 0) < 500 });
                    else if (op === 'history' || op === 'compare') reply(message, { commits: Array.from({ length: 100 }, (_, i) => ({ oid: String((args.skip || 0) + i).padStart(40, 'a'), summary: 'Commit ' + i, author: 'Fixture', date: '2026-01-01' })), hasMore: true });
                    else if (op === 'commit_files') reply(message, { files: [{ path: 'file.rs', status: 'M' }] });
                    else if (op === 'github_status') reply(message, { connected: false });
                    else if (op === 'get_config') reply(message, { 'user.name': 'Fixture', 'user.email': 'fixture@example.invalid' });
                    else if (op === 'publish_repository') reply(message, null, { code: 'publish_partial', recovery: { repo: '.', branch: 'main', originConfigured: true, remoteCreated: true, repository: { cloneUrl: 'https://github.com/example/fixture.git' } } });
                    else if (op === 'pull_requests') reply(message, { pull_requests: [{ number: 123, title: 'Проверка длинного заголовка '.repeat(24), head: 'feature', base: 'main', state: 'open' }], hasMore: false });
                    else reply(message, { ok: true });
                };
                if (op === 'history' && window.fixture.holdNextHistory) {
                    window.fixture.holdNextHistory = false;
                    window.fixture.releaseHistory = respond;
                } else setTimeout(respond, 12);
            } });
        });
        await page.goto(pathToFileURL(path.join(temporary, 'index.html')).href);
        await page.waitForSelector('.code-row.changed');
        await page.evaluate(() => document.fonts.ready);
        const proposal = { source: 'mission', type: 'branch', data: { task: 'ATL-142', branch: 'task/atl-142' } };
        const receive = message => page.evaluate(message => window.fixture.receive(message), message);
        const writes = () => page.evaluate(() => window.fixture.messages.filter(message => ['create_branch', 'switch_branch'].includes(message.operation)));
        await receive(proposal);
        assert.equal(await page.locator('#modal input').inputValue(), proposal.data.branch);
        await page.keyboard.press('Escape');
        assert.deepEqual(await writes(), []);
        await receive(proposal);
        const create = page.locator('#modal').getByRole('button', { name: 'Создать ветку', exact: true });
        await page.fill('#modal input', 'bad..name');
        await create.click();
        assert.deepEqual(await writes(), []);
        await page.fill('#modal input', 'already-exists');
        await create.click();
        await page.waitForFunction(() => document.querySelector('#modal .dialog-error')?.textContent);
        assert.equal(await page.evaluate(() => window.fixture.link), undefined);
        await page.fill('#modal input', 'fix/atl-142');
        await create.click();
        await page.waitForFunction(() => window.fixture.link);
        assert.deepEqual((await writes()).map(x => x.args), [
            { repo: '.', name: 'already-exists', start: 'HEAD' }, { repo: '.', name: 'fix/atl-142', start: 'HEAD' }
        ]);
        assert.deepEqual(await page.evaluate(() => window.fixture.link), { target: 'mission', type: 'branchCreated', data: { task: 'ATL-142', branch: 'fix/atl-142' } });
        assert.ok(await page.evaluate(() => document.fonts.size >= 3), 'bundled Halo fonts were not registered');
        assert.equal(await page.locator('.toolbar .relay-mark, .toolbar .repository-button, .toolbar .branch-button').count(), 0, 'module toolbar repeats JDE project chrome');
        assert.equal(await page.locator('.statusbar').count(), 0, 'idle module footer repeats native status');
        assert.ok(await page.locator('.toolbar').evaluate(node => node.getBoundingClientRect().height <= 44), 'module toolbar is not compact');
        assert.ok(await page.evaluate(() => [...document.fonts].every(font => /^"?JDE Halo (Sans|Mono)"?$/.test(font.family))), 'embedded font names differ from the host');
        assert.ok(await page.locator('.tab').first().evaluate(node => getComputedStyle(node).fontFamily.includes('JDE Halo Sans') && getComputedStyle(node).fontSize === '14px'), 'tab does not use host UI font settings');
        const alternateRepository = { path: 'registered/another-project', name: 'Registered Project With a Long Distinct Name', branch: 'feature/' + 'long-operation-scope/'.repeat(12) };
        await page.evaluate(value => { window.fixture.repository = value; window.fixture.pushStatus(); }, alternateRepository);
        await receive(proposal);
        assert.equal(await page.locator('#modal[open]').count(), 0, 'Mission proposal targets the project root only');
        const scope = page.locator('.repository-context');
        assert.equal(await scope.count(), 1, 'toolbar does not show the active Apollo operation scope');
        assert.ok((await scope.innerText()).includes(alternateRepository.name), 'active repository is hidden behind native workspace chrome');
        assert.equal(await scope.getAttribute('title'), alternateRepository.name + ' · ' + alternateRepository.branch);
        assert.ok((await scope.getAttribute('aria-label')).includes(alternateRepository.branch), 'full operation scope is missing from accessible name');
        assert.ok(await scope.evaluate(node => { const label = node.querySelector('.scope-branch'); return label.scrollWidth > label.clientWidth && getComputedStyle(label).textOverflow === 'ellipsis' && node.getBoundingClientRect().right <= innerWidth; }), 'long scope is not safely truncated');
        await scope.click();
        assert.equal(await page.getByRole('button', { name: 'Репозиторий: ' + alternateRepository.name, exact: true }).count(), 1, 'scoped button lost repository menu actions');
        await page.keyboard.press('Escape');
        await page.setViewportSize({ width: 480, height: 800 });
        assert.ok(await scope.evaluate(node => node.getBoundingClientRect().width <= 40 && node.getBoundingClientRect().right <= innerWidth), 'compact scope button crowds task tabs');
        assert.ok((await scope.getAttribute('aria-label')).includes(alternateRepository.name), 'compact scope lost accessible repository identity');
        await page.setViewportSize({ width: 1280, height: 800 });
        await page.evaluate(() => { delete window.fixture.repository; window.fixture.pushStatus(); });
        await page.waitForSelector('.code-row.changed');
        assert.deepEqual(await page.locator('.changes-content').evaluate(node => [...node.children].map(child => child.dataset.pane)), ['detail', 'review'], 'Changes DOM and visual pane order differ');
        await page.getByRole('tab', { name: /^Изменения/ }).focus(); await page.keyboard.press('ArrowRight');
        await page.waitForSelector('.history-row');
        assert.equal(await page.evaluate(() => document.activeElement?.dataset.focus || document.activeElement?.outerHTML.slice(0, 180)), 'section-history', 'tab navigation lost focus during rerender');
        await page.keyboard.press('ArrowLeft'); await page.waitForSelector('.code-row.changed');
        await page.evaluate(() => document.documentElement.style.setProperty('--vscode-editor-font-size', '17px'));
        for (const size of [12, 18]) {
            await page.evaluate(value => document.documentElement.style.setProperty('--vscode-font-size', value + 'px'), size);
            assert.equal(await page.locator('.code-row.changed').first().evaluate(node => getComputedStyle(node).fontSize), '17px', 'UI scaling changed the independently configured diff font');
            assert.ok(await page.locator('.code-row.changed').first().evaluate(node => node.scrollHeight <= 23), '17px editor font escaped the virtual row');
        }
        await page.evaluate(() => { document.documentElement.style.setProperty('--vscode-font-size', '14px'); document.documentElement.style.setProperty('--vscode-editor-font-size', '14px'); });
        assert.equal(await page.locator('img').count(), 0, 'untrusted filename became markup');
        assert.ok(await page.locator('.code-row').count() < 80, 'diff was not virtualized');
        assert.ok(await page.locator('.file-row').count() < 60, 'files were not virtualized');
        assert.equal(await page.locator('[data-focus="summary"]').inputValue(), 'Восстановленный черновик');
        if (screenshotDir) { fs.mkdirSync(screenshotDir, { recursive: true }); await page.screenshot({ path: path.join(screenshotDir, 'relay-moon-ru.png') }); }
        const measured = await page.evaluate(async () => {
            const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
            const intervals = [], latencies = []; let peak = 0, prior = await frame();
            const scroller = document.querySelector('.diff');
            for (let i = 0; i < 120; i++) {
                scroller.scrollTop = i * (scroller.scrollHeight - scroller.clientHeight) / 119;
                const next = await frame(); intervals.push(next - prior); prior = next;
                peak = Math.max(peak, document.querySelectorAll('.code-row').length);
            }
            for (let i = 0; i < 24; i++) {
                const node = document.querySelector('[data-focus="file-filter"]'), start = performance.now();
                node.value = i % 2 ? '' : 'file-1'; node.dispatchEvent(new Event('input', { bubbles: true }));
                await frame(); await frame(); latencies.push(performance.now() - start);
            }
            let mutations = 0; const priorMessages = window.fixture.messages.length;
            const observer = new MutationObserver(records => { mutations += records.length; }); observer.observe(document.querySelector('#relay'), { subtree: true, childList: true, attributes: true, characterData: true });
            await new Promise(resolve => setTimeout(resolve, 1100)); observer.disconnect();
            return { intervals, latencies, peakDiffRows: peak, idleMs: 1100, idleMutations: mutations, idleBridgeMessages: window.fixture.messages.length - priorMessages };
        });
        const measurements = { environment: { platform: process.platform, architecture: process.arch, cpu: os.cpus()[0]?.model, logicalCpus: os.cpus().length, memoryBytes: os.totalmem(), browser: browser.version(), node: process.version }, workload: { loadedFiles: 500, totalFiles: 20000, diffRows: 20001, viewport: '1280x800', reducedMotion: true, fixture: true }, frameIntervalMs: distribution(measured.intervals), syntheticInputToTwoAnimationFramesMs: distribution(measured.latencies), peakDiffRows: measured.peakDiffRows, idle: { durationMs: measured.idleMs, mutations: measured.idleMutations, bridgeMessages: measured.idleBridgeMessages }, limits: 'Headless Chromium fixture measurements, not native JDE FPS. Synthetic input latency ends after two requestAnimationFrame callbacks; it is a paint opportunity estimate, not GPU-present timing.' };
        assert.ok(measured.peakDiffRows < 80);
        await page.locator('[data-focus="summary"]').fill('Рабочий черновик');
        await page.waitForFunction(() => window.fixture.saved?.drafts?.['.']?.summary === 'Рабочий черновик');
        await page.locator('[data-commit-submit]').click();
        await page.waitForFunction(() => document.querySelector('.error-panel')?.textContent.includes('git_test_commit_rejected'));
        assert.equal(await page.locator('[data-focus="summary"]').inputValue(), 'Рабочий черновик');
        await page.getByRole('button', { name: 'Закрыть сообщение' }).click();
        await page.evaluate(() => { window.fixture.globalStaged = 1; window.fixture.allUnstaged = true; });
        await contextAction('Обновить состояние');
        await page.waitForFunction(() => document.querySelector('.selection-copy')?.textContent.includes('Всего в индексе: 1'));
        assert.equal(await page.locator('[data-commit-submit]').isEnabled(), true, 'staged file outside first page was ignored');
        assert.ok((await page.getByRole('tab', { name: /^Изменения/ }).textContent()).includes('20000'));
        await page.evaluate(() => { window.fixture.globalConflicts = 1; });
        await contextAction('Обновить состояние');
        await page.getByRole('button', { name: 'Открыть конфликты', exact: true }).click();
        await page.getByRole('button', { name: 'src/conflict.rs', exact: true }).waitFor();
        assert.equal(await page.locator('[data-commit-submit]').isDisabled(), true, 'global conflict did not block commit');
        assert.ok(await page.evaluate(() => window.fixture.messages.some(value => value.operation === 'status' && value.args.conflictsOnly === true)));
        await page.evaluate(() => { window.fixture.globalConflicts = 0; window.fixture.globalStaged = 20000; window.fixture.allUnstaged = false; });
        await page.getByRole('tab', { name: /^Изменения/ }).click();
        // The performance sweep leaves the list at the bottom. Its first mounted row
        // can be outside the viewport and get recycled when the browser focuses it.
        const diff = page.locator('.diff');
        await diff.evaluate(node => { node.scrollTop = 0; });
        const changed = diff.locator('.code-row.changed').filter({ hasText: 'old-0' });
        await changed.press('Space');
        assert.equal(await diff.locator('.code-row.chosen').count(), 1);
        assert.equal(await changed.getAttribute('aria-checked'), 'true');
        assert.ok(await changed.evaluate(node => node === document.activeElement));
        await page.keyboard.press('ArrowDown');
        assert.equal(await diff.locator('.code-row:focus .code').textContent(), 'new-0');
        assert.ok(await diff.locator('.virtual-spacer').evaluate(node => parseInt(node.style.height, 10)) >= 460000);
        await diff.evaluate(node => { node.scrollTop = node.scrollHeight - node.clientHeight; });
        await diff.locator('.code-row:last-child').getByText('new-9999', { exact: true }).waitFor();
        assert.ok(await diff.locator('.code-row').count() < 80, 'diff was not virtualized after scrolling');
        await page.getByRole('button', { name: 'art/planet.png', exact: true }).click();
        await page.waitForFunction(() => document.querySelectorAll('.image-review img').length === 2);
        assert.equal(await page.evaluate(() => window.fixture.imageUrls.size), 2);
        assert.equal(await page.locator('.image-review img').first().evaluate(node => node.complete && node.naturalWidth === 1), true);
        await page.getByRole('button', { name: 'Наложение', exact: true }).click();
        await page.getByRole('slider', { name: 'Положение сравнения' }).evaluate(node => { node.value = 72; node.dispatchEvent(new Event('input', { bubbles: true })); });
        assert.equal(await page.locator('.image-comparison').evaluate(node => node.style.getPropertyValue('--image-position')), '72%');
        await page.getByRole('button', { name: '<img src=x onerror=alert(1)>.rs', exact: true }).click(); await page.waitForSelector('.code-row.changed');
        assert.equal(await page.evaluate(() => window.fixture.imageUrls.size), 0, 'old raster blob URLs were retained');
        await page.getByRole('tab', { name: 'Ветки', exact: true }).click(); await page.waitForSelector('.list-card');
        assert.ok(await page.locator('.list-card').nth(1).evaluate(node => { const title = node.querySelector('strong'); return getComputedStyle(title).textOverflow === 'ellipsis' && title.getBoundingClientRect().right <= node.getBoundingClientRect().right && node.scrollHeight <= 70; }), 'long branch title escaped its virtual row');
        assert.ok(await page.locator('.list-card').count() < 40);
        const moreBranches = page.getByRole('button', { name: 'Загрузить ещё', exact: true });
        await moreBranches.click();
        await moreBranches.waitFor({ state: 'detached' });
        await receive({ source: 'mission', type: 'resource', data: { type: 'branch', id: 'feature-123', label: 'feature-123' } });
        await page.getByText('feature-123', { exact: true }).waitFor();
        await page.getByRole('button', { name: 'Действия ветки', exact: true }).click();
        await page.getByRole('button', { name: 'Связать с задачей Mission', exact: true }).click();
        assert.deepEqual(await page.evaluate(() => window.fixture.link), { target: 'mission', type: 'attach', data: { type: 'branch', id: 'feature-123', label: 'feature-123' } });
        const linkedOid = 'b'.repeat(40);
        await receive({ source: 'mission', type: 'resource', data: { type: 'commit', id: linkedOid, label: linkedOid } });
        await page.getByText(linkedOid.slice(0,12), { exact: true }).waitFor();
        await page.getByRole('button', { name: 'Действия коммита', exact: true }).click();
        await page.getByRole('button', { name: 'Связать с задачей Mission', exact: true }).click();
        assert.deepEqual(await page.evaluate(() => window.fixture.link), { target: 'mission', type: 'attach', data: { type: 'commit', id: linkedOid, label: 'Git · ' + linkedOid.slice(0,12) } });
        assert.equal((await writes()).length, 2, 'following links must not change the working branch');
        await page.getByRole('tab', { name: 'Ветки', exact: true }).click();
        await page.getByRole('tab', { name: 'История', exact: true }).click();
        await page.waitForSelector('.history-row');
        assert.deepEqual(await page.locator('.history-content').evaluate(node => [...node.children].map(child => child.dataset.pane)), ['detail', 'review'], 'History reverses the Changes topology');
        await page.locator('.commit-details').waitFor();
        if (screenshotDir) {
            await page.screenshot({ path: path.join(screenshotDir, 'relay-history-1280.png') });
            await page.setViewportSize({ width: 480, height: 800 });
            await page.getByRole('button', { name: 'Коммиты', exact: true }).click();
            await page.screenshot({ path: path.join(screenshotDir, 'relay-history-list-480.png') });
            await page.locator('.history-row').first().click();
            assert.equal(await page.locator('.content > [data-pane="review"]').isVisible(), false);
            assert.equal(await page.getByRole('button', { name: 'Просмотр коммита', exact: true }).evaluate(node => node === document.activeElement), true, 'narrow history selection lost keyboard focus');
            await page.screenshot({ path: path.join(screenshotDir, 'relay-history-detail-480.png') });
            await page.setViewportSize({ width: 1280, height: 800 });
        }
        const selectedHistoryCommit = await page.locator('.history-row.selected').textContent();
        await page.getByRole('button', { name: 'Отменить коммит', exact: true }).click();
        await page.getByRole('button', { name: 'Подтвердить', exact: true }).click();
        await page.waitForFunction(() => document.querySelector('.error-panel')?.textContent.includes('Сначала сохраните изменения'));
        assert.equal(await page.locator('.commit-details').count(), 1, 'failed history mutation replaced commit details with an unrelated worktree diff');
        assert.equal(await page.locator('.history-row.selected').textContent(), selectedHistoryCommit, 'failed history mutation changed the selected commit');
        assert.equal(await page.locator('.diff').count(), 0, 'worktree diff appeared inside History after failed revert');
        await page.getByRole('button', { name: 'Закрыть сообщение' }).click();
        await page.locator('.commit-files .repository-item').first().click(); await page.waitForSelector('.code-row.changed');
        const historyDiffRequests = await page.evaluate(() => window.fixture.messages.filter(value => value.operation === 'diff').length);
        await page.evaluate(() => {
            window.fixture.pushStatus();
            // Let any diff scheduled by this status update reach the bridge.
            return new Promise(resolve => setTimeout(resolve, 0));
        });
        assert.equal(await page.locator('.sectionbar .path').textContent(), 'file.rs', 'status refresh changed the historical file selection');
        assert.equal(await page.evaluate(() => window.fixture.messages.filter(value => value.operation === 'diff').length), historyDiffRequests, 'worktree status requested a different historical diff');
        assert.ok(await page.evaluate(() => window.fixture.messages.filter(value => value.operation === 'diff').at(-1)?.args.commit), 'historical diff was requested without its commit');
        await page.getByRole('button', { name: 'Вернуться к коммиту', exact: true }).click();
        for (let i = 1; i < 32; i++) {
            await page.getByRole('button', { name: 'Загрузить ещё', exact: true }).click();
            await page.waitForFunction(skip => window.fixture.messages.some(value => value.operation === 'history' && value.args.skip === skip), i * 100);
        }
        await page.getByRole('button', { name: 'К новым коммитам', exact: true }).waitFor();
        await page.waitForFunction(() => document.querySelector('.history-pane')?.textContent.includes('201–3200'));
        assert.ok((await page.locator('.history-pane').textContent()).includes('201–3200'), 'history cursor stopped at its memory bound');
        assert.ok(await page.locator('.history-row').count() < 40, 'history window rendered all loaded rows');
        // A slow runner can take longer to click the next tab than to fetch history.
        // Hold this response until Changes is mounted, then drain the serialized bridge.
        const detailReadsBeforeLeaving = await page.evaluate(() => {
            window.fixture.holdNextHistory = true;
            return window.fixture.messages.filter(value => value.operation === 'commit_files').length;
        });
        await page.getByRole('button', { name: 'К новым коммитам', exact: true }).click();
        await page.waitForFunction(() => typeof window.fixture.releaseHistory === 'function');
        assert.equal(await page.evaluate(() => window.fixture.messages.filter(value => value.operation === 'history').at(-1).args.skip), 0);
        await page.getByRole('tab', { name: /^Изменения/ }).click();
        await page.locator('.changes-content').waitFor();
        await page.evaluate(() => {
            window.fixture.releaseHistory();
            delete window.fixture.releaseHistory;
        });
        await page.waitForFunction(() => window.fixture.active === 0);
        assert.equal(await page.evaluate(() => window.fixture.messages.filter(value => value.operation === 'commit_files').length), detailReadsBeforeLeaving, 'stale history response selected a commit after leaving History');
        await page.waitForSelector('.code-row.changed');
        await contextAction('Настройки Apollo');
        await page.waitForSelector('dialog[open]');
        const theme = page.getByRole('combobox', { name: 'Оформление', exact: true });
        for (const name of ['moon', 'eclipse', 'sea', 'frost', 'pine']) {
            await theme.selectOption(name); assert.ok(await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--bg').trim().length > 0));
        }
        await page.getByRole('combobox', { name: 'Язык', exact: true }).selectOption('en');
        await page.keyboard.press('Escape');
        assert.equal(await page.getByRole('tab', { name: /^Changes/ }).count(), 1);
        await page.evaluate(() => { window.fixture.emptyDiff = true; });
        await page.getByRole('button', { name: 'Working Tree', exact: true }).click();
        await page.getByRole('heading', { name: 'No Changes on This Side', exact: true }).waitFor();
        assert.equal(await page.locator('.empty').evaluate(node => [...node.childNodes].filter(child => child.nodeType === Node.TEXT_NODE && child.textContent.trim() === '0').length), 0, 'empty actions rendered a stray numeric zero');
        await page.evaluate(() => { window.fixture.emptyDiff = false; });
        await page.getByRole('button', { name: 'Working Tree', exact: true }).click(); await page.waitForSelector('.code-row.changed');
        await page.getByRole('button', { name: /^Repository Actions( ·|$)/ }).click();
        assert.equal(await page.locator('.dialog-body').evaluate(node => [...node.childNodes].filter(child => child.nodeType === Node.TEXT_NODE && child.textContent.trim() === '0').length), 0, 'absent dialog footer rendered a stray numeric zero');
        await page.getByRole('button', { name: 'Publish Repository…', exact: true }).click();
        await page.getByRole('checkbox', { name: 'I Reviewed the Files and Am Ready to Send Them to GitHub' }).check();
        await page.getByRole('button', { name: 'Publish', exact: true }).click();
        await page.waitForSelector('dialog .dialog-error button');
        assert.equal(await page.getByRole('button', { name: 'Retry Push', exact: true }).count(), 1);
        assert.equal(await page.getByRole('button', { name: 'Publish', exact: true }).isDisabled(), true);
        await page.keyboard.press('Escape');
        for (const width of [1280, 900, 700, 630, 480]) {
            await page.setViewportSize({ width, height: 800 });
            await page.waitForFunction(width => innerWidth === width, width);
            if (width <= 760) await page.getByRole('button', { name: 'Files and Commit', exact: true }).click();
            const geometry = await page.evaluate(() => ({ scroll: document.documentElement.scrollWidth, width: innerWidth, form: document.querySelector('.commit-form').getBoundingClientRect().toJSON() }));
            assert.ok(geometry.scroll <= width, 'horizontal page overflow at ' + width);
            assert.ok(geometry.form.bottom <= 800 && geometry.form.left >= 0, 'commit form escaped viewport at ' + width);
            assert.equal(await page.locator('.content > [data-pane]:visible').count(), width <= 760 ? 1 : 2, 'narrow layout did not expose one useful pane');
            if (screenshotDir) { fs.mkdirSync(screenshotDir, { recursive: true }); await page.screenshot({ path: path.join(screenshotDir, 'relay-' + width + '.png') }); }
            if (width <= 760) {
                await page.locator('.file-row').first().click();
                assert.equal(await page.locator('.content > [data-pane="detail"]').isVisible(), true);
                assert.equal(await page.locator('.content > [data-pane="review"]').isVisible(), false);
                assert.equal(await page.getByRole('button', { name: 'File Diff', exact: true }).getAttribute('aria-pressed'), 'true');
                if (screenshotDir) await page.screenshot({ path: path.join(screenshotDir, 'relay-diff-' + width + '.png') });
            }
        }
        await page.setViewportSize({ width: 1280, height: 800 });
        await page.getByRole('tab', { name: 'Pull Requests', exact: true }).click(); await page.waitForSelector('.list-card');
        for (const size of [12, 18]) {
            await page.evaluate(value => document.documentElement.style.setProperty('--vscode-font-size', value + 'px'), size);
            assert.equal(await page.locator('.tab').first().evaluate(node => getComputedStyle(node).fontSize), size + 'px');
            assert.ok(await page.locator('.list-card').first().evaluate(node => node.scrollHeight <= 70), 'long PR title escaped its virtual row at UI size ' + size);
        }
        await page.evaluate(() => document.documentElement.style.setProperty('--vscode-font-size', '14px'));
        await page.evaluate(() => document.documentElement.style.setProperty('--vscode-font-family', 'Georgia, serif'));
        assert.ok(await page.locator('.tab').first().evaluate(node => getComputedStyle(node).fontFamily.startsWith('Georgia')), 'custom host UI font was ignored');
        await page.evaluate(() => document.documentElement.style.setProperty('--vscode-font-family', '"JDE Halo Sans", system-ui, sans-serif'));
        if (screenshotDir) {
            await page.setViewportSize({ width: 1280, height: 900 });
            await page.evaluate(() => {
                const gallery = document.createElement('div'); gallery.id = 'logo-review'; gallery.style.cssText = 'position:fixed;inset:0;z-index:100;background:#202632;display:grid;grid-template-columns:repeat(5,1fr);padding:24px;gap:12px;';
                for (const [name, background] of [['Moon','#2b3242'],['Eclipse','#13171e'],['Sea','#e0eee8'],['Frost','#e3ecf7'],['Pine','#1d3632']]) {
                    const cell = document.createElement('div'); cell.style.cssText = 'background:' + background + ';border-radius:16px;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:28px;';
                    const title = document.createElement('strong'); title.textContent = name; title.style.color = ['Sea','Frost'].includes(name) ? '#273f3b' : '#dce5f6'; cell.append(title);
                    for (const size of [16,24,96,128]) { const mark = document.querySelector('#relay-logo').content.firstElementChild.cloneNode(true); mark.style.width = size + 'px'; mark.style.height = size + 'px'; cell.append(mark); }
                    gallery.append(cell);
                }
                document.body.append(gallery);
            });
            await page.screenshot({ path: path.join(screenshotDir, 'relay-logo-five-themes.png') });
            await page.locator('#logo-review').evaluate(node => node.remove());
        }
        assert.equal(await page.evaluate(() => window.fixture.concurrent), false, 'parallel single-job bridge requests');
        await page.addInitScript(() => { window.noGit = true; });
        await page.reload();
        await page.waitForFunction(() => !!window.fixture.receive);
        await receive(proposal);
        assert.match(await page.locator('#notice').innerText(), /репозиторием Git/);
        assert.deepEqual(await writes(), []);
        assert.equal(await page.locator('#modal[open]').count(), 0);
        assert.deepEqual(errors, [], 'browser runtime errors');
        assert.deepEqual(externalRequests, [], 'offline UI made an external network request');
        const unconnected = await browser.newPage(); await unconnected.goto(pathToFileURL(path.join(temporary, 'index.html')).href);
        assert.equal(await unconnected.getByRole('heading', { name: 'Apollo Runs Inside JDE' }).count(), 1);
        assert.equal(await unconnected.locator('.file-row').count(), 0, 'unconnected view invented a repository');
        assert.equal(await unconnected.locator('.empty').evaluate(node => [...node.childNodes].filter(child => child.nodeType === Node.TEXT_NODE && child.textContent.trim() === '0').length), 0, 'offline empty state rendered a stray numeric zero');
        await unconnected.close();
        if (screenshotDir) fs.writeFileSync(path.join(screenshotDir, 'measurements.json'), JSON.stringify(measurements, null, 2));
        console.log('Apollo browser smoke passed: integrated shell, RU/EN, 5 themes, host fonts12–18px, draft/error recovery, serialized RPC, hostile text,20k diff rows, raster diff, history pagination/isolation, keyboard,5 viewport sizes.');
        console.log(JSON.stringify(measurements));
    } finally { await browser?.close(); fs.rmSync(temporary, { recursive: true, force: true }); }
})().catch(error => { console.error(error); process.exitCode = 1; });
