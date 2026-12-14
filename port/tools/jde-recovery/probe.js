// Exercise the packaged extension host. Never operate on a non-fixture folder.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const v = require('vscode');
const base = path.resolve(__dirname, '../..');
const root = path.join(base, 'sample');
const { phase, scenario } = JSON.parse(fs.readFileSync(path.join(base, 'control.json'), 'utf8'));
const emit = row => fs.appendFileSync(path.join(base, phase + '.jsonl'), JSON.stringify({ at: Date.now(), ...row }) + '\n');
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
const disk = name => path.join(root, name + '.txt');

async function eventually(test, reason) {
	const end = Date.now() + 8000;
	while (!test()) {
		if (Date.now() > end) throw new Error(reason);
		await wait(15);
	}
}

async function open(name) {
	const doc = await v.workspace.openTextDocument(v.Uri.file(disk(name)));
	if (name !== 'hidden') await v.commands.executeCommand('vscode.open', doc.uri, { preview: false });
	return doc;
}

async function change(docs, prefix) {
	const edit = new v.WorkspaceEdit();
	const expected = docs.map(doc => prefix + doc.getText());
	for (const doc of docs) edit.insert(doc.uri, new v.Position(0, 0), prefix);
	assert.ok(await v.workspace.applyEdit(edit));
	await eventually(() => docs.every((doc, i) => doc.isDirty && doc.getText() === expected[i]), 'edit not acknowledged');
}

async function run() {
	assert.equal(v.workspace.workspaceFolders?.[0]?.uri.fsPath, root);
	const docs = [];
	for (const name of ['before', 'after', 'hidden']) docs.push(await open(name));
	if (phase === 'edit') {
		await change(docs, 'draft-');
		// Modify the first file before the first timer, preserving its original length.
		fs.writeFileSync(disk('before'), 'two');
		emit({ event: 'dirty' });
		if (scenario === 'continuous') {
			for (let i = 0; i < 20; i++) {
				await wait(60);
				await change(docs, 'x');
			}
		}
		emit({ event: 'ready' });
		if (scenario === 'quit') await v.commands.executeCommand('workbench.action.quit');
		return;
	}
	const draft = (scenario === 'continuous' ? 'x'.repeat(20) : '') + 'draft-old';
	for (const [i, doc] of docs.entries()) {
		assert.equal(doc.getText(), draft, 'missing draft ' + doc.fileName);
		assert.ok(doc.isDirty, 'unexpectedly clean ' + doc.fileName);
		const external = ['two', 'longer-external', 'old'][i];
		assert.equal(fs.readFileSync(doc.fileName, 'utf8'), external);
		const accepted = i === 2;
		assert.equal(await doc.save(), accepted, 'unexpected save result ' + doc.fileName);
		assert.equal(doc.isDirty, !accepted);
		assert.equal(doc.getText(), draft);
		assert.equal(fs.readFileSync(doc.fileName, 'utf8'), accepted ? draft : external);
	}
	emit({ event: 'verified' });
}

exports.activate = () => {
	setTimeout(() => run().catch(error => emit({ event: 'error', message: String(error.stack) })), 0);
};
