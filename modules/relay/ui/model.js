/* Pure review helpers shared by the isolated Apollo view and the Node checks. */
(function (root) {
    'use strict';
    const array = value => Array.isArray(value) ? value : [];
    const string = value => typeof value === 'string' ? value : '';
    function windowRange(length, scroll, height, rowHeight, overscan = 8) {
        const start = Math.max(0, Math.floor(Math.max(0, scroll) / rowHeight) - overscan);
        const end = Math.min(length, Math.ceil((Math.max(0, scroll) + Math.max(0, height)) / rowHeight) + overscan);
        return { start: Math.min(start, length), end: Math.max(Math.min(start, length), end), total: length * rowHeight };
    }
    function appendPageWindow(previous, batch, fetched, limit) {
        const combined = previous.concat(batch), dropped = Math.max(0, combined.length - limit);
        return { items: dropped ? combined.slice(dropped) : combined, fetched: fetched + batch.length, dropped };
    }
    function parsePatch(patch) {
        const lines = string(patch).split('\n');
        if (lines.at(-1) === '') lines.pop();
        const rows = [], hunks = [], header = [];
        let current, oldLine = 0, newLine = 0;
        for (const [source, line] of lines.entries()) {
            const match = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@(.*)$/.exec(line);
            if (match) {
                current = { index: hunks.length, header: line, oldStart: +match[1], oldCount: match[2] == null ? 1 : +match[2], newStart: +match[3], newCount: match[4] == null ? 1 : +match[4], suffix: match[5], lines: [] };
                oldLine = current.oldStart;
                newLine = current.newStart;
                hunks.push(current);
                rows.push({ kind: 'hunk', text: line, source, hunk: current.index });
                continue;
            }
            if (!current) { header.push(line); continue; }
            const kind = line.startsWith('+') ? 'add' : line.startsWith('-') ? 'remove' : line.startsWith('\\') ? 'meta' : 'context';
            const row = { kind, text: kind === 'meta' ? line : line.slice(1), source, hunk: current.index,
                oldLine: kind === 'add' || kind === 'meta' ? null : oldLine++, newLine: kind === 'remove' || kind === 'meta' ? null : newLine++ };
            rows.push(row);
            current.lines.push({ ...row, raw: line });
        }
        return { header, hunks, rows, additions: rows.filter(r => r.kind === 'add').length, deletions: rows.filter(r => r.kind === 'remove').length };
    }
    // Generate a reduced patch against the correct side. Unselected old-side
    // deletions become context; unselected new-side additions are omitted.
    // For an index reversal the roles swap, so partial unstaging cannot move
    // lines the user did not select. Headers remain Git's escaped originals.
    function selectedPatch(patch, sources, reverse = false) {
        const parsed = parsePatch(patch), chosen = new Set(sources);
        let header = parsed.header.slice();
        const changed = parsed.rows.filter(row => row.kind === 'add' || row.kind === 'remove');
        const partial = changed.some(row => !chosen.has(row.source));
        // A partial deletion still leaves a file in the index. Likewise,
        // partially undoing a new file must not carry a file-creation marker.
        // Derive the paired path from Git's own escaped header, without
        // decoding filenames or inventing a second escaping convention.
        if (partial && (!reverse && header.some(line => line.startsWith('deleted file mode ')))) {
            const old = header.find(line => line.startsWith('--- '));
            header = header.filter(line => !line.startsWith('deleted file mode ')).map(line => line === '+++ /dev/null' && old ? '+++ ' + old.slice(4).replace(/^("?)a\//, '$1b/') : line);
        }
        if (partial && reverse && header.some(line => line.startsWith('new file mode '))) {
            const next = header.find(line => line.startsWith('+++ '));
            header = header.filter(line => !line.startsWith('new file mode ')).map(line => line === '--- /dev/null' && next ? '--- ' + next.slice(4).replace(/^("?)b\//, '$1a/') : line);
        }
        const output = header.slice();
        let delta = 0, changes = 0;
        for (const hunk of parsed.hunks) {
            let oldCount = 0, newCount = 0, hunkChanges = 0, previousIncluded = false;
            const body = [];
            for (const line of hunk.lines) {
                if (line.kind === 'meta') { if (previousIncluded) body.push(line.raw); continue; }
                const add = line.kind === (reverse ? 'remove' : 'add');
                const remove = line.kind === (reverse ? 'add' : 'remove');
                const selected = chosen.has(line.source);
                previousIncluded = true;
                if (add && !selected) { previousIncluded = false; continue; }
                if (remove && !selected) { body.push(' ' + line.text); oldCount++; newCount++; continue; }
                if (add) { body.push('+' + line.text); newCount++; hunkChanges++; }
                else if (remove) { body.push('-' + line.text); oldCount++; hunkChanges++; }
                else { body.push(' ' + line.text); oldCount++; newCount++; }
            }
            if (!hunkChanges) continue;
            const baseStart = reverse ? hunk.newStart : hunk.oldStart;
            // Empty ranges point immediately before the insertion.
            const oldStart = oldCount ? Math.max(1, baseStart) : baseStart;
            const newStart = newCount ? Math.max(1, baseStart + delta) : Math.max(0, baseStart + delta);
            output.push(`@@ -${oldStart},${oldCount} +${newStart},${newCount} @@${hunk.suffix}`, ...body);
            changes += hunkChanges;
            delta += newCount - oldCount;
        }
        if (!changes) return '';
        if (reverse) {
            // The caller uses git apply --cached --reverse, so invert the
            // generated reversal into a forward-looking reduced patch.
            const headerLength = header.length;
            for (let i = headerLength; i < output.length; i++) {
                const match = /^@@ -(\d+),(\d+) \+(\d+),(\d+) @@(.*)$/.exec(output[i]);
                if (match) output[i] = `@@ -${match[3]},${match[4]} +${match[1]},${match[2]} @@${match[5]}`;
                else if (output[i].startsWith('+')) output[i] = '-' + output[i].slice(1);
                else if (output[i].startsWith('-')) output[i] = '+' + output[i].slice(1);
            }
        }
        return output.join('\n') + '\n';
    }
    function normalizeFile(file) {
        const path = string(file.path), index = string(file.indexStatus || file.index_status || file.index || file.x), worktree = string(file.worktreeStatus || file.worktree_status || file.worktree || file.y);
        return { ...file, path, oldPath: string(file.oldPath || file.old_path), indexStatus: index, worktreeStatus: worktree,
            staged: file.staged === true || (!!index && index !== ' ' && index !== '?' && index !== '!'),
            conflict: !!file.conflict || ['DD', 'AU', 'UD', 'UA', 'DU', 'AA', 'UU'].includes(index + worktree) };
    }
    function normalizeState(state) {
        const repository = state.repository || state.repo || null;
        return { ...state, repositories: array(state.repositories || state.repos), repository: typeof repository === 'string' ? { path: repository, name: repository.split('/').pop() } : repository,
            files: array(state.files || state.changes).map(normalizeFile), branches: array(state.branches), remotes: array(state.remotes) };
    }
    function filterFiles(files, query) { const term = string(query).toLocaleLowerCase(); return term ? files.filter(file => file.path.toLocaleLowerCase().includes(term)) : files; }
    function commitMessage(summary, description, coauthors) {
        const title = string(summary).trim();
        if (!title) throw new Error('empty_summary');
        const others = string(coauthors).split('\n').map(s => s.trim()).filter(Boolean);
        if (others.some(s => !/^[^<>\r\n]+ <[^<>\s]+@[^<>\s]+>$/.test(s))) throw new Error('invalid_coauthor');
        return [title, string(description).trim(), others.map(s => `Co-authored-by: ${s}`).join('\n')].filter(Boolean).join('\n\n');
    }
    function displayError(error) {
        const source = typeof error === 'object' && error ? string(error.message || error.code) : string(error);
        return source.replace(/(https?:\/\/)[^\s/@]+:[^\s/@]+@/gi, '$1[redacted]@').replace(/\b(?:github_pat_[A-Za-z0-9_]+|gh[pousr]_[A-Za-z0-9]+)\b/g, '[redacted]').slice(0, 12000);
    }
    // Match Mission's persisted branch rules even when the user edits a proposal.
    function validMissionBranch(name) {
        return typeof name === 'string' && name.length > 0 && name.length <= 255 && new TextEncoder().encode(name).length <= 255
            && name !== 'HEAD' && name !== '@' && !name.startsWith('-') && !name.endsWith('.')
            && !name.includes('..') && !name.includes('@{') && !/[\p{Cc}\s~^:?*\[\\]/u.test(name)
            && name.split('/').every(part => part && !part.startsWith('.') && !part.endsWith('.lock'));
    }
    const api = { array, string, windowRange, appendPageWindow, parsePatch, selectedPatch, normalizeFile, normalizeState, filterFiles, commitMessage, displayError, validMissionBranch };
    if (typeof module !== 'undefined' && module.exports) module.exports = api;
    else root.RelayModel = api;
})(typeof globalThis === 'undefined' ? this : globalThis);
