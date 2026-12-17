// Exercise the running workbench and its bundled Git extension. Disk and the
// command-line index are independent witnesses, never a fallback for an IDE action.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { workspace, window, commands, extensions, ConfigurationTarget, Uri, WorkspaceEdit } = require('vscode');

const read = file => fs.readFileSync(file, 'utf8');
const samePath = (a, b) => fs.realpathSync(a) === fs.realpathSync(b);

async function until(test, reason) {
	const end = Date.now() + 10000;
	do {
		const result = test();
		if (result) return result;
		await new Promise(resolve => setTimeout(resolve, 75));
	} while (Date.now() < end);
	throw new Error(reason);
}

async function files(root, check) {
	const names = ['day-file.txt', 'day-renamed.txt', 'day-folder/day-renamed.txt'];
	const uris = names.map(name => Uri.file(path.join(root, name)));
	const contents = 'JDE • проверка\nsecond line\n';
	const locations = () => uris.map(uri => fs.existsSync(uri.fsPath));
	const verify = async (index, action) => {
		const expected = uris.map((_, i) => i === index);
		await until(() => locations().every((exists, i) => exists === expected[i]),
			action + ' failed, expected ' + (names[index] ?? 'all files removed'));
		if (index >= 0) assert.equal(read(uris[index].fsPath), contents);
		await check('files ' + action, { path: names[index] ?? null });
	};
	assert.ok(!locations().some(Boolean));
	const destination = Uri.file(path.join(root, 'day-folder'));
	assert.ok(!fs.existsSync(destination.fsPath));
	await workspace.fs.createDirectory(destination);
	for (const [i, action] of ['create', 'rename', 'move'].entries()) {
		const edit = new WorkspaceEdit();
		if (i === 0) edit.createFile(uris[i], { contents: Buffer.from(contents) });
		else edit.renameFile(uris[i - 1], uris[i]);
		assert.ok(await workspace.applyEdit(edit), action + ' rejected');
		await verify(i, action);
	}
	// Each workspace edit has a separate undo element on its affected resources.
	// Focus the actual destination so undo targets the file, never a previous tab.
	for (const i of [2, 1, 0]) {
		const editor = await window.showTextDocument(uris[i], { preview: true });
		assert.equal(editor.document.getText(), contents);
		await until(() => window.activeTextEditor?.document === editor.document, 'file did not take focus');
		await commands.executeCommand('undo');
		await verify(i - 1, ['undo create', 'undo rename', 'undo move'][i]);
	}
}

const primary = 'day-primary.txt';
const neighbor = 'day-neighbor.txt';
const committed = 'alpha\nstaged by JDE\n';
const other = 'untouched\nkeep this change\n';

