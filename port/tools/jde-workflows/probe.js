// Real extension-host tests against a temporary project created by run.py.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const v = require('vscode');
const { workspace: ws, window: ui, Position, Selection, Uri } = v;
const base = path.resolve(__dirname, '../..');
const { phase, rust, debug, node } = JSON.parse(fs.readFileSync(path.join(base, 'run.json'), 'utf8'));
const root = path.join(base, 'sample');
const file = name => path.join(root, name);
const uri = name => Uri.file(file(name));
const read = name => fs.readFileSync(file(name), 'utf8');
const emit = row => fs.appendFileSync(path.join(base, phase + '.jsonl'), JSON.stringify(row) + '\n');
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
const command = (name, ...args) => v.commands.executeCommand(name, ...args);
const git = (...args) => execFileSync('git', ['-C', root, ...args], { encoding: 'utf8', timeout: 5000 });

async function until(test, reason, ms = 5000) {
	const end = Date.now() + ms;
	do {
		const value = await test();
		if (value) return value;
		await wait(120);
	} while (Date.now() < end);
	throw new Error(reason);
}

async function check(name, run, ms = 12000) {
	let timer;
	try {
		const pending = new Promise((_, reject) => {
			timer = setTimeout(() => reject(new Error('time limit ' + ms)), ms);
		});
		const detail = await Promise.race([run(), pending]);
		emit({ name, ok: true, detail });
	} catch (error) {
		emit({ name, ok: false, detail: String(error.message || error).slice(0, 500) });
	} finally {
		clearTimeout(timer);
	}
}

async function open(name) {
	const doc = await ws.openTextDocument(uri(name));
	try {
		const editor = await ui.showTextDocument(doc, { preview: false });
		await until(() => ui.activeTextEditor?.document === doc, 'not active: ' + name);
		return editor;
	} catch (error) {
		if (!error.message.includes('another editor opened')) throw error;
		emit({ name: '20 showTextDocument order for ' + name, ok: false, detail: {
			message: error.message, active: ui.activeTextEditor?.document.uri.fsPath,
			visible: ui.visibleTextEditors.map(t => t.document.uri.fsPath),
		} });
		await until(() => ui.activeTextEditor?.document === doc, 'not active: ' + name);
		return ui.activeTextEditor;
	}
}

async function quickFix() {
	const target = uri('quick.txt');
	const opened = [];
	const requested = [];
	const listener = ws.onDidOpenTextDocument(doc => opened.push(doc.uri.fsPath));
	const provider = v.languages.registerCodeActionsProvider({ scheme: 'file', pattern: '**/quick.txt' }, {
		provideCodeActions(doc) {
			requested.push(opened.includes(target.fsPath) && doc.uri.fsPath === target.fsPath && !doc.isClosed);
			return [new v.CodeAction('JDE test fix', v.CodeActionKind.QuickFix)];
		},
	});
	try {
		await command('vscode.open', target);
		await until(() => ui.activeTextEditor?.document.uri.fsPath === target.fsPath, 'quick.txt did not open');
		for (let i = 0; i < 2; i++) {
			const actions = await command('vscode.executeCodeActionProvider', target, new v.Range(0, 0, 0, 1));
			assert.ok(actions.some(action => action.title === 'JDE test fix'), 'missing action');
		}
		assert.ok(requested.length >= 2 && requested.every(Boolean), 'provider called before open');
		assert.equal(opened.filter(p => p === target.fsPath).length, 1);
		return requested.length;
	} finally {
		listener.dispose();
		provider.dispose();
	}
}

async function trust() {
	const tree = ui.createTreeView('jde.trustView', {
		treeDataProvider: {
			getTreeItem: item => new v.TreeItem(item),
			getChildren: () => ['JDE trust probe'],
		},
	});
	try {
		assert.equal(ws.isTrusted, phase !== 'restricted');
		if (ws.isTrusted) {
			await command('jde.trustView.focus');
			await until(() => tree.visible, 'trusted view did not open');
		} else {
			try { await command('jde.trustView.focus'); } catch {}
			await wait(500);
			assert.ok(!tree.visible, 'trusted view available while restricted');
		}
		return ws.isTrusted;
	} finally {
		tree.dispose();
	}
}

