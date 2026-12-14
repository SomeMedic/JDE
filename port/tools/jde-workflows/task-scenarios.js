// Test the debugger's pre-launch boundary without starting a real debuggee.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const v = require('vscode');

function observeLaunch(before, after) {
	return v.debug.registerDebugConfigurationProvider('jde-test-launch', {
		resolveDebugConfiguration(folder, configuration) {
			before.push(folder.uri.fsPath);
			return configuration;
		},
		resolveDebugConfigurationWithSubstitutedVariables(folder) {
			// debugService.ts calls this only after a successful preLaunchTask.
			after.push(folder.uri.fsPath);
			return null; // No adapter or running session is needed for this check.
		},
	});
}

exports.preLaunch = async ({ base, check }) => {
	await check('08 cancelled and invalid input keep the previous build out of the debugger', async () => {
		const [folder] = v.workspace.workspaceFolders;
		const artifact = path.join(base, 'build-id.txt');
		const snapshot = () => ({
			id: fs.readFileSync(artifact, 'utf8'),
			mtime: fs.statSync(artifact, { bigint: true }).mtimeNs,
		});
		const before = [], after = [], inputs = [];
		const provider = observeLaunch(before, after);
		let value;
		const variable = v.commands.registerCommand('jde.buildId', () => {
			inputs.push(value);
			return value;
		});
		const launch = () => v.debug.startDebugging(folder, {
			name: 'JDE build', type: 'jde-test-launch', request: 'launch', preLaunchTask: 'jde-build-id',
		}, { suppressSaveBeforeStart: true });
		try {
			const previous = snapshot();
			assert.equal(previous.id, 'previous-build');
			for (const invalid of [undefined, 123]) {
				value = invalid;
				assert.equal(await launch(), false);
				assert.deepEqual(snapshot(), previous, 'cancelled build changed the artifact');
				assert.deepEqual(after, [], 'debugger received a stale artifact');
			}
			value = 'fresh-build';
			await launch();
			assert.deepEqual(inputs, [undefined, 123, 'fresh-build'], 'input command was skipped');
			assert.deepEqual(before, Array(3).fill(folder.uri.fsPath));
			assert.deepEqual(after, [folder.uri.fsPath], 'valid control build did not reach the debugger');
			assert.equal(snapshot().id, 'fresh-build');
			return 'two rejected inputs, one valid build';
		} finally {
			variable.dispose();
			provider.dispose();
		}
	}, 25000);
};

exports.watcher = async ({ base, check, until }) => {
	await check('16 a watcher stays active across failed dependencies and ends once on cancellation', async () => {
		const tasks = await v.tasks.fetchTasks();
		const run = name => v.tasks.executeTask(tasks.find(t => t.name === 'jde-' + name));
		const active = execution => v.tasks.taskExecutions.includes(execution);
		const ended = [];
		const listener = v.tasks.onDidEndTask(event => ended.push(event.execution));
		let watcher;
		try {
			watcher = await run('watch');
			await until(() => fs.existsSync(path.join(base, 'watch.started')), 'watcher did not start');
			fs.writeFileSync(path.join(base, 'watch.input'), 'changed');
			await until(() => fs.existsSync(path.join(base, 'watch.idle')), 'watcher missed the edit');
			for (const name of ['missing', 'blocked']) {
				const rejected = await run(name);
				await until(() => ended.includes(rejected) && !active(rejected), name + ' still active');
				assert.equal(ended.filter(e => e === rejected).length, 1, name + ' ended multiple times');
				assert.ok(active(watcher) && !ended.includes(watcher), 'rejection ended a different task');
			}
			watcher.terminate();
			await until(() => ended.includes(watcher) && !active(watcher), 'cancelled watcher still active');
			assert.equal(ended.filter(e => e === watcher).length, 1);
		} finally {
			if (watcher && active(watcher)) watcher.terminate();
			listener.dispose();
		}
	}, 19000);
};

exports.multiRoot = async ({ check, until }) => {
	await check('10 selected task, dependencies and compound launch keep their folders', async () => {
		const [first, second] = v.workspace.workspaceFolders;
		const order = folder => {
			const marker = path.join(folder.uri.fsPath, 'jde-task-order.txt');
			return fs.existsSync(marker) ? fs.readFileSync(marker, 'utf8').trim().split('\n') : [];
		};
		const builds = (await v.tasks.fetchTasks()).filter(task => task.name === 'jde-shared-build');
		assert.equal(builds.length, 2, 'expected a build in each workspace folder');
		const selected = builds.find(task => task.scope.uri?.fsPath === second.uri.fsPath);
		assert.ok(selected, 'missing second-folder task');
		await v.tasks.executeTask(selected);
		await until(() => order(second).length === 2 &&
			!v.tasks.taskExecutions.some(e => e.task.name.startsWith('jde-shared-')),
		'second-folder task did not finish in its own root', 9000);
		assert.deepEqual(order(first), []);
		assert.deepEqual(order(second), ['prepare', 'build']);
		const before = [], after = [];
		const provider = observeLaunch(before, after);
		try {
			await v.debug.startDebugging(first, 'JDE both', { suppressSaveBeforeStart: true });
			const expected = [first.uri.fsPath, second.uri.fsPath].sort();
			assert.deepEqual(before.sort(), expected, 'wrong launch roots');
			assert.deepEqual(after.sort(), expected, 'one member did not finish its build');
			// The first prepare belongs to the compound itself.
			assert.deepEqual(order(first), ['prepare', 'prepare', 'build']);
			assert.deepEqual(order(second), ['prepare', 'build', 'prepare', 'build']);
			return [order(first), order(second)];
		} finally {
			provider.dispose();
		}
	}, 30000);
};
