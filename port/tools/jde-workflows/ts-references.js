// Check the packaged server against its ordinary, metadata-rich protocol response.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const extensions = path.resolve(process.argv[2]);
const ts = require(path.join(extensions, 'node_modules/typescript/lib/typescript.js'));
const dir = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), 'jde-refs-'));
// The fixture is changed through the protocol. Avoid leaving disk watchers on the removed folder.
const noWatch = () => ({ close() {} });
const session = new ts.server.Session({
	host: { ...ts.sys, watchFile: noWatch, watchDirectory: noWatch, write() {} },
	cancellationToken: ts.server.nullCancellationToken,
	useSingleInferredProject: false, useInferredProjectPerProjectRoot: false,
	byteLength: Buffer.byteLength, hrtime: process.hrtime, canUseEvents: false,
	logger: { hasLevel: () => false, loggingEnabled: () => false, info() {}, msg() {}, perftrc() {}, close() {}, startGroup() {}, endGroup() {} },
});
let seq = 0;
const request = (command, args) => session.executeCommand({ seq: ++seq, type: 'request', command, arguments: args }).response;
const library = path.join(dir, 'lib.ts');
const file = path.join(dir, 'main.ts');
const other = path.join(dir, 'other.ts');
const position = { file, line: 2, offset: 2 };
function check(count, otherHits = []) {
	const full = request('references', position);
	assert.equal(full.symbolName, 'twice');
	const locations = request('references', { ...position, jdeLocationsOnly: true });
	assert.equal(locations.symbolName, '');
	assert.deepEqual(locations.refs, full.refs);
	assert.equal(locations.refs.length, count);
	assert.ok(locations.refs.some(r => r.file === library));
	assert.ok(locations.refs.some(r => r.file === file));
	assert.deepEqual(locations.refs.filter(r => r.file === other).map(r =>
		[r.start.line, r.start.offset, r.end.offset]), otherHits);
	assert.deepEqual(request('references', position), full);
}
try {
	fs.writeFileSync(path.join(dir, 'tsconfig.json'), '{"compilerOptions":{"strict":true,"noLib":true}}');
	fs.writeFileSync(library, 'export function twice(n: number) { return n * 2; }\n');
	fs.writeFileSync(file, 'import { twice } from "./lib";\ntwice(1);\n');
	fs.writeFileSync(other, 'export {};\n');
	request('open', { file });
	request('open', { file: other });
	check(3);
	request('change', { file, line: 3, offset: 1, endLine: 3, endOffset: 1, insertString: '/*😀*/ twice(2);\n' });
	check(4);
	const changeImport = (endLine, insertString) => request('change', {
		file: other, line: 1, offset: 1, endLine, endOffset: 1, insertString,
	});
	changeImport(1, 'import { twice as double } from "./lib";\ndouble(3);\n');
	// Both names in the aliased import are references, followed by its use.
	check(7, [[1, 10, 15], [1, 19, 25], [2, 1, 7]]);
	changeImport(3, '');
	check(4);
	console.log('TypeScript references match after Unicode edits and after adding and removing an import in another file.');
} finally {
	fs.rmSync(dir, { recursive: true, force: true });
}