async function startup() {
	await check('17 git discovery', async () => {
		const git = v.extensions.getExtension('vscode.git');
		const expected = ws.workspaceFolders.map(f => f.uri.fsPath).sort();
		await until(() => git?.isActive, 'git inactive');
		const repos = git.exports.getAPI(1);
		await until(() => expected.every(p => repos.repositories.some(r => r.rootUri.fsPath === p)),
			'git repositories missing');
		return expected.length;
	});
	await check('12 exact + glob activation', async () => {
		const matches = await ws.findFiles('**/kit/Cargo.toml');
		assert.ok(matches.some(match => match.fsPath === file('kit/Cargo.toml')));
		for (const ext of ['jde.exact', 'jde.glob']) {
			await until(() => v.extensions.getExtension(ext)?.isActive, ext + ' inactive', 3000);
		}
		return matches.length;
	});
}

async function repository() {
	const api = v.extensions.getExtension('vscode.git')?.exports?.getAPI(1);
	const repo = api?.repositories.find(r => r.rootUri.fsPath === root);
	await check('33 local remote and partial stage', async () => {
		assert.ok(repo, 'no folder repository');
		const remote = await repo.getRemoteRefs('origin', { heads: true });
		assert.ok(remote.some(r => r.name?.endsWith('trunk')));
		fs.writeFileSync(file('stage.txt'), 'FIRST\nmiddle\nLAST\n');
		const target = (await open('stage.txt')).document;
		const changes = [1, 3].map(line => ({
			originalStartLineNumber: line, originalEndLineNumber: line,
			modifiedStartLineNumber: line, modifiedEndLineNumber: line,
		}));
		await command('git.stageChange', target.uri, changes, 0);
		await repo.status();
		const staged = await repo.diff(true);
		const unstaged = await repo.diff(false);
		assert.ok(staged.includes('+FIRST') && !staged.includes('+LAST'), staged);
		assert.ok(unstaged.includes('+LAST') && !unstaged.includes('+FIRST'), unstaged);
		assert.equal(git('show', ':stage.txt'), 'FIRST\nmiddle\nlast\n');
		await repo.restore([file('stage.txt')], { staged: true });
		assert.equal(git('show', ':stage.txt'), 'first\nmiddle\nlast\n');
		assert.equal(read('stage.txt'), 'FIRST\nmiddle\nLAST\n');
		await command('git.revertChange', target.uri, changes, 1);
		await until(() => target.getText() === 'FIRST\nmiddle\nlast\n', 'selected revert failed');
		if (target.isDirty) assert.ok(await target.save());
		assert.equal(read('stage.txt'), 'FIRST\nmiddle\nlast\n');
	});
	await check('33 dirty editor across branch changes', async () => {
		const doc = await dirty('branch.txt', 'draft-');
		for (const [branch, contents] of [['topic', 'theirs\n'], ['trunk', 'ours\n']]) {
			await repo.checkout(branch);
			assert.equal(git('branch', '--show-current').trim(), branch);
			assert.equal(read('merge.txt'), contents);
			assert.ok(doc.isDirty && doc.getText() === 'draft-initial');
			assert.equal(read('branch.txt'), 'initial');
		}
		await command('undo');
		await until(() => doc.getText() === 'initial', 'branch undo failed');
	});
	await check('33 merge conflict', async () => {
		assert.ok(repo);
		try {
			assert.throws(() => git('merge', '--no-edit', 'topic'));
			assert.match(git('ls-files', '--unmerged'), /\tmerge\.txt/);
			await repo.status();
			assert.ok(repo.state.mergeChanges.some(change => change.uri.fsPath === file('merge.txt')));
		} finally {
			if (fs.existsSync(file('.git/MERGE_HEAD'))) git('merge', '--abort');
		}
		assert.equal(read('merge.txt'), 'ours\n');
	});
}

