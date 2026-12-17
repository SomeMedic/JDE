// Activated inside JDE. All resources belong to the temporary day profile.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const v = require('vscode');
const base = path.resolve(__dirname, '../..');
const options = JSON.parse(fs.readFileSync(path.join(base, 'control.json'), 'utf8'));
const { phase } = options;
const emit = row => fs.appendFileSync(path.join(base, phase + '.jsonl'), JSON.stringify(row) + '\n');
const check = (name, detail) => emit({ name, detail });
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));

async function switchProject() {
	const checkpoint = path.join(base, 'step');
	const step = fs.existsSync(checkpoint) ? Number(fs.readFileSync(checkpoint)) : 0;
	const root = v.workspace.workspaceFolders[0].uri.fsPath;
	const folder = step === 1 ? 'second' : 'sample';
	assert.equal(fs.realpathSync(root), path.join(base, folder));
	if (step === 2) {
		for (let n = 0; n < 80 && !v.window.activeTextEditor; n++) await wait(100);
		const editor = v.window.activeTextEditor;
		assert.equal(editor?.document.fileName, path.join(root, 'first.txt'));
		assert.equal(editor.selection.active.line, 2);
		assert.equal(editor.selection.active.character, 2);
		check('project return and cursor', folder);
		return true;
	}
	const file = step === 0 ? 'first.txt' : 'other.txt';
	const editor = await v.window.showTextDocument(v.Uri.file(path.join(root, file)), { preview: false });
	if (!step) editor.selection = new v.Selection(2, 2, 2, 2);
	await wait(450);
	check('project open', folder);
	fs.writeFileSync(checkpoint, String(step + 1));
	await v.commands.executeCommand('vscode.openFolder', v.Uri.file(path.join(base, step ? 'sample' : 'second')),
		{ forceReuseWindow: true });
	return false; // The replacement extension host continues from the checkpoint.
}

async function extensions() {
	const debuggerExtension = v.extensions.getExtension('ms-vscode.js-debug');
	if (options.version) {
		assert.equal(debuggerExtension?.packageJSON.version, options.version);
		await debuggerExtension.activate();
		assert.ok(debuggerExtension.isActive);
		assert.ok((await v.commands.getCommands(true)).includes('extension.js-debug.prettyPrint'));
	} else {
		assert.equal(debuggerExtension, undefined);
	}
	check('extension ' + phase, options.version ?? null);
}

exports.activate = () => {
	setTimeout(async () => {
		try {
			if (options.file) await require('./providers').run(base, options, check);
			else if (phase === 'runtime') await require('./runtime').run(base, phase, check);
			else if (phase === 'first' || phase === 'reopen') await require('./operations').run(base, phase, check);
			else if (phase === 'legacy' || phase === 'migrated') {
				await require('./operations').settings(base, phase === 'legacy' ? 'first' : 'reopen', check);
			}
			else if (phase === 'switch') {
				if (!await switchProject()) return;
			} else await extensions();
		} catch (error) {
			emit({ error: error.stack || String(error) });
		}
		emit({ done: true });
		await v.commands.executeCommand('workbench.action.quit');
	}, 150);
};
