/* Run with node --test modules/relay/ui/model.test.cjs. No installed packages. */
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const M = require('./model.js');

test('Mission branches remain valid when the suggested name is edited in Apollo', () => {
    for (const name of ['task/jde-5', 'task/задача-5', 'a'.repeat(255)]) assert.equal(M.validMissionBranch(name), true);
    for (const name of ['', '-', undefined, 'HEAD', '@', '-x', 'a@{b', 'a/b.lock', 'a\\b', 'a:b', 'a?b',
        'a/', 'a//b', 'a/..', 'a/.b', 'a..b', 'a.', 'a*b', 'b\nc', 'a b', 'a[b', 'я'.repeat(128)]) {
        assert.equal(M.validMissionBranch(name), false, String(name));
    }
});

function fixture(run) {
    const cwd = fs.mkdtempSync(path.join(os.tmpdir(), 'jde-relay-ui-'));
    const git = (...args) => execFileSync('git', args, { cwd, encoding: 'utf8', stdio: ['pipe', 'pipe', 'pipe'] });
    const write = content => fs.writeFileSync(path.join(cwd, 'file.txt'), content);
    const apply = (patch, reverse = false) => execFileSync('git', ['apply', '--cached', ...(reverse ? ['--reverse'] : []), '--recount', '-'], { cwd, input: patch, encoding: 'utf8', stdio: ['pipe', 'pipe', 'pipe'] });
    try { git('init', '-q'); git('config', 'user.name', 'Apollo Test'); git('config', 'user.email', 'relay@example.invalid'); run({ git, write, apply, cwd }); }
    finally { fs.rmSync(cwd, { recursive: true, force: true }); }
}
function sources(patch, texts) { return M.parsePatch(patch).rows.filter(row => texts.includes(row.text) && ['add', 'remove'].includes(row.kind)).map(row => row.source); }

test('virtual range remains bounded, including end and negative scroll', () => {
    assert.deepEqual(M.windowRange(0, 0, 600, 23), { start: 0, end: 0, total: 0 });
    for (const scroll of [-100, 0, 150000, 1e9]) {
        const range = M.windowRange(50000, scroll, 700, 23);
        assert.ok(range.start >= 0 && range.end <= 50000);
        assert.ok(range.end >= range.start && range.end - range.start <= 48);
    }
});

test('bounded page windows retain an independent cursor beyond their memory limit', () => {
    let items = [], fetched = 0;
    for (let page = 0; page < 35; page++) {
        const batch = Array.from({ length: 100 }, (_, i) => fetched + i);
        const next = M.appendPageWindow(items, batch, fetched, 3000);
        items = next.items; fetched = next.fetched;
        assert.ok(items.length <= 3000);
        assert.equal(fetched, (page + 1) * 100);
        assert.equal(next.dropped, page >= 30 ? 100 : 0);
    }
    assert.equal(items[0], 500); assert.equal(items.at(-1), 3499);
    const empty = M.appendPageWindow(items, [], fetched, 3000);
    assert.equal(empty.fetched, fetched); assert.equal(empty.dropped, 0);
});

test('status normalization preserves independent staged and conflict states', () => {
    const value = M.normalizeState({ repository: '.', files: [{ path: 'a', x: 'M', y: 'M' }, { path: 'b', indexStatus: '?', worktreeStatus: '?' }, { path: 'c', x: 'U', y: 'U' }] });
    assert.equal(value.repository.path, '.'); assert.equal(value.files[0].staged, true);
    assert.equal(value.files[1].staged, false); assert.equal(value.files[2].conflict, true);
    assert.deepEqual(M.filterFiles(value.files, 'B').map(file => file.path), ['b']);
});

test('commit draft requires summary, validates coauthors and preserves paragraphs', () => {
    assert.throws(() => M.commitMessage(' ', '', ''), /empty_summary/);
    assert.throws(() => M.commitMessage('Change', '', 'invalid'), /invalid_coauthor/);
    assert.equal(M.commitMessage(' Change ', 'Details\nSecond line', 'Helper <helper@example.invalid>'), 'Change\n\nDetails\nSecond line\n\nCo-authored-by: Helper <helper@example.invalid>');
});

test('error presentation redacts URL credentials and access tokens', () => {
    assert.equal(M.displayError({ code: 'operation_busy' }), 'operation_busy');
    const text = M.displayError(new Error('https://user:password@example.invalid ghp_token123 github_pat_private123'));
    assert.ok(!text.includes('password') && !text.includes('token123') && !text.includes('private123'));
    assert.equal(M.displayError('x'.repeat(15000)).length, 12000);
});

