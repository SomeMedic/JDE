// Run in the isolated extension host, with ms-vscode.js-debug and Node on PATH.
// The session and DAP checks build on ../jde-workflows/languages.js.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const v = require('vscode');

async function until(test, message, timeout = 7000) {
	const end = Date.now() + timeout;
	do {
		if (test()) return;
		await new Promise(resolve => setTimeout(resolve, 70));
	} while (Date.now() < end);
	throw new Error(message);
}

function alive(pid) {
	assert.ok(Number.isInteger(pid) && pid > 1, 'Invalid fixture PID');
	try {
		return process.kill(pid, 0);
	} catch (error) {
		if (error.code === 'ESRCH') return false;
		throw error;
	}
}

async function terminals(cwd, check) {
	const owned = [];
	const closed = new Set();
	const listener = v.window.onDidCloseTerminal(terminal => closed.add(terminal));
	const start = async (label, parentTerminal) => {
		const marker = path.join(cwd, label + '.pid');
		const script = 'printf "%s\\n" "$$" > ' + label + '.pid && ' +
			(parentTerminal ? 'exec /bin/sleep 120' :
				'while IFS= read -r line; do printf "%s:%s" "$$" "$line" > ' + label + '.reply; done');
		const terminal = v.window.createTerminal({
			name: 'JDE ' + label, cwd, shellPath: '/bin/sh', shellArgs: ['-c', script],
			...(parentTerminal ? { location: { parentTerminal } } : {}),
		});
		owned.push(terminal);
		terminal.show(true);
		await until(() => v.window.activeTerminal === terminal && fs.existsSync(marker) && fs.statSync(marker).size,
			label + ' did not start or become active');
		const pid = Number(fs.readFileSync(marker, 'utf8'));
		assert.ok(alive(pid));
		return { label, terminal, pid };
	};
	const ping = async ({ terminal, label, pid }, text) => {
		const file = path.join(cwd, label + '.reply');
		assert.ok(alive(pid) && !closed.has(terminal), label + ' exited unexpectedly');
		terminal.sendText(text);
		await until(() => fs.existsSync(file) && fs.readFileSync(file, 'utf8') === pid + ':' + text,
			label + ' did not respond to ' + text);
	};
	try {
		const first = await start('first');
		const second = await start('second');
		assert.notEqual(first.pid, second.pid);
		await ping(first, 'alpha');
		await ping(second, 'beta');
		await check('terminal.independent', { pids: [first.pid, second.pid] });

		const pane = await start('split', second.terminal);
		assert.equal(new Set([first.pid, second.pid, pane.pid]).size, 3);
		// Moving between panes stays within the group. A third standalone tab would fail.
		await v.commands.executeCommand('workbench.action.terminal.focusPreviousPane');
		await until(() => v.window.activeTerminal === second.terminal, 'Split has no previous pane');
		await v.commands.executeCommand('workbench.action.terminal.focusNextPane');
		await until(() => v.window.activeTerminal === pane.terminal, 'Cannot focus new split');
		await check('terminal.split', { parent: second.pid, child: pane.pid });

		// A tab disappearing is insufficient evidence that the actual process stopped.
		pane.terminal.dispose();
		await until(() => closed.has(pane.terminal) && !alive(pane.pid), 'Split process survived disposal');
		await ping(second, 'still-here');
		await ping(first, 'still-running');
		first.terminal.dispose();
		second.terminal.dispose();
		await until(() => closed.has(first.terminal) && closed.has(second.terminal) && !alive(first.pid) && !alive(second.pid),
			'Terminal processes survived cleanup');
		await check('terminal.stop', { exited: pane.pid, responding: [first.pid, second.pid] });
	} finally {
		for (const terminal of owned.reverse()) if (!closed.has(terminal)) terminal.dispose();
		listener.dispose();
	}
}

