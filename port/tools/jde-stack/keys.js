// Installed only in keys.py's disposable profile. Input comes exclusively from macOS.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const v = require('vscode');
const file = name => path.resolve(__dirname, '../..', name);
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));

async function check() {
	const { size } = JSON.parse(fs.readFileSync(file('cases.json')));
	const expected = fs.readFileSync(file('keys.txt'), 'utf8');
	const doc = await v.workspace.openTextDocument(v.Uri.file(file('sample/big.txt')));
	const editor = await v.window.showTextDocument(doc, { preview: false, preserveFocus: false });
	const position = fs.readFileSync(file('position.txt'), 'utf8');
	const row = { start: 0, middle: size * 512, end: size * 1024 - 1 }[position];
	const caret = new v.Position(row, 0);
	if (row) {
		editor.selection = new v.Selection(caret, caret);
		editor.revealRange(new v.Range(caret, caret), v.TextEditorRevealType.InCenter);
	}
	await wait(250);
	assert.equal(v.window.activeTextEditor?.document, doc, 'The test document is not active');
	assert.ok(editor.selection.isEmpty && editor.selection.active.isEqual(caret));
	const original = 'a'.repeat(1023);
	const target = () => doc.lineAt(row).text;
	assert.equal(target(), original);
	assert.equal(doc.lineCount, size * 1024 + 1);
	const observedMs = [];
	let events = 0, invalid;
	const listener = v.workspace.onDidChangeTextDocument(e => {
		// Record the callback time before reading the line. A batch acknowledges every new character at once.
		const at = performance.timeOrigin + performance.now();
		if (e.document !== doc || !e.contentChanges.length) return;
		events++;
		const line = target();
		const count = line.length - original.length;
		if (count <= observedMs.length || count > expected.length || line !== expected.slice(0, count) + original) {
			invalid = 'Unexpected document change after ' + observedMs.length + ' characters';
			return;
		}
		while (observedMs.length < count) observedMs.push(at);
	});
	try {
		fs.writeFileSync(file('ready'), '');
		const deadline = performance.now() + 30000;
		while (!invalid && (observedMs.length < expected.length || !fs.existsSync(file('posted')))) {
			if (performance.now() > deadline) {
				throw Error('Received ' + observedMs.length + '/' + expected.length + ' keys. Check macOS Accessibility permission and editor focus.');
			}
			await wait(20);
		}
		await wait(150);
		assert.ok(!invalid, invalid);
		assert.equal(target(), expected + original);
		assert.equal(doc.lineCount, size * 1024 + 1);
	} finally {
		listener.dispose();
	}
	const typed = target().slice(0, expected.length);
	const start = performance.now();
	let undos = 0;
	while (target() !== original && undos < expected.length) {
		const before = target().length;
		await v.commands.executeCommand('undo');
		undos++;
		for (let i = 0; i < 100 && target().length === before; i++) await wait(20);
		assert.ok(target().length < before, 'Undo did not remove the typed text');
	}
	assert.equal(target(), original);
	assert.equal(doc.lineCount, size * 1024 + 1);
	return { ok: true, typed, observedMs, events, undos, undoMs: Math.round(performance.now() - start),
		row, targetRestored: true, firstLineRestored: doc.lineAt(0).text === original, dirtyAfterUndo: doc.isDirty, focused: v.window.state.focused };
}

exports.activate = () => setTimeout(async () => {
	let result;
	try {
		result = await check();
	} catch (error) {
		result = { ok: false, error: String(error), stack: error.stack };
	}
	fs.writeFileSync(file('result.tmp'), JSON.stringify(result));
	fs.renameSync(file('result.tmp'), file('result.json'));
}, 0);
