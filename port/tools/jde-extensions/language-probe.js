// Executed inside the packaged editor. All requests go through the public extension API.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const v = require('vscode');

const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
const command = (name, ...args) => v.commands.executeCommand('vscode.execute' + name + 'Provider', ...args);

async function bounded(promise, deadline, stage) {
	let timer;
	try {
		return await Promise.race([promise, new Promise((_, reject) => {
			timer = setTimeout(() => reject(new Error('Timed out during ' + stage)), Math.max(0, deadline - Date.now()));
		})]);
	} finally {
		clearTimeout(timer);
	}
}

async function navigation(doc, result, deadline) {
	const text = doc.getText();
	const declaration = doc.positionAt(text.indexOf('jdeValue'));
	const call = doc.positionAt(text.lastIndexOf('jdeValue') + 1);
	const missing = doc.positionAt(text.indexOf('jdeMissing') + 1);
	assert.ok(declaration.line < call.line && call.line < missing.line, 'bad fixture');
	// A provider may be registered before its server finishes indexing the file.
	while (Date.now() < deadline) {
		if (!result.definition) {
			const links = await bounded(command('Definition', doc.uri, call), deadline, 'definition');
			const link = links?.find(d => (d.targetUri || d.uri).fsPath === doc.uri.fsPath &&
				(d.targetSelectionRange || d.range || d.targetRange).contains(declaration));
			if (link) result.definition = { from: call.line + 1, to: declaration.line + 1 };
		}
		const diagnostics = v.languages.getDiagnostics(doc.uri);
		const diagnostic = diagnostics.find(d => d.severity === v.DiagnosticSeverity.Error &&
			d.range.contains(missing) && /jdeMissing/i.test(d.message));
		if (diagnostic) result.diagnostic = {
			line: missing.line + 1, source: diagnostic.source, message: diagnostic.message.slice(0, 180),
		};
		if (result.definition && result.diagnostic) return;
		await delay(350);
	}
	const absent = ['definition', 'diagnostic'].filter(key => !result[key]);
	throw new Error('No matching ' + absent.join(' or ') + ' for ' + result.file);
}

async function dockerfile(doc, result, deadline) {
	const position = new v.Position(1, 2); // CO after FROM scratch
	while (Date.now() < deadline) {
		const completions = await bounded(command('CompletionItem', doc.uri, position), deadline, 'completion');
		const labels = (completions?.items || []).map(item =>
			typeof item.label === 'string' ? item.label : item.label.label);
		const copy = labels.find(label => /^COPY\b/i.test(label));
		if (copy) {
			result.completion = copy;
			return;
		}
		await delay(350);
	}
	throw new Error('Dockerfile completion did not suggest COPY');
}

async function debuggerCheck(doc, result, deadline) {
	const folder = v.workspace.getWorkspaceFolder(doc.uri);
	const name = 'JDE local LLDB check';
	const point = new v.SourceBreakpoint(new v.Location(doc.uri, new v.Position(2, 0)));
	let target, stop, failure;
	const tracker = v.debug.registerDebugAdapterTrackerFactory('lldb-dap', {
		createDebugAdapterTracker(session) {
			if (session.name !== name) return;
			target = session;
			return {
				onDidSendMessage(message) {
					if (message.type === 'event' && message.event === 'stopped') stop = message.body;
					if (message.type === 'response' && !message.success && message.command === 'launch') {
						failure = message.message || 'launch failed';
					}
				},
				onError(error) { failure = String(error); },
			};
		},
	});
	try {
		v.debug.addBreakpoints([point]);
		const launched = await bounded(v.debug.startDebugging(folder, {
			name, type: 'lldb-dap', request: 'launch', cwd: folder.uri.fsPath,
			program: path.join(folder.uri.fsPath, 'debug-example'), disableASLR: false,
		}), deadline, 'LLDB launch');
		assert.ok(launched, 'LLDB did not start');
		while (!stop && !failure && Date.now() < deadline) await delay(100);
		assert.ok(stop, failure || 'LLDB never stopped');
		assert.equal(stop.reason, 'breakpoint');
		const trace = await bounded(target.customRequest('stackTrace', { threadId: stop.threadId }), deadline, 'stackTrace');
		const frame = trace.stackFrames.find(f => f.source?.path === doc.uri.fsPath && f.line === 3);
		assert.ok(frame, 'LLDB stopped outside the fixture');
		const value = await bounded(target.customRequest('evaluate', {
			expression: 'answer', frameId: frame.id, context: 'watch',
		}), deadline, 'evaluate');
		assert.equal(value.result, '42');
		result.breakpoint = { line: frame.line, value: value.result };
	} finally {
		v.debug.removeBreakpoints([point]);
		tracker.dispose();
		if (target) await bounded(v.debug.stopDebugging(target), Date.now() + 3000, 'LLDB shutdown');
	}
}

exports.run = async () => {
	const cases = JSON.parse(fs.readFileSync(path.join(__dirname, 'cases.json'), 'utf8'));
	const output = path.join(__dirname, 'observed.json');
	const observed = {};
	const save = () => {
		fs.writeFileSync(output + '.tmp', JSON.stringify(observed));
		fs.renameSync(output + '.tmp', output);
	};
	const [folder] = v.workspace.workspaceFolders;
	for (const { language, id, version, file, directory, error } of cases) {
		const start = Date.now();
		const deadline = start + 42000;
		const result = observed[language] = { id, version, file, ok: false, stage: 'lookup' };
		save();
		try {
			if (error) throw new Error(error);
			const extension = v.extensions.getExtension(id);
			assert.ok(extension, id + ' is missing');
			assert.equal(extension.packageJSON.version, version);
			assert.equal(fs.realpathSync(extension.extensionPath), fs.realpathSync(directory));
			result.stage = 'open';
			save();
			const uri = v.Uri.joinPath(folder.uri, file);
			const doc = await bounded(v.workspace.openTextDocument(uri), deadline, result.stage);
			await bounded(v.window.showTextDocument(doc, { preview: false }), deadline, result.stage);
			assert.equal(doc.languageId, language === 'lldb' ? 'c' : language);
			result.stage = 'activation';
			save();
			await bounded(extension.activate(), deadline, result.stage);
			assert.ok(extension.isActive, id + ' did not activate');
			result.stage = language === 'lldb' ? 'debug' : language === 'dockerfile' ? 'completion' : 'navigation';
			save();
			if (language === 'lldb') await debuggerCheck(doc, result, deadline);
			else if (language === 'dockerfile') await dockerfile(doc, result, deadline);
			else await navigation(doc, result, deadline);
			result.ok = true;
			result.stage = 'done';
		} catch (failure) {
			result.error = String(failure).slice(0, 650);
			console.error(id, result.stage, result.error);
		}
		result.elapsedMs = Date.now() - start;
		save();
	}
	assert.ok(cases.length && Object.values(observed).every(r => r.ok), 'One or more language checks failed');
};
