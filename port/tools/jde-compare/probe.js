// Run unchanged in both extension hosts, on the generated project only.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const v = require('vscode');
const base = path.resolve(__dirname, '../..');
const file = name => path.join(base, 'sample', name);
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
const timings = {};
const command = (...args) => v.commands.executeCommand(...args);

async function timed(key, task) {
	const start = performance.now();
	const result = await task();
	const duration = performance.now() - start;
	if (key) (timings[key] ??= []).push(Math.round(duration * 1000) / 1000);
	return result;
}

async function show(name, key) {
	const editor = await timed(key, async () => {
		const doc = await v.workspace.openTextDocument(v.Uri.file(file(name)));
		return v.window.showTextDocument(doc, { preview: false });
	});
	assert.equal(editor.document.uri.fsPath, file(name));
	assert.equal(v.window.activeTextEditor?.document.uri.fsPath, file(name));
	return editor;
}

// As in jde-performance, stop the timer on the matching document event, before checking the result.
async function input(doc, name, args, expected, key) {
	let listen, timeout;
	const event = new Promise((resolve, reject) => {
		timeout = setTimeout(() => reject(Error('No document change for ' + name)), 10000);
		listen = v.workspace.onDidChangeTextDocument(e => {
			if (e.document === doc && e.contentChanges.length) resolve(performance.now());
		});
	});
	try {
		const start = performance.now();
		const [end] = await Promise.all([event, command(name, ...args)]);
		assert.equal(doc.getText(), expected);
		if (key) (timings[key] ??= []).push(Math.round((end - start) * 1000) / 1000);
	} finally {
		listen.dispose();
		clearTimeout(timeout);
	}
}

async function typescript() {
	const doc = (await show('packages/app/main.ts')).document;
	const lib = file('packages/shared/lib.ts');
	const deadline = Date.now() + 30000;
	while (!v.languages.getDiagnostics(doc.uri).some(d => d.code === 2322)) {
		assert.ok(Date.now() < deadline, 'TypeScript diagnostic 2322 missing');
		await wait(100);
	}
	for (let i = 0; i <= 10; i++) {
		const defs = await timed(i && 'definition', () =>
			command('vscode.executeDefinitionProvider', doc.uri, new v.Position(1, 13)));
		assert.ok(defs.some(d => (d.targetUri || d.uri).fsPath === lib));
		const result = await timed(i && 'completion', () =>
			command('vscode.executeCompletionItemProvider', doc.uri, new v.Position(4, 5)));
		const labels = result.items.map(item => item.label.label || item.label);
		assert.ok(labels.includes('alpha') && labels.includes('beta'));
		const refs = await timed(i && 'references', () =>
			command('vscode.executeReferenceProvider', doc.uri, new v.Position(1, 13)));
		assert.ok(refs.some(r => r.uri.fsPath === lib) && refs.some(r => r.uri.fsPath === doc.uri.fsPath));
	}
}

async function run() {
	assert.equal(v.workspace.workspaceFolders?.length, 1);
	assert.equal(v.workspace.workspaceFolders[0].uri.fsPath, file(''));
	const start = Number(fs.readFileSync(path.join(base, 'start'), 'utf8'));
	await wait(Math.max(0, start + 15000 - Date.now()));
	const scratch = (await show('scratch.txt')).document;
	assert.equal(scratch.getText(), '');
	for (let i = 0; i <= 20; i++) {
		await input(scratch, 'type', [{ text: 'Ю' }], 'Ю', i && 'type');
		await input(scratch, 'undo', [], '', i && 'undo');
	}
	const editor = await show('save.txt');
	const original = 'a'.repeat(65535) + '\n';
	assert.ok(editor.document.getText() === original);
	for (let i = 0; i <= 10; i++) {
		const ch = i % 2 ? 'c' : 'b';
		assert.ok(await editor.edit(edit => edit.replace(new v.Range(0, 0, 0, 1), ch)));
		assert.ok(await timed(i && 'save', () => editor.document.save()));
		assert.ok(!editor.document.isDirty && fs.readFileSync(file('save.txt'), 'utf8') === ch + original.slice(1));
	}
	for (let i = 0; i <= 10; i++) {
		await show('scratch.txt', i && 'switch');
		await show('save.txt', i && 'switch');
	}
	const expected = Array.from({ length: 1000 }, (_, i) => file('packages/generated/' + Math.floor(i / 50) + '/m' + i + '.ts')).sort();
	for (let i = 0; i <= 10; i++) {
		const found = await timed(i && 'find', () => v.workspace.findFiles('packages/generated/**/*.ts', null, 2000));
		assert.deepEqual(found.map(uri => uri.fsPath).sort(), expected);
	}
	await typescript();
	const big = (await show('big.txt', 'large')).document;
	assert.equal(big.lineCount, 10241);
	assert.ok(big.getText() === ('a'.repeat(1023) + '\n').repeat(10240));
	await wait(3000);
	return { timings };
}

exports.activate = () => {
	const finish = result => {
		fs.writeFileSync(path.join(base, 'pending'), JSON.stringify(result));
		fs.renameSync(path.join(base, 'pending'), path.join(base, 'result.json'));
	};
	setTimeout(() => run().then(finish, error => finish({ error: String(error.stack).slice(0, 1000) })), 0);
};
