// The references provider consumes only refs. Asking for an extra hover on every
// query is expensive in large projects. Keep normal tsserver replies unchanged.
import { realpathSync } from 'node:fs';
import { join, sep } from 'node:path';

export async function prepareTypeScript(app: string) {
	const root = realpathSync(app);
	const extensions = join(root, 'extensions');
	const parts = [
		['typescript-language-features', 'out/languageFeatures/references.js', 'client'],
		['node_modules/typescript', 'lib/typescript.js', 'server'],
	];
	for (const [dir, file, name] of parts) {
		const folder = realpathSync(join(extensions, dir));
		const path = realpathSync(join(folder, file));
		if (!folder.startsWith(root + sep) || !path.startsWith(folder + sep)) {
			throw new Error('TypeScript patch target is outside the staged app');
		}
		// A signed JDE runtime reused for a local build may already have the patch.
		const patch = join(import.meta.dir, '..', 'patches', 'ts-locations-' + name + '.patch');
		const reverse = await Bun.$`patch -s -R -f -F 0 --dry-run -p1 -d ${folder} -i ${patch}`.quiet().nothrow();
		if (reverse.exitCode === 0) continue;
		await Bun.$`patch -s -f -F 0 -p1 -d ${folder} -i ${patch}`;
	}
}

if (import.meta.main) await prepareTypeScript(process.argv[2]);