async function editing() {
	const editor = await open('папка с пробелами/код.txt');
	const doc = editor.document;
	await check('35 multi-cursor, Unicode, undo/redo', async () => {
		assert.equal(doc.getText(), 'one\r\ntwo\r\n');
		editor.selections = [new Selection(0, 0, 0, 0), new Selection(1, 0, 1, 0)];
		await until(() => ui.activeTextEditor.selections.length === 2, 'second cursor missing');
		await command('type', { text: 'Юa' });
		const edited = 'Юaone\r\nЮatwo\r\n';
		await until(() => doc.getText() === edited, 'incorrect multi-cursor text');
		for (const [action, expected] of [['undo', 'one\r\ntwo\r\n'], ['redo', edited], ['undo', 'one\r\ntwo\r\n']]) {
			await command(action);
			await until(() => doc.getText() === expected, action + ' produced incorrect text');
		}
	});
	await check('35 move line and preserve CRLF', async () => {
		editor.selection = new Selection(0, 0, 0, 0);
		await command('editor.action.moveLinesDownAction');
		await until(() => doc.getText() === 'two\r\none\r\n', 'line did not move');
		await command('undo');
		await until(() => doc.getText() === 'one\r\ntwo\r\n', 'line move undo failed');
	});
	await check('35 explicit search exclusion and Cyrillic paths', async () => {
		const found = (await ws.findFiles('**/*.txt', '**/skipped/**')).map(p => p.fsPath);
		assert.ok(found.includes(doc.uri.fsPath));
		assert.ok(!found.includes(file('skipped/ignored.txt')), 'returned excluded file');
	});
	await check('13 delegated typing', async () => {
		const target = await open('other.txt');
		target.selection = new Selection(0, 0, 0, 0);
		await command('default:type', { text: 'Ж' });
		await until(() => target.document.getText() === 'Жthree\n', 'default:type dropped text');
		await command('undo');
		await until(() => target.document.getText() === 'three\n', 'undo lost text');
	});
	await check('14 page commands', async () => {
		const page = await open('page.txt');
		await wait(200);
		await command('cursorPageDown');
		await until(() => page.selection.active.line > 0, 'page down did not move');
		await command('cursorPageUp');
		await until(() => page.selection.active.line === 0, 'page up did not return');
	});
	await check('15 zoom commands', async () => {
		await command('workbench.action.zoomIn');
		await command('workbench.action.zoomOut');
	});
	await check('34 external update and local undo', async () => {
		const clean = await open('outside.txt');
		fs.writeFileSync(file('outside.txt'), 'external version');
		await until(() => clean.document.getText() === 'external version', 'no reload after external edit');
		const draft = await dirty('outside.txt', 'local/');
		await command('undo');
		await until(() => draft.getText() === 'external version', 'external version lost on undo');
		assert.equal(read('outside.txt'), 'external version');
	});
	await check('34 edit and save two files', async () => {
		const clean = await open('outside.txt');
		const second = (await open('edited.txt')).document;
		const edit = new v.WorkspaceEdit();
		edit.insert(clean.document.uri, new Position(0, 0), 'A/');
		edit.insert(second.uri, new Position(0, 0), 'B/');
		assert.ok(await ws.applyEdit(edit));
		await until(() => clean.document.getText() === 'A/external version' && second.getText() === 'B/initial', 'multi-file edit failed');
		assert.ok(await clean.document.save() && await second.save());
		assert.equal(read('outside.txt'), 'A/external version');
		assert.equal(read('edited.txt'), 'B/initial');
	});
	for (const name of ['renamed.txt', 'removed.txt']) {
		await check('34 keep draft when source is ' + name.split('.')[0], async () => {
			const draft = await dirty(name, 'local/');
			if (name === 'removed.txt') fs.unlinkSync(file(name));
			else fs.renameSync(file(name), file('moved.txt'));
			await wait(1200);
			assert.ok(!draft.isClosed && draft.isDirty);
			assert.equal(draft.getText(), 'local/initial');
			assert.ok(!fs.existsSync(file(name)));
			if (name === 'renamed.txt') assert.equal(read('moved.txt'), 'initial');
		});
	}
}