async function debug(folder, cwd, check) {
	const extension = v.extensions.getExtension('ms-vscode.js-debug');
	assert.ok(extension, 'Install ms-vscode.js-debug in the isolated extensions directory');
	assert.ok(!v.debug.activeDebugSession, 'Runtime probe needs a fresh test window');
	await extension.activate();
	const node = process.env.JDE_DAY_NODE || execFileSync('/usr/bin/which', ['node'], { encoding: 'utf8' }).trim();
	const file = path.join(cwd, 'debug.cjs');
	const marker = path.join(cwd, 'completed');
	const program = [
		"const fs = require('node:fs');",
		'const answer = 6 * 7;',
		"fs.writeFileSync(__dirname + '/completed', JSON.stringify({ answer, pid: process.pid }));",
	];
	const line = program.length;
	fs.writeFileSync(file, program.join('\n') + '\n');
	const source = v.Uri.file(file);
	await v.window.showTextDocument(await v.workspace.openTextDocument(source));
	const point = new v.SourceBreakpoint(new v.Location(source, new v.Position(line - 1, 0)));
	const config = {
		name: 'JDE day breakpoint', request: 'launch', type: 'pwa-node', program: file, cwd,
		console: 'internalConsole', runtimeExecutable: node, autoAttachChildProcesses: false, sourceMaps: false,
	};
	const sessions = new Map();
	const ended = new Set();
	const terminated = new Set();
	const trace = [];
	let stopped, failed;
	const listeners = [
		v.debug.onDidStartDebugSession(session => {
			if (session.configuration.program === file || session.name === config.name || sessions.has(session.parentSession?.id)) {
				sessions.set(session.id, session);
			}
		}),
		v.debug.onDidTerminateDebugSession(session => {
			ended.add(session.id);
			sessions.delete(session.id);
		}),
		v.debug.registerDebugAdapterTrackerFactory('*', {
			createDebugAdapterTracker(session) {
				return {
					onDidSendMessage(message) {
						if (message.type === 'event') {
							trace.push(message.event);
							if (message.event === 'terminated') terminated.add(session.id);
							if (message.event === 'stopped') stopped = { session, event: message.body };
							if (message.event === 'exited' && message.body.exitCode !== 0) {
								failed = 'Unexpected debugger exit code ' + message.body.exitCode;
							}
						} else if (message.type === 'response' && !message.success && message.command === 'launch') {
							failed = message.message || 'Debugger launch failed';
						}
					},
					onError(error) {
						// js-debug closes the transport after the DAP terminated event.
						// A disconnect before that event must still fail the test.
						if (terminated.has(session.id) && error.message === 'connection closed') return;
						failed = String(error);
					},
				};
			},
		}),
	];
	try {
		v.debug.addBreakpoints([point]);
		assert.ok(await v.debug.startDebugging(folder, config), 'startDebugging returned false');
		await until(() => failed || stopped, 'Did not hit a breakpoint', 18000);
		if (failed) throw new Error(failed);
		const { session, event } = stopped;
		assert.equal(event.reason, 'breakpoint');
		const { threadId } = event;
		const { stackFrames } = await session.customRequest('stackTrace', { threadId });
		const frame = stackFrames[0];
		assert.equal(fs.realpathSync(frame.source.path), file);
		assert.equal(frame.line, line);
		const answer = await session.customRequest('evaluate', { frameId: frame.id, expression: 'answer', context: 'watch' });
		assert.equal(answer.result, '42');
		assert.ok(!fs.existsSync(marker), 'Debuggee ran past the breakpoint');
		await check('debug.breakpoint', { version: extension.packageJSON.version, line, answer: answer.result });
		await session.customRequest('continue', { threadId });
		await until(() => failed || (ended.has(session.id) && fs.existsSync(marker)),
			'Debugger did not finish after continue', 15000);
		if (failed) throw new Error(failed);
		const result = JSON.parse(fs.readFileSync(marker, 'utf8'));
		assert.equal(result.answer, 42);
		await until(() => !alive(result.pid), 'Debugged process is still alive');
		await check('debug.continue', result);
	} catch (error) {
		throw new Error(error.message + ' (DAP: ' + trace.slice(-20).join(', ') + ')', { cause: error });
	} finally {
		v.debug.removeBreakpoints([point]);
		for (const session of Array.from(sessions.values()).reverse()) {
			await v.debug.stopDebugging(session).catch(() => {});
		}
		listeners.forEach(listener => listener.dispose());
	}
}

exports.run = async function (base, phase, check) {
	assert.equal(phase, 'runtime');
	const root = fs.realpathSync(path.join(base, 'sample'));
	const folder = v.workspace.workspaceFolders?.find(f => fs.realpathSync(f.uri.fsPath) === root);
	assert.ok(folder && v.workspace.isTrusted, 'Open the trusted sample fixture');
	const cwd = fs.mkdtempSync(path.join(root, '.jde-day-runtime-'));
	try {
		const errors = [];
		await terminals(cwd, check).catch(error => errors.push(error));
		await debug(folder, cwd, check).catch(error => errors.push(error));
		if (errors.length === 1) throw errors[0];
		if (errors.length) throw new AggregateError(errors, errors.map(e => e.stack).join('\n'));
	} finally {
		fs.rmSync(cwd, { force: true, recursive: true });
	}
};
