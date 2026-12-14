// Verify a local extension panel with real WebKit messages and no external content.
const assert = require('node:assert/strict');
const { randomBytes } = require('node:crypto');
const v = require('vscode');

function content() {
	const nonce = randomBytes(16).toString('hex');
	return `<!doctype html><html><head>
		<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-${nonce}'">
		<title>JDE panel check</title></head><body>
		<label>Local filter <input id="filter" value="keep"></label>
		<output id="result"></output>
		<script>window.forbiddenScriptRan = true;</script>
		<script nonce="${nonce}">
			const api = acquireVsCodeApi();
			const field = document.getElementById('filter');
			field.focus();
			addEventListener('message', event => {
				document.getElementById('result').textContent = String(event.data);
				api.postMessage({ sequence: event.data, text: field.value, focus: document.activeElement === field });
			});
			api.postMessage({ ready: true, blocked: !window.forbiddenScriptRan });
		</script></body></html>`;
}

exports.run = async ({ check, until, open, wait }) => {
	await check('19 panel messages and focus', async () => {
		const editor = await open('extension.txt');
		const original = editor.document.getText();
		for (let cycle = 0; cycle < 2; cycle++) {
			const panel = v.window.createWebviewPanel('jde.localPanel', 'Local filter', v.ViewColumn.Beside,
				{ enableScripts: true, localResourceRoots: [], retainContextWhenHidden: true });
			const received = [];
			const events = panel.webview.onDidReceiveMessage(message => received.push(message));
			try {
				panel.webview.html = content();
				await until(() => received.length, 'panel never became ready', 6500);
				assert.deepEqual(received.shift(), { ready: true, blocked: true });
				for (let sequence = 0; sequence < 6; sequence++) {
					if (sequence === 2) await v.window.showTextDocument(editor.document, editor.viewColumn);
					if (sequence === 4) panel.reveal();
					await wait(70);
					assert.ok(await panel.webview.postMessage(sequence));
					await until(() => received.length, 'missing panel reply ' + sequence);
					const reply = received.shift();
					assert.equal(reply.sequence, sequence);
					assert.equal(reply.text, 'keep');
					if (sequence < 2) assert.equal(reply.focus, true);
				}
				assert.equal(editor.document.getText(), original);
				assert.equal(received.length, 0);
			} finally {
				events.dispose();
				panel.dispose();
			}
		}
		return 'two panels, 12 ordered updates';
	}, 24000);
};