async function typescript() {
	const source = (await open('packages/app/main.ts')).document;
	const pos = new Position(1, 13);
	const run = (op, ...args) => command('vscode.execute' + op + 'Provider', source.uri, ...args);
	await check('31 TypeScript completion and diagnostics', async () => {
		await until(() => v.languages.getDiagnostics(source.uri).some(d => d.code === 2322), 'diagnostic 2322 missing', 9000);
		const response = await run('CompletionItem', new Position(4, 5));
		const labels = response.items.map(item => item.label.label || item.label);
		for (const label of ['alpha', 'beta']) assert.ok(labels.includes(label), label);
	});
	await check('31 TypeScript alias, references and rename preview', async () => {
		const lib = file('packages/shared/lib.ts');
		const definitions = await run('Definition', pos);
		assert.ok(definitions.some(entry => (entry.targetUri || entry.uri).fsPath === lib));
		const refs = await run('Reference', pos);
		assert.ok(refs.some(r => r.uri.fsPath === lib) && refs.some(r => r.uri.fsPath === source.uri.fsPath));
		await open('packages/shared/lib.ts');
		const edit = await command('vscode.executeDocumentRenameProvider', Uri.file(lib), new Position(0, 18), 'plusOne');
		assert.ok(edit?.get(source.uri)?.length && edit.get(Uri.file(lib))?.length, 'incomplete rename preview');
		return refs.length;
	});
	await check('31 TypeScript diagnostics after external edits', async () => {
		const library = 'packages/shared/lib.ts';
		const original = read(library);
		const typeError = () => v.languages.getDiagnostics(source.uri).some(d => d.code === 2322);
		await open('packages/app/main.ts');
		assert.ok(typeError(), 'expected an initial type error');
		try {
			fs.writeFileSync(file(library), original.replace('return n + 1;', 'return String(n);'));
			await until(() => !typeError(), 'external fix did not clear 2322');
		} finally {
			fs.writeFileSync(file(library), original);
		}
		await until(typeError, 'external edit did not restore 2322');
	});
	await check('31 TypeScript auto import', async () => {
		const auto = (await open('packages/app/auto.ts')).document;
		await until(async () => {
			const entries = await command('vscode.executeCompletionItemProvider', auto.uri, new Position(1, 8));
			return entries?.items.some(item => (item.label.label || item.label) === 'increment');
		}, 'auto import not suggested');
	});
}

async function rename(isRust) {
	const definition = isRust ? 'kit/src/lib.rs' : 'packages/shared/lib.ts';
	const caller = isRust ? 'demo/src/main.rs' : 'packages/app/main.ts';
	const name = isRust ? 'plus_one' : 'plusOne';
	const usage = (await open(caller)).document;
	const library = (await open(definition)).document;
	const edit = await command('vscode.executeDocumentRenameProvider', library.uri, new Position(0, isRust ? 10 : 18), name);
	assert.ok(edit?.get(usage.uri)?.length && edit.get(library.uri)?.length, 'incomplete preview');
	for (const doc of [usage, library]) {
		const edits = edit.get(doc.uri);
		const calls = doc.getText().match(/\bincrement\b/g)?.length || 0;
		const replacements = edits.filter(e => e.newText === name).length;
		assert.equal(replacements, calls, 'incomplete rename preview for ' + path.basename(doc.fileName)
			+ ' (' + replacements + ' of ' + calls + ' occurrences)');
	}
	assert.ok(await ws.applyEdit(edit));
	for (const doc of [usage, library]) {
		await until(() => doc.getText().includes(name) && !doc.getText().includes('increment'), 'rename did not update all uses');
		assert.ok(await doc.save());
		assert.equal(fs.readFileSync(doc.uri.fsPath, 'utf8'), doc.getText());
	}
	if (isRust) execFileSync('cargo', ['check', '--offline', '--workspace', '--tests'], { cwd: root, timeout: 30000 });
}