test('line staging changes only the selected lines, preserving worktree', () => fixture(({ git, write, apply, cwd }) => {
    write('one\ntwo\nthree\nfour\n'); git('add', '.'); git('commit', '-qm', 'Initial');
    const working = 'ONE\ntwo\nTHREE\nfour\n'; write(working);
    const patch = git('diff', '--', 'file.txt');
    apply(M.selectedPatch(patch, sources(patch, ['one', 'ONE'])));
    assert.equal(git('show', ':file.txt'), 'ONE\ntwo\nthree\nfour\n');
    assert.equal(fs.readFileSync(path.join(cwd, 'file.txt'), 'utf8'), working);
    assert.match(git('diff', '--', 'file.txt'), /THREE/);
}));

test('partial staging of a new file creates only selected content', () => fixture(({ git, write, apply }) => {
    write('alpha\nbeta\ngamma\n');
    let raw;
    try { raw = git('diff', '--no-index', '--', '/dev/null', 'file.txt'); }
    catch (value) { assert.equal(value.status, 1); raw = value.stdout; }
    const patch = M.selectedPatch(raw, sources(raw, ['alpha', 'gamma']));
    apply(patch); assert.equal(git('show', ':file.txt'), 'alpha\ngamma\n');
}));

test('line unstaging preserves unselected staged changes and worktree', () => fixture(({ git, write, apply, cwd }) => {
    write('one\ntwo\nthree\nfour\n'); git('add', '.'); git('commit', '-qm', 'Initial');
    const working = 'ONE\ntwo\nTHREE\nfour\n'; write(working); git('add', '.');
    const patch = git('diff', '--cached', '--', 'file.txt');
    apply(M.selectedPatch(patch, sources(patch, ['one', 'ONE']), true), true);
    assert.equal(git('show', ':file.txt'), 'one\ntwo\nTHREE\nfour\n');
    assert.equal(fs.readFileSync(path.join(cwd, 'file.txt'), 'utf8'), working);
}));

test('partial selection handles independent hunks and shifted insertion offsets', () => fixture(({ git, write, apply }) => {
    const lines = Array.from({ length: 60 }, (_, i) => 'line-' + i);
    write(lines.join('\n') + '\n'); git('add', '.'); git('commit', '-qm', 'Initial');
    lines.splice(3, 0, 'insert-first', 'insert-unselected'); lines.splice(42, 0, 'insert-later'); write(lines.join('\n') + '\n');
    const patch = git('diff', '--', 'file.txt'); assert.ok(M.parsePatch(patch).hunks.length > 1);
    apply(M.selectedPatch(patch, sources(patch, ['insert-first', 'insert-later'])));
    const indexed = git('show', ':file.txt'); assert.ok(indexed.includes('insert-first\n') && indexed.includes('insert-later\n') && !indexed.includes('insert-unselected'));
}));

test('partial unstaging handles insertion-only hunks', () => fixture(({ git, write, apply }) => {
    write('one\ntwo\n'); git('add', '.'); git('commit', '-qm', 'Initial');
    write('zero\none\ntwo\nthree\n'); git('add', '.');
    const patch = git('diff', '--cached', '--', 'file.txt');
    apply(M.selectedPatch(patch, sources(patch, ['zero']), true), true);
    assert.equal(git('show', ':file.txt'), 'one\ntwo\nthree\n');
}));

test('partial deletion staging retains unselected original file content', () => fixture(({ git, write, apply, cwd }) => {
    write('alpha\nbeta\ngamma\n'); git('add', '.'); git('commit', '-qm', 'Initial');
    fs.unlinkSync(path.join(cwd, 'file.txt')); const patch = git('diff', '--', 'file.txt');
    apply(M.selectedPatch(patch, sources(patch, ['beta'])));
    assert.equal(git('show', ':file.txt'), 'alpha\ngamma\n');
}));

test('partial unstaging a new file retains unselected staged content', () => fixture(({ git, write, apply }) => {
    write('alpha\nbeta\ngamma\n'); git('add', '.');
    const patch = git('diff', '--cached', '--', 'file.txt');
    apply(M.selectedPatch(patch, sources(patch, ['beta']), true), true);
    assert.equal(git('show', ':file.txt'), 'alpha\ngamma\n');
}));

test('new and deleted files support selected complete hunks', () => fixture(({ git, write, apply }) => {
    write('alpha\nbeta\n'); git('add', '.'); git('commit', '-qm', 'Initial');
    fs.unlinkSync(path.join(git('rev-parse', '--show-toplevel').trim(), 'file.txt'));
    let patch = git('diff', '--', 'file.txt'); apply(M.selectedPatch(patch, sources(patch, ['alpha', 'beta'])));
    assert.equal(git('ls-files', 'file.txt'), '');
    git('reset', '--hard', '-q', 'HEAD');
    write('alpha\nbeta'); git('add', '.'); patch = git('diff', '--cached', '--', 'file.txt');
    const chosen = M.parsePatch(patch).rows.filter(row => ['add', 'remove'].includes(row.kind)).map(row => row.source);
    apply(M.selectedPatch(patch, chosen, true), true); assert.equal(git('show', ':file.txt'), 'alpha\nbeta\n');
}));
