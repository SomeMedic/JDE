// Optional external extensions. A successful launch without a stopped frame must fail.
const assert = require('node:assert/strict');
const path = require('node:path');
const fs = require('node:fs');
const v = require('vscode');

async function activate(id) {
	const extension = v.extensions.getExtension(id);
	assert.ok(extension, id + ' is missing');
	await extension.activate();
	assert.ok(extension.isActive, id + ' did not activate');
	return extension.packageJSON.version;
}

async function analyzer({ open, until, command, file }) {
	const editor = await open('demo/src/main.rs');
	const version = await activate('rust-lang.rust-analyzer');
	const source = editor.document.uri;
	const target = file('kit/src/lib.rs');
	const call = new v.Position(1, 25);
	await until(async () => {
		const defs = await command('vscode.executeDefinitionProvider', source, call);
		return defs?.some(d => (d.targetUri || d.uri).fsPath === target);
	}, 'rust-analyzer did not resolve kit::increment', 25000);
	const refs = await command('vscode.executeReferenceProvider', source, call);
	assert.ok(refs.some(r => r.uri.fsPath === source.fsPath) && refs.some(r => r.uri.fsPath === target));
	const rename = await command('vscode.executeDocumentRenameProvider', source, call, 'plus_one');
	assert.ok(rename?.get(source)?.length && rename.get(v.Uri.file(target))?.length, 'incomplete Rust rename');
	const hovers = await command('vscode.executeHoverProvider', source, call);
	assert.ok(hovers?.length, 'no Rust hover');
	return version;
}

async function restartAnalyzer({ open, command, root, until, file }) {
	const base = path.dirname(root);
	const lastPid = () => fs.readFileSync(path.join(base, 'analyzer-pids'), 'utf8').trim().split('\n').at(-1);
	const editor = await open('service-rust.txt');
	assert.ok(await editor.edit(edit => edit.insert(new v.Position(0, 0), 'local/')));
	const before = lastPid();
	fs.writeFileSync(path.join(base, 'stop-analyzer'), before);
	await until(() => !fs.existsSync(path.join(base, 'stop-analyzer')), 'no active analyzer', 2500);
	let restart = 'automatic';
	try {
		await until(() => lastPid() !== before, 'not restarted', 4000);
	} catch {
		restart = 'requested';
		await command('rust-analyzer.restartServer');
		await until(() => lastPid() !== before, 'restart did not replace analyzer', 6000);
	}
	const source = (await open('demo/src/main.rs')).document.uri;
	const start = Date.now();
	const replies = new Set();
	let attempts = 0;
	try {
		await until(async () => {
			attempts++;
			const defs = await command('vscode.executeDefinitionProvider', source, new v.Position(1, 25));
			const targets = (defs || []).map(d => path.relative(root, (d.targetUri || d.uri).fsPath));
			replies.add(JSON.stringify(targets));
			return targets.length === 1 && targets[0] === 'kit/src/lib.rs';
		}, 'cross-crate definition did not recover cleanly', 20000);
	} catch (error) {
		throw new Error(error.message + ' after ' + attempts + ' calls: ' + [...replies].join(', '));
	}
	assert.ok(editor.document.isDirty && editor.document.getText() === 'local/initial');
	return { restart, attempts, definitionMs: Date.now() - start };
}

async function formatting({ open, command }) {
	const editor = await open('kit/src/lib.rs');
	const doc = editor.document;
	const edits = await command('vscode.executeFormatDocumentProvider', doc.uri, { insertSpaces: true, tabSize: 4 });
	assert.ok(edits?.length, 'no formatting edits');
	const formatted = edits.slice().sort((a, b) => b.range.start.compareTo(a.range.start))
		.reduce((text, edit) => text.slice(0, doc.offsetAt(edit.range.start))
			+ edit.newText + text.slice(doc.offsetAt(edit.range.end)), doc.getText());
	assert.match(formatted, /i32 \{\n    n \+ 1\n\}/);
}

