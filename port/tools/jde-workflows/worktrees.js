// A real linked checkout enters an already running window. Both roots track the same
// relative file, so a repository or index selected by name alone fails these checks.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { extensions, Uri, workspace } = require('vscode');

const git = (folder, ...args) => execFileSync('git', ['-C', folder, ...args], { encoding: 'utf8', timeout: 5000 });
const filename = 'stage.txt';
const file = folder => path.join(folder, filename);

exports.run = async ({ base, root, check, until }) => {
	const linked = path.join(base, 'linked');
	const api = extensions.getExtension('vscode.git').exports.getAPI(1);
	const repository = folder => api.repositories.find(repo => repo.rootUri.fsPath === folder);
	await check('17 add a linked worktree without restarting the window', async () => {
		assert.equal(workspace.workspaceFile.fsPath, path.join(base, 'worktrees.code-workspace'));
		assert.deepEqual(workspace.workspaceFolders.map(folder => folder.uri.fsPath), [root]);
		assert.equal(git(root, 'rev-parse', '--path-format=absolute', '--git-common-dir'),
			git(linked, 'rev-parse', '--path-format=absolute', '--git-common-dir'));
		assert.notEqual(git(root, 'rev-parse', '--absolute-git-dir'), git(linked, 'rev-parse', '--absolute-git-dir'));
		assert.equal(workspace.updateWorkspaceFolders(1, 0, { uri: Uri.file(linked) }), true);
		await until(() => workspace.workspaceFolders[1]?.uri.fsPath === linked && repository(root) && repository(linked),
			'Git failed to discover both worktrees in the running host', 10000);
		assert.equal(api.getRepository(Uri.file(file(root)))?.rootUri.fsPath, root);
		assert.equal(api.getRepository(Uri.file(file(linked)))?.rootUri.fsPath, linked);
	}, 15000);

	await check('33 independent worktree changes and indexes agree with Git CLI', async () => {
		const main = repository(root);
		const other = repository(linked);
		assert.ok(main && other);
		const original = git(root, 'show', 'HEAD:' + filename);
		const verify = async (repo, index, disk) => {
			const folder = repo.rootUri.fsPath;
			const target = file(folder);
			await repo.status();
			assert.equal(git(folder, 'show', ':' + filename), index);
			assert.equal(fs.readFileSync(target, 'utf8'), disk);
			const changed = list => list.some(change => change.uri.fsPath === target);
			assert.equal(changed(repo.state.indexChanges), index !== original);
			assert.equal(changed(repo.state.workingTreeChanges), disk !== index);
			const flags = (index === original ? ' ' : 'M') + (disk === index ? ' ' : 'M');
			assert.equal(git(folder, 'status', '--porcelain', '--', filename), flags === '  ' ? '' : flags + ' ' + filename + '\n');
		};
		const a = 'main checkout\n', b = 'linked checkout\n';
		fs.writeFileSync(file(root), a);
		fs.writeFileSync(file(linked), b);
		await verify(main, original, a);
		await verify(other, original, b);
		await main.add([file(root)]);
		await verify(main, a, a);
		await verify(other, original, b);
		await other.add([file(linked)]);
		await verify(other, b, b);
		await main.restore([file(root)], { staged: true });
		await verify(main, original, a);
		await verify(other, b, b);
	}, 30000);
};
