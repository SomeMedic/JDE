import { expect, test } from 'bun:test';
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative } from 'node:path';
import { pathToFileURL } from 'node:url';
import { copyHoisted, displayVersion, macBundleVersion, writeFeedEntries } from './app-files.ts';
import { documentTypes } from './jde-mac-documents.ts';

test('Git ignores only a missing config key and still warns on other failures', async () => {
	const root = mkdtempSync(join(tmpdir(), 'jde-git-config-'));
	try {
		const dir = join(root, 'extensions/git/out');
		mkdirSync(dir, { recursive: true });
		const target = join(dir, 'git.js');
		// Isolate the compiled config method from the vscode runtime. The package step applies
		// the same patch to the compiled built-in, never to the upstream checkout.
		const source = `export async function config(command, key) {
        const args = ['config', '--' + command, key], options = {};
        try {
            const result = await this.exec(args, options);
            return result.stdout.trim();
        }
        catch (err) {
            this.logger.warn(\`[Git][config] git config failed: \${err.message}\`);
            return '';
        }
    }
`;
		const patch = join(import.meta.dir, '../patches/extensions-git-config.patch');
		// Match the compiled file's hunk position. macOS patch can write a missing-line
		// diagnostic into the output when the fixture ends before the hunk starts.
		const start = Number(readFileSync(patch, 'utf8').match(/^@@ -(\d+)/m)?.[1]);
		const header = source.slice(0, source.indexOf('return result.stdout.trim();'));
		writeFileSync(target, '\n'.repeat(start - header.split('\n').length) + source);
		await Bun.$`patch -s -p1 -d ${root} -i ${patch}`.quiet();
		const { config } = await import(pathToFileURL(target).href);
		const warnings: string[] = [];
		const logger = { warn(message: string) { warnings.push(message); } };
		const missing = { exitCode: 1, stdout: '', stderr: '', message: 'Failed to execute git' };
		const run = (command: string, error: object) => config.call({ logger, async exec() { throw error; } }, command, 'core.virtualfilesystem');
		expect(await run('get', missing)).toBe('');
		expect(warnings).toHaveLength(0);
		const failures = [
			{ ...missing, stderr: 'bad config' },
			{ ...missing, exitCode: 128 },
			{ ...missing, stdout: 'partial' },
			{ ...missing, gitErrorCode: 'NotAGitRepository' },
			{ ...missing, error: new Error('spawn failed') },
			new Error('spawn failed'),
		];
		for (const error of failures) {
			await run('get', error);
		}
		await run('unset', missing);
		expect(warnings).toHaveLength(failures.length + 1);
		expect(await config.call({ logger, async exec() { return { stdout: 'main\n' }; } }, 'get', 'branch.current')).toBe('main');
	} finally {
		rmSync(root, { recursive: true, force: true });
	}
});

