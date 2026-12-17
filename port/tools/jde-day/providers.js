// Public language APIs only, in independent workspaces with a single target language.
const assert = require('node:assert/strict');
const path = require('node:path');
const fs = require('node:fs');
const v = require('vscode');
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const command = (kind, ...args) => v.commands.executeCommand('vscode.execute' + kind + 'Provider', ...args);

async function poll(query, seconds, message) {
	const end = Date.now() + seconds * 1000;
	do {
		const value = await query();
		if (value) return value;
		await sleep(250);
	} while (Date.now() < end);
	throw new Error(message());
}

exports.run = async (base, options, check) => {
	const root = path.join(base, 'sample');
	const source = v.Uri.file(path.join(root, options.file));
	const target = path.join(root, options.target);
	const ext = v.extensions.getExtension(options.extension);
	assert.ok(ext, options.extension + ' missing');
	const editor = await v.window.showTextDocument(source, { preview: false });
	const doc = editor.document;
	const original = doc.getText();
	const start = original.lastIndexOf('fare(');
	assert.ok(start > -1);
	const pos = doc.positionAt(start + 2);
	const location = new v.Range(doc.positionAt(start), doc.positionAt(start + 4));
	const errors = () => v.languages.getDiagnostics(doc.uri).filter(d => d.severity === v.DiagnosticSeverity.Error);
	const describe = () => JSON.stringify(errors().map(d => [d.source, d.message.slice(0, 130)]).slice(0, 4));
	await ext.activate();
	check('activated', { id: ext.id, version: ext.packageJSON.version, language: doc.languageId });
	const failures = [];
	async function test(kind, query) {
		try {
			const result = await query();
			check(kind, result);
		} catch (error) {
			failures.push(kind + ': ' + error.message);
		}
	}
	await test('definition', async () => {
		const links = await poll(async () => {
			const results = await command('Definition', doc.uri, pos);
			return results?.find(link => (link.targetUri ?? link.uri).fsPath === target);
		}, 38, () => 'no inter-file definition ' + describe());
		const range = links.targetSelectionRange || links.range || links.targetRange;
		const sibling = await v.workspace.openTextDocument(v.Uri.file(target));
		assert.ok(sibling.getText(range).includes('fare') || sibling.lineAt(range.start).text.includes('fare'));
		return { target: options.target, line: range.start.line + 1 };
	});
	await test('completion', async () => {
		const label = await poll(async () => {
			const res = await command('CompletionItem', doc.uri, pos);
			return res?.items.map(i => typeof i.label === 'string' ? i.label : i.label.label)
				.find(name => /^fare\b/.test(name));
		}, 7, () => 'fare not suggested');
		return { label };
	});
	await test('rename', async () => {
		// A rename at an import use may legitimately rename just the local alias.
		const sibling = await v.workspace.openTextDocument(v.Uri.file(target));
		const at = sibling.getText().indexOf('fare(');
		assert.ok(at >= 0);
		let touched;
		await poll(async () => {
			const edit = await command('DocumentRename', sibling.uri, sibling.positionAt(at + 1), 'routeFare');
			touched = edit?.entries().filter(([, values]) =>
				values.some(item => item.newText.includes('routeFare'))).map(([uri]) => path.relative(root, uri.fsPath)) ?? [];
			return touched.includes(options.file) && touched.includes(options.target);
		}, 25, () => 'partial rename ' + JSON.stringify(touched));
		return { files: touched.sort() };
	});
	try {
		const missing = 'jdeMissingFare';
		assert.ok(await editor.edit(edit => edit.replace(location, missing)));
		// rust-analyzer runs cargo check on save, including identifiers in macros.
		if (options.phase === 'rust') assert.ok(await doc.save());
		await test('diagnostic', async () => {
			const item = await poll(() => errors().find(d => d.range.contains(pos) && /jdeMissingFare/i.test(d.message)),
				18, () => 'missing error for unresolved name ' + describe());
			return { source: item.source, line: item.range.start.line + 1, message: item.message.slice(0, 130) };
		});
		await v.commands.executeCommand('undo');
		await poll(() => doc.getText() === original, 4, () => 'undo did not restore file');
		if (options.phase === 'rust') assert.ok(await doc.save());
		await poll(() => !errors().length, 15, () => 'errors after correcting code ' + describe());
		assert.equal(fs.readFileSync(source.fsPath, 'utf8'), original);
		check('restored', { clean: !doc.isDirty });
	} finally {
		if (doc.isDirty) await v.commands.executeCommand('workbench.action.revertAndCloseActiveEditor');
	}
	await test('task', async () => {
		const task = (await v.tasks.fetchTasks()).find(t => t.name === 'jde-day-build');
		assert.ok(task, 'project build task missing');
		let ended;
		const subscription = v.tasks.onDidEndTaskProcess(event => {
			if (event.execution.task.name === task.name) ended = event;
		});
		try {
			await v.tasks.executeTask(task);
			await poll(() => ended, 75, () => 'SDK task did not exit');
			assert.equal(ended.exitCode, 0);
			const stdout = fs.readFileSync(path.join(base, 'program.out'), 'utf8').trim();
			assert.equal(stdout, '220');
			return { exit: ended.exitCode, stdout };
		} finally {
			subscription.dispose();
		}
	});
	if (failures.length) throw new Error(failures.join('\n'));
};
