// Reuse the application's transitive license collector for separately distributed modules.
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { crateNotices } from './app-files.ts';

const [workspace, crate, ...flags] = Bun.argv.slice(2);
if (!workspace || !crate || flags.some(flag => flag !== '--check')) {
	throw new Error('Usage: bun port/tools/module-notices.ts WORKSPACE CRATE [--check]');
}
const directory = resolve(workspace);
const output = resolve(directory, 'THIRD-PARTY-NOTICES.txt');
const artwork = crate === 'jde-strata'
	? ['NOTICE', 'LICENSE'].map(name => '\n' + readFileSync(resolve(directory, 'assets/engines', name), 'utf8')).join('')
	: '';
const text = ('Third-party notices for ' + crate + '\n' + await crateNotices(crate, 'aarch64-apple-darwin', directory) + artwork)
	.replace(/\r\n/g, '\n')
	.replace(/[ \t]+$/gm, '');
if (flags.includes('--check')) {
	if (readFileSync(output, 'utf8') !== text) throw new Error('Regenerate ' + output);
	console.log('Module third-party notices match the locked dependency graph.');
} else {
	writeFileSync(output, text);
	console.log('Wrote ' + output);
}
