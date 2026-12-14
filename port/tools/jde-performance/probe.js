// Installed only in run.py's temporary profile. Time input through JDE's command
// dispatcher and the document-change event delivered back to the extension host.
const fs = require('node:fs');
const path = require('node:path');
const v = require('vscode');
const dir = path.resolve(__dirname, '../..');
const { file } = JSON.parse(fs.readFileSync(path.join(dir, 'plan.json'), 'utf8'));
const emit = row => fs.appendFileSync(path.join(dir, 'events.jsonl'), JSON.stringify(row) + '\n');
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
const now = () => performance.now();
const round = value => Math.round(value * 1000) / 1000;

async function change(doc, operation, expected) {
    if (v.window.activeTextEditor?.document !== doc) throw Error('The scratch editor lost focus');
    let listen, timeout;
    const event = new Promise((resolve, reject) => {
        timeout = setTimeout(() => reject(Error('No document change in 10 s')), 10000);
        listen = v.workspace.onDidChangeTextDocument(e => {
            if (e.document === doc && doc.getText() === expected) resolve(now());
        });
    });
    try {
        const start = now();
        const [end] = await Promise.all([event, operation()]);
        return end - start;
    } finally {
        clearTimeout(timeout);
        listen.dispose();
    }
}

async function sample(doc, phase) {
    const focused = v.window.state.focused;
    const times = [];
    for (let i = 0; i < 21; i++) {
        const execute = (...args) => v.commands.executeCommand(...args);
        const ms = await change(doc, () => execute('type', { text: 'Ю' }), 'Ю');
        await change(doc, () => execute('undo'), '');
        if (i) times.push(ms);
    }
    times.sort((a, b) => a - b);
    emit({ phase, focused, focusChanged: v.window.state.focused !== focused, n: times.length,
        medianMs: round((times[9] + times[10]) / 2), p95Ms: round(times[18]), maxMs: round(times[19]) });
}

async function traffic(doc) {
    await sample(doc, 'idle');
    const pending = new Map();
    const listener = v.window.onDidCloseTerminal(t => {
        if (pending.has(t)) pending.get(t)({ code: t.exitStatus?.code, end: now() });
    });
    const jobs = [];
    try {
        for (const code of [37, 38]) {
            // Shell built-ins only. Ctrl+C executes the trap in the PTY's foreground process.
            const script = "trap 'printf \"last line " + code + "\\n\"; exit " + code + "' INT; " +
                'i=0; while [ "$i" -lt 500000 ]; do printf "compile %07d  %0100d\\n" "$i" 0; i=$((i+1)); done; exit 99';
            const term = v.window.createTerminal({ name: 'Log ' + code, shellPath: '/bin/sh', shellArgs: ['-c', script], cwd: dir });
            const closed = new Promise(resolve => pending.set(term, resolve));
            jobs.push({ term, code, closed });
        }
        await Promise.all(jobs.map(job => job.term.processId));
        await wait(400);
        await sample(doc, 'two-logs');
        const start = now();
        for (const job of jobs) job.term.sendText('\x03', false);
        const results = await Promise.all(jobs.map(job => job.closed));
        results.forEach(({ code, end }, i) => {
            if (code !== jobs[i].code || end < start) throw Error('Unexpected terminal exit ' + code);
            emit({ phase: 'interrupt', code, elapsedMs: round(end - start) });
        });
        await wait(1000);
        await sample(doc, 'drained');
    } finally {
        listener.dispose();
        jobs.forEach(job => job.term.dispose());
    }
}

async function probe() {
    const doc = await v.workspace.openTextDocument(v.Uri.file(file));
    let reason;
    for (let attempt = 0; attempt < 3 && v.window.activeTextEditor?.document !== doc; attempt++) {
        try {
            await v.window.showTextDocument(doc, { preview: false });
        } catch (error) {
            reason = error.message;
        }
        await wait(500);
    }
    if (v.window.activeTextEditor?.document !== doc || doc.getText() !== '') {
        emit({phase: 'unexpected-editor', hasEditor: !!v.window.activeTextEditor,
            samePath: v.window.activeTextEditor?.document.uri.fsPath === file, length: doc.getText().length, reason});
        throw Error('Expected the empty scratch file');
    }
    emit({ phase: 'ready', workspace: !!v.workspace.workspaceFolders?.length });
    await traffic(doc);
    emit({ done: true });
}

exports.activate = () => {
    setTimeout(() => probe().catch(error => emit({ error: String(error.message || error) })), 1000);
};
