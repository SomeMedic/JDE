// Real extension APIs with independent index, disk and open-buffer checks.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const v = require('vscode');
const { workspace: ws, window: ui, Position, Range } = v;

async function fetchLocal(repo, { base, root, git }) {
	assert.equal(git('rev-parse', '--show-toplevel').trim(), root);
	assert.equal(git('remote', 'get-url', 'origin').trim(), path.join(base, 'remote.git'));
	const head = git('rev-parse', 'HEAD');
	const dirty = git('status', '--porcelain');
	await repo.fetch('origin');
	for (const branch of ['trunk', 'topic']) {
		const ref = 'refs/heads/' + branch;
		const advertised = git('ls-remote', '--heads', 'origin', ref).split('\t')[0];
		assert.match(advertised, /^[0-9a-f]{40,64}$/);
		assert.equal(git('rev-parse', 'refs/remotes/origin/' + branch).trim(), advertised);
	}
	assert.equal(git('rev-parse', 'HEAD'), head);
	assert.equal(git('status', '--porcelain'), dirty);
}

async function resolveConflict(repo, { open, git, command, file, read, until }) {
	const target = file('merge.txt');
	const head = git('rev-parse', 'HEAD');
	const other = read('stage.txt');
	assert.equal(git('show', 'HEAD:merge.txt'), 'ours\n');
	assert.equal(git('show', 'topic:merge.txt'), 'theirs\n');
	assert.equal(git('diff', '--cached', '--name-only'), '');
	try {
		try {
			await repo.merge('topic');
		} catch (error) {
			if (!fs.existsSync(file('.git/MERGE_HEAD'))) throw error;
		}
		assert.equal(git('show', ':1:merge.txt'), 'base\n');
		assert.equal(git('show', ':2:merge.txt'), 'ours\n');
		assert.equal(git('show', ':3:merge.txt'), 'theirs\n');
		await repo.status();
		assert.ok(repo.state.mergeChanges.some(change => change.uri.fsPath === target));
		const doc = (await open('merge.txt')).document;
		await command('merge-conflict.accept.all-both');
		await until(() => doc.getText() === 'ours\ntheirs\n', 'Accept Both did not remove the markers');
		assert.ok(await doc.save());
		await repo.add([target]);
		await repo.status();
		assert.equal(git('ls-files', '--unmerged'), '');
		assert.equal(git('show', ':merge.txt'), doc.getText());
		assert.ok(!repo.state.mergeChanges.some(change => change.uri.fsPath === target));
		assert.ok(repo.state.indexChanges.some(change => change.uri.fsPath === target));
	} finally {
		if (fs.existsSync(file('.git/MERGE_HEAD'))) await repo.mergeAbort();
	}
	assert.equal(git('rev-parse', 'HEAD'), head);
	assert.equal(git('show', ':merge.txt'), 'ours\n');
	assert.equal(read('merge.txt'), 'ours\n');
	assert.equal(read('stage.txt'), other);
}

async function hunks(repo, { file, read, git, open, command, until }) {
	const name = 'hunks.txt';
	const original = git('show', 'HEAD:' + name);
	const working = original.replaceAll('original', 'changed');
	const chosen = original.replace(/^original/, 'changed').replace(/original\n$/, 'changed\n');
	const first = original.replace(/^original/, 'changed');
	fs.writeFileSync(file(name), working);
	const doc = (await open(name)).document;
	const changes = [1, 10, 19].map(line => ({
		originalStartLineNumber: line, originalEndLineNumber: line,
		modifiedStartLineNumber: line, modifiedEndLineNumber: line,
	}));
	assert.equal(git('diff', '--unified=0', '--', name).match(/^@@ /gm)?.length, 3);
	await command('git.revertChange', doc.uri, changes, 1);
	await until(() => doc.getText() === chosen, 'middle hunk was not discarded in isolation');
	if (doc.isDirty) assert.ok(await doc.save());
	assert.equal(read(name), chosen);
	await command('git.stageChange', doc.uri, [changes[0], changes[2]], 0);
	assert.equal(git('show', ':' + name), first);
	assert.equal(read(name), chosen);
	assert.equal(git('status', '--porcelain', '--', name), 'MM hunks.txt\n');
	await repo.add([file(name)]);
	assert.equal(git('show', ':' + name), chosen);
	assert.equal(git('status', '--porcelain', '--', name), 'M  hunks.txt\n');
	await repo.restore([file(name)], { staged: true });
	assert.equal(git('show', ':' + name), original);
	assert.equal(read(name), chosen);
	await repo.restore([file(name)]);
	await until(() => doc.getText() === original, 'editor retained the discarded hunks');
	assert.equal(read(name), original);
	assert.equal(git('status', '--porcelain', '--', name), '');
}