async function tasks() {
	const events = [];
	const disposables = [
		v.tasks.onDidEndTask(e => events.push([e.execution.task.name, 'end'])),
		v.tasks.onDidEndTaskProcess(e => events.push([e.execution.task.name, e.exitCode])),
	];
	try {
		const tasks = await v.tasks.fetchTasks();
		const run = name => v.tasks.executeTask(tasks.find(t => t.name === 'jde-' + name));
		await check('16 task completion and exit status', async () => {
			await run('success');
			await until(() => fs.existsSync(path.join(base, 'success.marker')), 'success did not run');
			await run('failure');
			await until(() => ['success', 'failure'].every((name, code) => events.some(
				([task, value]) => task === 'jde-' + name && value === code
			)), 'incorrect process exit codes');
			await until(() => ['success', 'failure'].every(name =>
				events.some(([task, value]) => task === 'jde-' + name && value === 'end')
				&& !v.tasks.taskExecutions.some(e => e.task.name === 'jde-' + name)), 'finished tasks still active');
		});
		await check('09 missing and failed dependency', async () => {
			assert.ok(fs.existsSync(path.join(base, 'success.marker')), 'task control did not start');
			for (const name of ['missing', 'blocked']) {
				try { await run(name); } catch (error) {
					if (!/depend|absent|not found|failed|cannot find/i.test(error.message)) throw error;
				}
				await wait(900);
				assert.ok(!fs.existsSync(path.join(base, name + '.marker')), name + ' ran');
			}
		});
	} finally {
		disposables.forEach(d => d.dispose());
	}
}

async function dirty(name, prefix) {
	const editor = await open(name);
	assert.ok(await editor.edit(edit => edit.insert(new Position(0, 0), prefix)));
	await until(() => editor.document.isDirty, 'not dirty');
	return editor.document;
}

async function guard(doc, expected) {
	const disk = doc.uri.fsPath;
	const buffer = doc.getText();
	assert.notEqual(buffer, expected);
	const saved = await doc.save();
	assert.equal(saved, false, 'conflicting save reported success');
	assert.ok(doc.isDirty && doc.getText() === buffer, 'draft changed');
	assert.equal(fs.readFileSync(disk, 'utf8'), expected);
}

async function recovery() {
	const draft = await dirty('service.txt', 'local/');
	await check('36 interrupted and replacement terminal', async () => {
		const closed = new Set();
		const listener = ui.onDidCloseTerminal(t => closed.add(t));
		const start = (name, script) => ui.createTerminal({
			name, shellPath: '/bin/sh', shellArgs: ['-c', script], cwd: root,
		});
		const aborted = start('JDE interrupted', 'printf ready > live.marker && exec sleep 45');
		let next;
		try {
			await until(() => fs.existsSync(file('live.marker')), 'terminal did not start');
			aborted.dispose();
			await until(() => closed.has(aborted), 'terminal still alive');
			next = start('JDE replacement', 'printf ok > result.marker');
			await until(() => closed.has(next), 'second terminal did not stop');
			assert.equal(read('result.marker'), 'ok');
			assert.equal(ui.terminals.filter(t => t.name.startsWith('JDE ')).length, 0);
			assert.ok(draft.isDirty && draft.getText() === 'local/initial');
		} finally {
			aborted.dispose();
			next?.dispose();
			listener.dispose();
		}
	});
	await check('36 TypeScript restart with a dirty editor', async () => {
		const doc = (await open('packages/app/main.ts')).document;
		await command('typescript.restartTsServer');
		await wait(900);
		await until(async () => {
			const list = await command('vscode.executeCompletionItemProvider', doc.uri, new Position(4, 5));
			const labels = list?.items.map(item => item.label.label || item.label);
			return ['alpha', 'beta'].every(name => labels?.filter(item => item === name).length === 1);
		}, 'TypeScript completion did not recover cleanly', 9000);
		assert.ok(draft.isDirty && draft.getText() === 'local/initial');
	}, 15000);
}

async function restartHost() {
	const marker = path.join(base, 'restarting');
	if (fs.existsSync(marker)) {
		const mode = phase === 'crash' ? 'crash recovery' : 'restart';
		await check('36 extension host ' + mode + ' with a dirty editor', async () => {
			assert.notEqual(String(process.pid), fs.readFileSync(marker, 'utf8'));
			const draft = (await open('extension.txt')).document;
			assert.ok(draft.isDirty && draft.getText() === 'before-initial');
			assert.equal(read('extension.txt'), 'initial');
			assert.equal(await command('jde.currentHost'), process.pid);
			assert.equal((await v.commands.getCommands()).filter(id => id === 'jde.currentHost').length, 1);
		});
		return;
	}
	await dirty('extension.txt', 'before-');
	fs.writeFileSync(marker, String(process.pid));
	if (phase === 'crash') {
		// Only the explicitly requested interactive test ends its own isolated host.
		// The fresh host must report results after the user selects the restart action.
		process.kill(process.pid, 'SIGKILL');
		throw new Error('test host survived forced termination');
	}
	// Terminating the old host cancels its own pending command. Only the replacement
	// host can record success, after confirming a new PID and the original draft.
	try {
		await command('workbench.action.restartExtensionHost');
	} catch (error) {
		if (error.name !== 'Canceled') throw error;
	}
	await wait(12000);
	throw new Error('extension host did not restart');
}