async function sourceControl(root, git, check) {
	const api = (await extensions.getExtension('vscode.git').activate()).getAPI(1);
	const repo = await until(() => api.repositories.find(r => samePath(r.rootUri.fsPath, root)),
		'Git extension did not discover the sample repository');
	const file = name => path.join(repo.rootUri.fsPath, name);
	const original = git('rev-parse', 'HEAD').trim();
	assert.equal(git('diff', '--cached', '--name-only'), '');
	assert.equal(git('status', '--porcelain', '--', primary, neighbor), '');
	assert.equal(read(file(primary)), 'alpha\nbeta\n');
	assert.equal(read(file(neighbor)), 'untouched\n');
	await workspace.fs.writeFile(Uri.file(file(primary)), Buffer.from(committed));
	await workspace.fs.writeFile(Uri.file(file(neighbor)), Buffer.from(other));
	await repo.status();
	const diff = await repo.diff(false);
	assert.ok(diff.includes('-beta\n+staged by JDE') && diff.includes('+keep this change'), diff);
	await check('git working tree diff', { files: [primary, neighbor] });

	await repo.add([file(primary)]);
	await repo.status();
	assert.equal(git('diff', '--cached', '--name-only'), primary + '\n');
	assert.equal(git('show', ':' + primary), committed);
	const staged = await repo.diff(true);
	assert.ok(staged.includes('+staged by JDE') && !staged.includes('+keep this change'), staged);
	assert.ok((await repo.diff(false)).includes('+keep this change'));
	await check('git stage one file', { path: primary });

	const subject = 'Keep the adjacent draft out of this local commit';
	await repo.commit(subject, { all: false, signCommit: false, postCommitCommand: null });
	assert.equal(git('rev-parse', 'HEAD^').trim(), original);
	assert.equal(git('log', '-1', '--format=%s').trim(), subject);
	assert.equal(git('diff', '--name-only', 'HEAD^', 'HEAD'), primary + '\n');
	assert.equal(git('show', 'HEAD:' + primary), committed);
	assert.equal(git('show', 'HEAD:' + neighbor), 'untouched\n');
	assert.equal(read(file(neighbor)), other);
	await check('git local commit', { head: git('rev-parse', 'HEAD').trim() });

	await workspace.fs.writeFile(Uri.file(file(primary)), Buffer.from(committed + 'discard only this\n'));
	await repo.status();
	assert.ok((await repo.diff(false)).includes('+discard only this'));
	await repo.restore([file(primary)]);
	await repo.status();
	assert.equal(read(file(primary)), committed);
	assert.equal(read(file(neighbor)), other);
	assert.equal(git('status', '--porcelain', '--', primary, neighbor), ' M ' + neighbor + '\n');
	assert.ok(repo.state.workingTreeChanges.some(change => change.uri.fsPath === file(neighbor)));
	assert.ok(!repo.state.workingTreeChanges.some(change => change.uri.fsPath === file(primary)));
	await check('git discard one file preserving adjacent work', { retained: neighbor });
}

async function settings(base, phase, check) {
	const key = 'editor.tabSize';
	const file = path.join(base, 'profile', 'User', 'settings.json');
	const config = () => workspace.getConfiguration('editor');
	const inspect = () => config().inspect('tabSize');
	const onDisk = () => JSON.parse(read(file))[key];
	const verify = async value => {
		await until(() => inspect().globalValue === value && onDisk() === value,
			key + ' did not reach both the user profile and the running extension host');
		assert.equal(config().get('tabSize'), value ?? inspect().defaultValue);
	};
	if (phase === 'first') {
		await verify(undefined);
		assert.notEqual(inspect().defaultValue, 7);
		await config().update('tabSize', 7, ConfigurationTarget.Global);
		await verify(7);
		await check('settings write user preference', { key, value: 7 });
	} else {
		await verify(7);
		await check('settings restore user preference after restart', { key, value: 7 });
		await config().update('tabSize', undefined, ConfigurationTarget.Global);
		await verify(undefined);
		await check('settings reset to default', { key, value: inspect().defaultValue });
	}
}

exports.settings = settings;

exports.run = async function (base, phase, check) {
	assert.ok(phase === 'first' || phase === 'reopen');
	const root = path.join(base, 'sample');
	const git = (...args) => execFileSync('git', ['-C', root, ...args], { encoding: 'utf8', timeout: 5000 });
	assert.ok(samePath(git('rev-parse', '--show-toplevel').trim(), root));
	assert.ok(workspace.workspaceFolders.some(folder => samePath(folder.uri.fsPath, root)));
	// A broken undo must not hide independent failures in Git or settings.
	const failures = [];
	const exercise = async run => {
		try { await run(); }
		catch (error) { failures.push(error.stack ?? String(error)); }
	};
	if (phase === 'first') {
		await exercise(() => files(root, check));
		await exercise(() => sourceControl(root, git, check));
	} else {
		await exercise(async () => {
			assert.equal(git('show', 'HEAD:' + primary), committed);
			assert.equal(read(path.join(root, neighbor)), other);
			await check('git commit and adjacent draft survive restart', { retained: neighbor });
		});
	}
	await exercise(() => settings(base, phase, check));
	if (failures.length) throw new Error(failures.join('\n'));
};