// Keep each file's selected changes in one native undo group. A single workspace
// undo spanning every file requires a modal confirmation in the desktop app.
async function batch({ root, file, read, open, until, command }) {
	const found = await ws.findFiles('**/*.jde-edit');
	assert.equal(found.length, 8);
	for (const uri of found) {
		const name = path.relative(root, uri.fsPath);
		assert.match(name, /^пакет правок\/файл [0-7]\.jde-edit$/);
		const editor = await open(name);
		const doc = editor.document;
		const disk = 'external ' + read(name);
		fs.writeFileSync(file(name), disk);
		await until(() => doc.getText() === disk, 'no external reload for ' + name);
		assert.ok(await editor.edit(edit => edit.insert(new Position(0, 0), 'draft ')));
		const before = 'draft ' + disk;
		await until(() => doc.getText() === before, 'draft not visible for ' + name);
		const ranges = [];
		for (let line = 0; line < 32; line += 2) {
			const row = doc.lineAt(line);
			const start = row.text.lastIndexOf('исходное');
			assert.ok(start >= 0);
			ranges.push(new Range(line, start, line, row.text.length));
		}
		const after = before.replace(/\/[0-9]*[02468] исходное/g, token => token.replace('исходное', 'новое'));
		assert.ok(await editor.edit(edit => ranges.forEach(range => edit.replace(range, 'новое'))));
		await until(() => doc.getText() === after, 'selected changes mismatch for ' + name);
		await command('undo');
		await until(() => doc.getText() === before, 'grouped undo lost the draft for ' + name);
		assert.ok(doc.isDirty);
		assert.equal(read(name), disk);
		await command('undo');
		await until(() => doc.getText() === disk, 'undo lost the external edit for ' + name);
	}
	return { files: found.length, accepted: 128, skipped: 128 };
}

async function replaceInEditor({ open, read, command, until }) {
	const doc = (await open('replace.jde')).document;
	const original = read('replace.jde');
	const changed = 'выбор готово\r\nготово JDE_KEY_suffix\r\njde_key\r\n';
	try {
		await command('editor.actions.findWithArgs', {
			searchString: 'JDE_KEY', replaceString: 'готово', isCaseSensitive: true,
			isRegex: false, matchWholeWord: true, preserveCase: false,
		});
		await command('editor.action.replaceAll');
		await until(() => doc.getText() === changed, 'case, word boundaries or CRLF changed');
	} finally {
		await command('closeFindWidget');
	}
	for (const [action, expected] of [['undo', original], ['redo', changed], ['undo', original]]) {
		await command(action);
		await until(() => doc.getText() === expected, 'replace ' + action + ' produced incorrect bytes');
	}
	assert.equal(read('replace.jde'), original);
}

// Search sees a match only in the open buffer plus a decoy under .gitignore.
// Replace the focused result rather than automating the Replace All confirmation.
async function replaceInProject({ open, read, file, git, command, until, wait }) {
	const target = 'пакет правок/поиск.jde-find';
	const ignored = 'skipped/ignored.jde-find';
	const editor = await open(target);
	const doc = editor.document;
	const original = read(target);
	const marker = 'JDE_SEARCH_MARK';
	const draft = 'before\r\n' + marker + ' end\r\n';
	const changed = draft.replace(marker, 'готово');
	const query = {
		query: marker, filesToInclude: '**/*.jde-find', triggerSearch: true,
		isRegex: false, isCaseSensitive: true, useExcludeSettingsAndIgnoreFiles: true,
	};
	assert.equal(git('check-ignore', '--', ignored).trim(), ignored);
	assert.ok(await editor.edit(edit => edit.insert(new Position(1, 0), marker + ' ')));
	await until(() => doc.getText() === draft, 'search draft not present');
	let preview;
	try {
		await command('workbench.action.findInFiles', query);
		await until(async () => {
			await command('search.action.focusNextSearchResult');
			return ui.activeTextEditor?.document === doc && doc.getText(editor.selection) === marker;
		}, 'project search did not select the unsaved match');
		// Once the disk search has also produced results, cycling must stay on the
		// same match. A match from the ignored file would open a different editor.
		await wait(500);
		await command('search.action.focusNextSearchResult');
		await wait(180);
		assert.equal(ui.activeTextEditor?.document.uri.fsPath, file(target), 'ignored match became active');
		await command('workbench.action.findInFiles', { ...query, replace: 'готово' });
		preview = await until(async () => {
			await command('search.action.focusNextSearchResult');
			await wait(120);
			const model = ws.textDocuments.find(d => d.uri.scheme === 'private' && d.uri.path.startsWith(file(target)));
			if (model) {
				assert.equal(model.getText().replaceAll('\r\n', '\n'), changed.replaceAll('\r\n', '\n'));
				return 'preview contents';
			}
			const diff = ui.tabGroups.all.flatMap(group => group.tabs).some(tab =>
				tab.input?.original?.fsPath === file(target) && tab.input?.modified?.scheme === 'private');
			return diff && 'preview diff tab';
		}, 'no replace preview for the open file');
		assert.equal(doc.getText(), draft);
		assert.equal(read(target), original);
		await command('search.action.replace');
		await until(() => doc.getText() === changed && read(target) === changed, 'selected replacement not saved');
		assert.equal(read(ignored), marker + '\n');
	} finally {
		await command('search.action.clearSearchResults');
		await command('workbench.view.explorer');
	}
	await open(target);
	await command('undo');
	await until(() => doc.getText() === draft && doc.isDirty, 'undo did not restore the previous draft');
	assert.equal(read(target), changed);
	await command('redo');
	await until(() => doc.getText() === changed, 'redo of project replacement failed');
	return preview;
}

exports.run = async options => {
	const { root, check } = options;
	const api = v.extensions.getExtension('vscode.git')?.exports?.getAPI(1);
	const repo = api?.repositories.find(r => r.rootUri.fsPath === root);
	await check('33 fetch from local bare repository', () => fetchLocal(repo, options));
	await check('33 accept both, stage resolution and abort merge', () => resolveConflict(repo, options), 20000);
	await check('33 reject middle hunk, partial stage and discard', () => hunks(repo, options), 20000);
	await check('34 grouped edits and per-file undo over external changes', () => batch(options), 45000);
	await check('35 whole-word replace, CRLF and undo/redo', () => replaceInEditor(options));
	await check('35 project search, ignored result, preview, replace and undo', () => replaceInProject(options), 20000);
};