test('JDE betas keep their label outside the numeric Finder version and stay off the stable feed', async () => {
	const dir = mkdtempSync(join(tmpdir(), 'jde-beta-feed-'));
	try {
		const product = {
			commit: 'fixture', date: '2026-01-01T00:00:00Z', quality: 'stable', release: 2,
			version: '1.150.0', jdeVersion: '0.1.0-beta.1', updateUrl: 'https://example.invalid/releases',
		};
		expect(displayVersion(product)).toBe('0.1.0-beta.1');
		expect(macBundleVersion(product.jdeVersion)).toBe('0.1.0');
		expect(macBundleVersion('1.0.0')).toBe('1.0.0');
		expect(macBundleVersion('0.2.3242341')).toBe('0.2.3242341');
		for (const version of ['0.1.0-beta.', '0.1.0-beta.0', '0.1.0-foo', '0.1.0/../junk', '0.1', '0.1.0.6', '00.1.0', '0.01.0', '0.1.00']) {
			expect(() => macBundleVersion(version)).toThrow();
		}
		const archive = join(dir, 'JDE-0.1.0-beta.1-darwin-arm64.zip');
		writeFileSync(archive, 'fixture');
		await writeFeedEntries(archive, product, 'darwin', 'arm64');
		expect(existsSync(join(dir, 'darwin-arm64.json'))).toBe(false);
		const entry = JSON.parse(readFileSync(join(dir, 'darwin-arm64-prerelease.json'), 'utf8'));
		expect(entry).toMatchObject({ productVersion: '0.1.0-beta.1', release: 2, prerelease: true });
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});

test('JDE names the Mac archive and update by product version and does not publish manual builds', async () => {
	const dir = mkdtempSync(join(tmpdir(), 'jde-mac-feed-'));
	try {
		const product = {
			commit: 'fixture', date: '2026-01-01T00:00:00Z', quality: 'stable', release: 1,
			version: '1.150.0', jdeVersion: '0.1.0', updateUrl: '',
		};
		expect(displayVersion(product)).toBe('0.1.0');
		expect(displayVersion({ ...product, quality: 'insider' })).toBe('0.1.0-insider');
		expect(displayVersion({ version: '1.150.0', release: 1 })).toBe('1.150.0.1');
		const archive = join(dir, 'JDE-0.1.0-darwin-arm64.zip');
		const stable = join(dir, 'darwin-arm64.json');
		const preview = join(dir, 'darwin-arm64-prerelease.json');
		writeFileSync(archive, 'fixture');
		await writeFeedEntries(archive, product, 'darwin', 'arm64');
		expect(existsSync(stable) || existsSync(preview)).toBe(false);
		product.updateUrl = 'https://example.invalid/releases';
		await writeFeedEntries(archive, product, 'darwin', 'arm64');
		for (const file of [stable, preview]) {
			const entry = JSON.parse(readFileSync(file, 'utf8'));
			expect(entry).toMatchObject({ version: 'fixture', productVersion: '0.1.0', jdeVersion: '0.1.0', release: 1, prerelease: false });
			expect(entry.sha256hash).toBe(new Bun.CryptoHasher('sha256').update('fixture').digest('hex'));
		}
		await writeFeedEntries(archive, { ...product, quality: 'insider' }, 'darwin', 'arm64');
		expect(existsSync(stable)).toBe(false);
		expect(JSON.parse(readFileSync(preview, 'utf8')).prerelease).toBe(true);
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});

test('Finder associations include folders, workspaces and code files without taking ownership', () => {
	const types = documentTypes();
	expect(types.length).toBe(65);
	expect(types.every(type => type.LSHandlerRank === 'Alternate' && type.CFBundleTypeIconFile.endsWith('.icns'))).toBe(true);
	expect(types.some(type => type.LSItemContentTypes?.includes('public.folder'))).toBe(true);
	const extensions = types.flatMap(type => type.CFBundleTypeExtensions ?? []);
	for (const ext of ['code-workspace', 'rs', 'py', 'ts', 'jsx', 'swift']) expect(extensions).toContain(ext);
});

test('Finder uses Aurora documents, including a distinct folder and a neutral fallback', () => {
	const types = documentTypes();
	expect(types.every(type => /^JDE-[a-z0-9-]+\.icns$/.test(type.CFBundleTypeIconFile))).toBe(true);
	for (const [extension, icon] of Object.entries({
		rs: 'rust', go: 'go', py: 'python', ts: 'ts', js: 'javascript', dart: 'dart', swift: 'swift',
		'code-workspace': 'workspace', h: 'c-header', rb: 'ruby', pl: 'file',
	})) {
		expect(types.find(type => type.CFBundleTypeExtensions?.includes(extension))?.CFBundleTypeIconFile).toBe(`JDE-${icon}.icns`);
	}
	expect(types.find(type => type.LSItemContentTypes?.includes('public.folder'))?.CFBundleTypeIconFile).toBe('JDE-folder.icns');
});

// A pnpm store: each package in .pnpm/<name>@<version>/node_modules/<name>, its dependencies linked beside it.
function pnpmPackage(store: string, name: string, version: string, dependencies: Record<string, string>) {
	const dir = join(store, `${name}@${version}/node_modules/${name}`);
	mkdirSync(dir, { recursive: true });
	writeFileSync(join(dir, 'package.json'), JSON.stringify({ name, version, dependencies }));
	for (const [dependency, dependencyVersion] of Object.entries(dependencies)) {
		const at = join(store, `${name}@${version}/node_modules/${dependency}`);
		symlinkSync(relative(dirname(at), join(store, `${dependency}@${dependencyVersion}/node_modules/${dependency}`)), at);
	}
}

test('copyHoisted lays out real folders as npm hoists them, nesting a second version and ending cycles', () => {
	const tmp = mkdtempSync(join(tmpdir(), 'hoist-'));
	const store = join(tmp, 'source/node_modules/.pnpm');
	// a -> b -> c@2, b -> a (a cycle); the root also needs c@1.
	pnpmPackage(store, 'a', '1', { b: '1' });
	pnpmPackage(store, 'b', '1', { a: '1', c: '2' });
	pnpmPackage(store, 'c', '1', {});
	pnpmPackage(store, 'c', '2', {});
	for (const [name, version] of [['a', '1'], ['c', '1']]) {
		symlinkSync(relative(join(tmp, 'source/node_modules'), join(store, `${name}@${version}/node_modules/${name}`)), join(tmp, 'source/node_modules', name));
	}
	const root = join(tmp, 'out');
	const copied = copyHoisted(join(tmp, 'source'), ['c', 'a'], root);
	const version = (path: string) => JSON.parse(readFileSync(join(root, path, 'package.json'), 'utf8')).version;
	expect([...copied.keys()]).toEqual(['c', 'a']);
	expect([version('node_modules/a'), version('node_modules/b'), version('node_modules/c'), version('node_modules/b/node_modules/c')]).toEqual(['1', '1', '1', '2']);
	expect(existsSync(join(root, 'node_modules/b/node_modules/a'))).toBe(false);
	expect(lstatSync(join(root, 'node_modules/b')).isSymbolicLink()).toBe(false);
	rmSync(tmp, { recursive: true, force: true });
});