async function changes() {
	await repository();
	await require('./changes').run({ base, root, check, until, command, open, file, read, git, wait });
}

async function folder() {
	if (rust || debug) {
		await require('./languages').run({ rust, debug, node, root, open, check, until, command, file, wait });
	}
	await changes();
	await typescript();
	await editing();
	await require('./task-scenarios').preLaunch({ base, check });
	await tasks();
	await require('./task-scenarios').watcher({ base, check, until });
	await recovery();
	await check('31 apply and save TypeScript rename', () => rename(false));
	if (rust) await check('30 apply and save Rust rename', () => rename(true));
	await check('01 external edit of identical length', async () => {
		const doc = await dirty('conflict.txt', 'x');
		fs.writeFileSync(file('conflict.txt'), 'two');
		await wait(650);
		await guard(doc, 'two');
	});
	await check('11 snapshot before process stop', async () => {
		const doc = await dirty('draft.txt', 'draft-');
		await until(() => doc.getText() === 'draft-old', 'dirty text not applied');
		const backups = path.join(base, 'profile', 'Backups');
		const start = Date.now();
		await until(() => fs.readdirSync(backups, { recursive: true, withFileTypes: true })
			.some(f => f.isFile() && fs.readFileSync(path.join(f.parentPath, f.name), 'utf8').includes('draft-old')),
		'no draft backup after 5s', 5000);
		return Date.now() - start;
	}, 7000);
	await check('34 long task starts once before shutdown', async () => {
		const marker = path.join(base, 'task-starts');
		const task = new v.Task({ type: 'jde', id: 'one-shot' }, ws.workspaceFolders[0],
			'JDE one-shot', 'jde', new v.ProcessExecution('/bin/sh',
				['-c', 'echo started >> "$1" && exec sleep 15', 'jde', marker]));
		await v.tasks.executeTask(task);
		await until(() => fs.existsSync(marker), 'task did not start');
		assert.equal(fs.readFileSync(marker, 'utf8'), 'started\n');
		assert.ok(v.tasks.taskExecutions.some(e => e.task.name === task.name));
	});
}

