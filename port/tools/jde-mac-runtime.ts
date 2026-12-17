// Build only the runtime dependencies and built-in extensions of JDE, without
// a previous app or an Electron build. The Code OSS checkout stays read-only.
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { basename, join, relative, resolve } from 'node:path';
import { guessPackages, hostPackages, installNodeGyp, macRuntimeKey } from './app-files.ts';
import { shippedBuiltins } from './shipped-files.ts';
import { vscodeSrc } from './vscode-src.ts';

if (process.platform !== 'darwin' || process.arch !== 'arm64') throw new Error('Run the compact runtime build on an Apple Silicon Mac.');
const runtime = resolve(process.env.JDE_MAC_RUNTIME ?? join(process.env.CARGO_TARGET_DIR ?? 'native/target', 'jde-mac-runtime'));
const read = (file: string) => readFileSync(join(vscodeSrc, file), 'utf8');
const pkg = JSON.parse(read('package.json'));
if (pkg.version !== '1.150.0' || pkg.packageManager !== 'pnpm@12.16.0') throw new Error('Expected the Code OSS 1.150.0 source tree');
mkdirSync(runtime, { recursive: true });
const marker = join(runtime, '.jde-runtime');
const key = macRuntimeKey();
const previous = existsSync(marker) ? readFileSync(marker, 'utf8').trim() : '';
if (previous === key) process.exit(0);
if (readdirSync(runtime).length && !/^(?:building|jde-arm64-[a-f0-9]{64})$/.test(previous)) {
	throw new Error('Choose an empty JDE_MAC_RUNTIME directory');
}
writeFileSync(marker, 'building\n');

// Keep the resolution graph, checksums and overrides from the pinned tree.
// The root importer needs the host packages only, not Electron or the build of VS Code.
const lock = read('pnpm-lock.yaml');
const start = lock.indexOf('\n  .:\n', lock.indexOf('\n---\n'));
const end = lock.indexOf('\n  extensions:\n', start);
if (start < 0 || end < 0) throw new Error('Unexpected lockfile format');
const [, workspace] = Bun.YAML.parse(lock);
const dependencies: Record<string, string> = {};
const pinned: Record<string, unknown> = {};
for (const name of [...hostPackages, ...guessPackages, '@vscode/tree-sitter-wasm', '@vscode/fs-copyfile']) {
	dependencies[name] = pkg.dependencies[name];
	pinned[name] = workspace.importers['.'].dependencies[name];
	if (!dependencies[name] || !pinned[name]) throw new Error('Missing locked dependency ' + name);
}
writeFileSync(join(runtime, 'package.json'), JSON.stringify({ private: true, packageManager: pkg.packageManager, dependencies }));
writeFileSync(join(runtime, 'pnpm-lock.yaml'), lock.slice(0, start) + '\n  .: ' + JSON.stringify({ dependencies: pinned }) + '\n' + lock.slice(end));
for (const file of ['pnpm-workspace.yaml', '.pnpmfile.mjs', 'build/npm', 'build/lib/buildEvents.ts']) {
	cpSync(join(vscodeSrc, file), join(runtime, file), { recursive: true, filter: path => basename(path) !== 'node_modules' });
}
const extensions = join(runtime, 'extensions');
const shipped = new Set(shippedBuiltins(join(vscodeSrc, 'extensions')).map(name => basename(name)));
const source = join(vscodeSrc, 'extensions');
for (const name of shipped) rmSync(join(extensions, name), { recursive: true, force: true });
cpSync(source, extensions, { recursive: true, filter(path) {
	const [first] = relative(source, path).split('/');
	return !['node_modules', 'out', 'dist', '.git'].includes(basename(path)) &&
		(!first || shipped.has(first) || first === 'types' || first.includes('.'));
} });
await Bun.$`NODE_OPTIONS=--experimental-strip-types npx --yes ${pkg.packageManager} install --frozen-lockfile --ignore-scripts`.cwd(runtime);

// Only these native dependencies need a local compiler. node-pty already
// carries prebuilds, and pnpm will install esbuild's matching optional binary.
const gyp = await installNodeGyp();
for (const name of ['@vscode/fs-copyfile', '@vscode/spdlog', 'kerberos']) {
	// Default runtime loading in kerberos 2.1.1 looks for Linux .so files on macOS.
	const env = name === 'kerberos' ? { ...process.env, GYP_DEFINES: 'kerberos_use_rtld=false' } : process.env;
	await Bun.$`${gyp} rebuild --arch=arm64`.env(env).cwd(join(runtime, 'node_modules', name));
}

// Code OSS build/gulpfile.extensions.ts and build/lib/extensions.ts define the
// TypeScript projects and media builds. Keep the unbundled out/ layout used by JDE.
const tsc = join(extensions, 'node_modules/typescript/bin/tsc');
const projects = read('build/gulpfile.extensions.ts').matchAll(/'extensions\/([^']+?)\/tsconfig\.json'/g);
for (const [, project] of projects) {
	if (!shipped.has(project.split('/')[0])) continue;
	const dir = join(extensions, project);
	await Bun.$`node ${tsc} --project tsconfig.json --noCheck --ignoreDeprecations 6.0`.cwd(dir);
	const src = join(dir, 'src');
	if (existsSync(src)) cpSync(src, join(dir, 'out'), { recursive: true, filter: path => !/\.[cm]?tsx?$/.test(path) });
}
const media = read('build/lib/extensions.ts').matchAll(/\{ script: '([^']+\.mts)', tsconfig:/g);
for (const [, script] of media) {
	if (!shipped.has(script.split('/')[0])) continue;
	await Bun.$`node --experimental-strip-types ${join(extensions, script)}`.cwd(runtime);
}
for (const name of shipped) {
	const dir = join(extensions, name);
	const { main } = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
	if (main && !existsSync(join(dir, main)) && !existsSync(join(dir, main + '.js'))) throw new Error('Missing built-in entry point ' + name + '/' + main);
}
writeFileSync(marker, key + '\n');
console.log('Prepared JDE runtime in ' + runtime);
