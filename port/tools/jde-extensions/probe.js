// Executed by the packaged extension host, not by an external Node process.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const vscode = require('vscode');

exports.run = async () => {
	// The API interceptor assigns vscode.l10n by the real path of the requiring file.
	const emmet = vscode.extensions.getExtension('vscode.emmet');
	assert.ok(emmet, 'Missing built-in Emmet extension');
	const owner = fs.realpathSync(emmet.extensionPath);
	const helper = fs.realpathSync(path.join(owner, 'node_modules', '@vscode', 'emmet-helper'));
	assert.ok(helper.startsWith(owner + path.sep), 'Emmet helper would load the fallback extension API');
	const expected = JSON.parse(fs.readFileSync(path.join(__dirname, 'expected.json'), 'utf8'));
	const observed = {};
	const failures = [];
	const write = () => fs.writeFileSync(path.join(__dirname, 'observed.json'), JSON.stringify(observed));
	for (const [id, { version, directory, command }] of Object.entries(expected)) {
		let timer;
		let stage = 'lookup';
		const progress = (name) => {
			stage = name;
			observed[id] = { stage };
			write();
		};
		try {
			progress('lookup');
			const extension = vscode.extensions.getExtension(id);
			assert.ok(extension, id + ' is absent from the extension host');
			assert.equal(extension.packageJSON.version, version, id);
			assert.equal(fs.realpathSync(extension.extensionPath), fs.realpathSync(directory), id);
			const timeout = new Promise((_, reject) => {
				timer = setTimeout(() => reject(new Error('Timed out after 30 seconds')), 30000);
			});
			progress('activation');
			await Promise.race([extension.activate(), timeout]);
			assert.ok(extension.isActive, id + ' did not activate');
			progress('command ' + command);
			const commands = await Promise.race([vscode.commands.getCommands(true), timeout]);
			assert.ok(commands.includes(command), command + ' is unavailable');
			observed[id] = version;
		} catch (error) {
			const message = id + ' (' + stage + '): ' + String(error);
			console.error(message);
			failures.push(message);
			observed[id] = { stage, error: String(error) };
		} finally {
			clearTimeout(timer);
			write();
		}
	}
	assert.equal(failures.length, 0, failures.join('\n'));
};
