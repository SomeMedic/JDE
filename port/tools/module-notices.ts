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
function extraNotices() {
	if (crate === 'jde-strata') {
		return ['NOTICE', 'LICENSE'].map(name => '\n' + readFileSync(resolve(directory, 'assets/engines', name), 'utf8')).join('');
	}
	if (crate === 'jde-pioneer' || crate === 'jde-buran') {
		// Buran embeds the same offline terminal assets that ship with Pioneer.
		const license = readFileSync(resolve(directory, '../pioneer/ui/vendor/LICENSE'), 'utf8');
		if (!license.trim()) throw new Error('Missing xterm.js license');
		return '\nxterm.js (@xterm/xterm)\n\n' + license;
	}
	return '';
}
const text = ('Third-party notices for ' + crate + '\n' + await crateNotices(crate, 'aarch64-apple-darwin', directory) + extraNotices())
	.replace(/\r\n/g, '\n')
	.replace(/[ \t]+$/gm, '');
if (flags.includes('--check')) {
	if (readFileSync(output, 'utf8') !== text) throw new Error('Regenerate ' + output);
	console.log('Module third-party notices match the locked dependency graph.');
} else {
	writeFileSync(output, text);
	console.log('Wrote ' + output);
}
