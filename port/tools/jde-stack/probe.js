// Loads real models using the same API as extensions. No access to other workspaces.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const v = require('vscode');
const base = path.resolve(__dirname, '../..');
const { languages, size, sdk, path: toolPath, java } = JSON.parse(fs.readFileSync(path.join(base, 'cases.json')));
const emit = row => fs.appendFileSync(path.join(base, 'observed.jsonl'), JSON.stringify(row) + '\n');
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
const open = name => v.workspace.openTextDocument(v.Uri.file(path.join(base, 'sample', name)));

async function show(name) {
	const document = await open(name);
	const editor = await v.window.showTextDocument(document, { preview: false });
	assert.equal(editor.document.uri.fsPath, document.uri.fsPath);
	return editor;
}

async function large() {
	await show('small.txt');
	const start = Date.now();
	const editor = await show('big.txt');
	const doc = editor.document;
	const loaded = Date.now();
	assert.equal(doc.lineCount, size * 1024 + 1);
	assert.ok(await editor.edit(edit => edit.insert(new v.Position(0, 0), 'JDE')));
	const edited = Date.now();
	assert.ok(doc.lineAt(0).text.startsWith('JDE'));
	emit({ phase: 'dirty', loadedMs: loaded - start, editMs: edited - loaded });
	const deadline = Date.now() + 30000;
	while (!fs.existsSync(path.join(base, 'backed-up'))) {
		if (Date.now() > deadline) throw Error('missing complete backup within 30 seconds');
		await wait(50);
	}
	const switchStart = Date.now();
	await show('small.txt');
	const switched = Date.now();
	await show('big.txt');
	const beforeUndo = Date.now();
	await v.commands.executeCommand('undo');
	for (let i = 0; i < 80 && doc.lineAt(0).text.startsWith('JDE'); i++) await wait(50);
	assert.equal(doc.lineAt(0).text, 'a'.repeat(1023));
	assert.equal(doc.lineCount, size * 1024 + 1);
	emit({ ok: true, size, loadedMs: loaded - start, editMs: edited - loaded,
		switchMs: switched - switchStart, returnMs: beforeUndo - switched, undoMs: Date.now() - beforeUndo });
}

async function checkSDKs() {
	const cwd = path.join(base, 'sample');
	const env = { PATH: toolPath };
	if (java) env.JAVA_HOME = java;
	const task = new v.Task({ type: 'jde-check' }, v.TaskScope.Workspace, 'JDE SDKs', 'jde',
		new v.ProcessExecution(sdk, [path.join(cwd, 'sdk.py')], { cwd, env }));
	let disposable;
	try {
		const finished = new Promise(resolve => {
			disposable = v.tasks.onDidEndTaskProcess(e => {
				if (e.execution.task.name === task.name) resolve(e.exitCode);
			});
		});
		await v.tasks.executeTask(task);
		const code = await Promise.race([finished, wait(120000).then(() => { throw Error('Missing SDK task exit event'); })]);
		const rows = fs.readFileSync(path.join(cwd, 'sdk.jsonl'), 'utf8').trim().split('\n').map(s => JSON.parse(s));
		for (const result of rows) emit(result);
		emit({ ok: code === 0, name: 'task exit code', code });
	} finally {
		disposable?.dispose();
	}
}

// Let activation finish before waiting for a terminal task's lifecycle events.
exports.activate = () => { setTimeout(runChecks, 0); };

async function runChecks() {
	try {
		if (size) return await large();
		if (sdk) return await checkSDKs();
		for (const [file, language, content] of languages) {
			try {
				const doc = await open(file);
				assert.equal(doc.languageId, language);
				assert.equal(doc.getText(), content);
				emit({ ok: true, file, language });
			} catch (error) {
				emit({ ok: false, file, language, error: String(error) });
			}
		}
	} catch (error) {
		emit({ ok: false, error: String(error), stack: error.stack });
	} finally {
		emit({ done: true });
	}
};