async function runTest({ open, command, file, until, wait }) {
	const editor = await open('kit/src/lib.rs');
	editor.selection = new v.Selection(2, 5, 2, 5);
	await wait(900);
	await command('testing.runAtCursor');
	await until(() => fs.existsSync(file('kit/test-ran')), 'adds_one did not run', 12000);
	assert.equal(fs.readFileSync(file('kit/test-ran'), 'utf8'), 'ok');
	await wait(400);
	assert.ok(!fs.existsSync(file('kit/another-ran')), 'the unrelated test also ran');
}

async function breakpoint({ root, file, node, open, until }, isRust) {
	const id = isRust ? 'vadimcn.vscode-lldb' : 'ms-vscode.js-debug';
	const version = await activate(id);
	const name = isRust ? 'demo/src/main.rs' : 'debug.ts';
	const source = (await open(name)).document.uri;
	const line = isRust ? 3 : 2;
	const point = new v.SourceBreakpoint(new v.Location(source, new v.Position(line - 1, 0)));
	const config = {
		type: isRust ? 'lldb' : 'pwa-node', name: 'JDE ' + id, request: 'launch', cwd: root,
		...(isRust ? { program: file('target/debug/demo'), terminal: 'console' } : {
			program: file('debug.js'), runtimeExecutable: node, console: 'internalConsole',
			sourceMaps: true, outFiles: [file('debug.js')], autoAttachChildProcesses: false,
		}),
	};
	let stopped, failed;
	const trace = [];
	const sessions = new Map();
	const listeners = [
		v.debug.onDidStartDebugSession(session => sessions.set(session.id, session)),
		v.debug.onDidTerminateDebugSession(session => sessions.delete(session.id)),
		v.debug.registerDebugAdapterTrackerFactory('*', {
			createDebugAdapterTracker(session) {
				return {
					onDidSendMessage(message) {
						if (message.type === 'event') {
							trace.push(message.event);
							if (message.event === 'stopped') stopped = { session, event: message.body };
						} else if (message.type === 'response' && !message.success && message.command === 'launch') {
							failed = message.message || 'launch failed';
						}
					},
					onError(error) { failed = String(error); },
				};
			},
		}),
	];
	try {
		v.debug.addBreakpoints([point]);
		assert.ok(await v.debug.startDebugging(v.workspace.workspaceFolders[0], config), 'startDebugging returned false');
		try {
			await until(() => stopped || failed, 'no breakpoint', 18000);
		} catch (error) {
			throw new Error(error.message + ' (' + trace.slice(-12).join(', ') + ')');
		}
		if (failed) throw new Error(failed);
		const { session, event } = stopped;
		assert.equal(event.reason, 'breakpoint');
		const { stackFrames } = await session.customRequest('stackTrace', { threadId: event.threadId });
		const frame = stackFrames.find(frame => path.resolve(frame.source?.path || '') === source.fsPath && frame.line === line);
		assert.ok(frame, 'breakpoint did not resolve to ' + name);
		const value = await session.customRequest('evaluate', { frameId: frame.id, expression: 'answer', context: 'watch' });
		assert.equal(value.result, '42');
		await session.customRequest('continue', { threadId: event.threadId });
		return [version, name, line, value.result];
	} finally {
		v.debug.removeBreakpoints([point]);
		for (const session of Array.from(sessions.values()).reverse()) {
			await v.debug.stopDebugging(session).catch(() => {});
		}
		listeners.forEach(listener => listener.dispose());
	}
}

exports.analyzer = analyzer;
exports.restartAnalyzer = restartAnalyzer;
exports.run = async options => {
	if (options.rust) {
		await options.check('30 rust-analyzer cross-crate navigation', () => analyzer(options), 35000);
		await options.check('30 rustfmt edits', () => formatting(options));
		await options.check('30 Rust test at cursor', () => runTest(options), 16000);
		await options.check('36 interrupt and restart rust-analyzer', () => restartAnalyzer(options), 38000);
	}
	if (!options.debug) return;
	await options.check('31 Node source map and local variable', () => breakpoint(options, false), 30000);
	if (options.rust) await options.check('30 CodeLLDB and local variable', () => breakpoint(options, true), 30000);
};