async function main() {
	if (phase === 'empty' || phase === 'reopen') {
		await check('23 separate files, groups and cursors ' + phase, async () => {
			assert.ok(!ws.workspaceFolders?.length && !ws.workspaceFile);
			const layout = [['extension.txt', 1, 2], ['draft.txt', 2, 1]];
			if (phase === 'empty') {
				for (const [name, viewColumn, column] of layout) {
					const editor = await ui.showTextDocument(uri(name), { viewColumn, preview: false });
					editor.selection = new Selection(0, column, 0, column);
				}
			}
			await until(() => ui.visibleTextEditors.length === 2, 'missing split after ' + phase);
			await wait(400);
			const visible = ui.visibleTextEditors.map(editor => [
				path.basename(editor.document.fileName), editor.viewColumn, editor.selection.active.character,
			]).sort((a, b) => a[1] - b[1]);
			assert.deepEqual(visible, layout);
			return visible;
		});
		return;
	}
	assert.equal(ws.workspaceFolders[0].uri.fsPath, root, 'unexpected workspace');
	await check('21 trust API and conditional view', trust);
	if (phase === 'restricted') return;
	assert.ok(ws.isTrusted, 'fixture should be trusted');
	await startup();
	if (phase === 'worktrees') {
		await require('./worktrees').run({ base, root, check, until });
		return;
	}
	if (phase === 'folder') await check('20 first quick fix and document order', quickFix);
	if (phase === 'keys') {
		const editor = await open('page.txt');
		const doc = editor.document, original = doc.getText();
		const expected = 'Привет JDE' + original;
		let movedDown = false, movedBack = false, larger = false, reset = false;
		let inserted = false, undone = false, redone = false;
		const events = [
			ui.onDidChangeTextEditorSelection(event => {
				if (event.textEditor.document !== doc) return;
				const line = event.selections[0].active.line;
				if (line > 1) movedDown = true;
				if (movedDown && line === 0) movedBack = true;
			}),
			ws.onDidChangeConfiguration(event => {
				if (!event.affectsConfiguration('window.zoomLevel')) return;
				const level = ws.getConfiguration('window').get('zoomLevel');
				if (level > 0) larger = true;
				if (larger && level === 0) reset = true;
			}),
			ws.onDidChangeTextDocument(event => {
				if (event.document !== doc) return;
				const text = doc.getText();
				if (text === expected) {
					if (undone) redone = true;
					inserted = true;
				}
				if (inserted && text === original) undone = true;
			}),
		];
		try {
			await until(() => read('page.txt') === expected, 'no save from keyboard', 155000);
			await check('14 page down and up', async () => assert.deepEqual([movedDown, movedBack], [true, true]));
			await check('15 keyboard zoom and reset', async () => assert.deepEqual([larger, reset], [true, true]));
			await check('35 paste, undo, redo and save', async () => {
				assert.deepEqual([inserted, undone, redone], [true, true, true]);
				assert.equal(read('page.txt'), doc.getText());
			});
		} finally {
			events.forEach(e => e.dispose());
		}
	}
	if (phase === 'vim') {
		await check('13 VSCodeVim insert, Unicode, escape and undo', async () => {
			const doc = (await open('vim.txt')).document;
			const vim = v.extensions.getExtension('vscodevim.vim');
			await vim.activate();
			await wait(500);
			const type = text => command('type', { text });
			await type('i');
			for (const c of 'Привет IDE') await type(c);
			await until(() => doc.getText() === 'Привет IDE', 'wrong insert ' + doc.getText());
			await command('extension.vim_escape');
			await type('u');
			await until(() => doc.getText() === '', 'undo left ' + doc.getText());
			return vim.packageJSON.version;
		}, 16000);
	}
	if (phase === 'panel' || phase === 'folder') {
		await require('./panel').run({ check, until, open, wait });
	}
	if (phase === 'folder') await folder();
	if (phase === 'changes') await changes();
	if (phase === 'analyzer') {
		const languages = require('./languages');
		await check('30 rust-analyzer cross-crate navigation', () => languages.analyzer({ open, until, command, file }), 35000);
		await check('36 interrupt and restart rust-analyzer', () => languages.restartAnalyzer({ open, command, root, until, file }), 38000);
	}
	if (phase === 'rename') {
		await check('30 rust-analyzer cross-crate navigation', () => require('./languages').analyzer({ open, until, command, file }), 35000);
		await check('30 apply and save Rust rename', () => rename(true));
	}
	if (phase === 'multi' && !fs.existsSync(path.join(base, 'restarting'))) {
		await require('./task-scenarios').multiRoot({ check, until });
	}
	if (phase === 'multi' || phase === 'crash') await restartHost();
	if (phase === 'restart') {
		await check('34 interrupted task is not relaunched', async () => {
			await wait(1500);
			assert.equal(fs.readFileSync(path.join(base, 'task-starts'), 'utf8'), 'started\n');
			assert.ok(!v.tasks.taskExecutions.some(e => e.task.name === 'JDE one-shot'));
		});
		await check('03 restored draft against changed disk', async () => {
			const start = Date.now();
			const doc = (await open('draft.txt')).document;
			const opened = Date.now();
			assert.equal(doc.getText(), 'draft-old');
			assert.ok(doc.isDirty);
			assert.equal(read('draft.txt'), 'updated-after-stop');
			await guard(doc, 'updated-after-stop');
			return { openMs: opened - start, conflictMs: Date.now() - opened };
		});
	}
}

exports.activate = context => {
	context.subscriptions.push(v.commands.registerCommand('jde.currentHost', () => process.pid));
	// Return control first so other startup extensions may finish activation.
	setTimeout(() => main().catch(error => emit({ name: 'probe', ok: false, detail: String(error.stack).slice(0, 500) }))
		.finally(() => {
			emit({ done: true });
			if (phase === 'empty') return command('workbench.action.quit');
		}), 0);
};
