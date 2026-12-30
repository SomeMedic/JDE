/* Pure bounded data helpers. SQL is assembled and executed only by Rust. */
(function (root) {
    'use strict';
    const engines = [
        { id: 'postgres', name: 'PostgreSQL', port: 5432 },
        { id: 'mysql', name: 'MySQL', port: 3306 },
        { id: 'mariadb', name: 'MariaDB', port: 3306 },
        { id: 'sqlite', name: 'SQLite', port: 0 },
        { id: 'sqlserver', name: 'SQL Server', port: 1433 },
        { id: 'oracle', name: 'Oracle', port: 1521 },
    ];
    const engine = id => engines.find(item => item.id === id) || engines[0];
    const array = value => Array.isArray(value) ? value : [];
    const object = value => value && typeof value === 'object' && !Array.isArray(value) ? value : {};
    const string = value => typeof value === 'string' ? value : '';
    const clamp = (value, min, max) => Math.min(max, Math.max(min, Number(value) || min));
    // A published loopback port is a suggestion, never a saved connection or SSH grant.
    function containerDraft(data) {
        const {engine, host, port, name} = object(data);
        const databases = {postgres:'postgres', mysql:'information_schema', mariadb:'information_schema', sqlserver:'master', oracle:''};
        if (typeof engine !== 'string' || !Object.hasOwn(databases, engine) || host !== '127.0.0.1' ||
            !Number.isInteger(port) || port < 1 || port > 65535) return null;
        const title = /^[\w.-]{1,160}$/.test(string(name)) ? name : 'Buran · ' + port;
        return {engine, host, port, name:title, database:databases[engine], readOnly:true};
    }
    function displayLabel(product,id,entry) {
        // Only a bounded alias or a display-only checksum of the local ID.
        // Resolution always uses the full ID, never the label.
        let tag=0;
        for(const c of id) tag=(Math.imul(tag,31)+c.charCodeAt(0))>>>0;
        const suffix=tag.toString(36).padStart(7,'0').toUpperCase();
        const name=string(entry.name);
        const alias=name.replaceAll(' / ',' · ').replace(/ \(([\p{L}\p{N} _-]+)\)$/u,' · $1').trim();
        if(!/^[\p{L}\p{N} _·-]+$/u.test(alias)||/\p{Cc}/u.test(name)||
            /\b(?:select|update|delete|insert|password|token|secret)\b/i.test(alias)||
            [entry.host,entry.username,entry.password,entry.code].some(value=>value&&name.includes(value)))
            return product+' · '+suffix;
        const chars=Array.from(alias);
        return product+' · '+(chars.length<=54?alias:chars.slice(0,44).join('')+'… · '+suffix);
    }
    function connectionLink(c) {
        if (!/^[\w.-]{1,64}$/.test(string(c?.id))) return null;
        return {type:'connection', id:c.id, label:displayLabel(engine(c.engine).name,c.id,c)};
    }
    function connectionPrompt(connections, previous, failedId) {
        if (!connections.length) return {kind:'new'};
        const failed = connections.find(c => c.id === failedId);
        if (failed) return {kind:'failed', connection:failed};
        const connection = connections.find(c => c.id === previous?.id);
        return connection ? {kind:'disconnected', connection} : {kind:'choose'};
    }
    // Keep the wizard and public snapshots aligned with ConnectionConfig::validate.
    const limits = {id:64, name:160, host:255, username:255, database:4096, oracleClientPath:4096,
        password:8192, 'ssh.password':8192, 'ssh.host':255, 'ssh.username':255, 'ssh.hostKey':128,
        'ssh.privateKey':131072, 'tls.caPem':131072, 'tls.certificatePem':131072, 'tls.privateKeyPem':131072};
    const utf8 = new TextEncoder();
    function fieldLimit(path, value) {
        const max = limits[path];
        if (!max || typeof value !== 'string' || value.length * 3 <= max) return null;
        const bytes = utf8.encode(value).length;
        return bytes > max ? {max,bytes} : null;
    }
    function bounded(path, value) {
        const text = string(value);
        const max = limits[path];
        if (text.length * 3 <= max) return text;
        // encodeInto reports complete characters consumed in UTF-16 units.
        return text.slice(0, utf8.encodeInto(text,new Uint8Array(max)).read);
    }
    function config(source = {}) {
        source = object(source); const e = engine(source.engine), tls = object(source.tls), ssh = object(source.ssh);
        return { id: bounded('id',source.id), name: bounded('name',source.name), engine: e.id,
            host: bounded('host',source.host), port: clamp(source.port || e.port, 0, 65535), database: bounded('database',source.database), username: bounded('username',source.username),
            readOnly: source.readOnly !== false, timeoutSeconds: clamp(source.timeoutSeconds || 30, 1, 300), oracleClientPath: bounded('oracleClientPath',source.oracleClientPath),
            tls: { mode: source.engine === 'sqlite' ? 'disable' : tls.mode === 'disable' ? 'disable' : 'verify-full', caPem: bounded('tls.caPem',tls.caPem), certificatePem: bounded('tls.certificatePem',tls.certificatePem) },
            ssh: source.ssh ? { host: bounded('ssh.host',ssh.host), port: clamp(ssh.port || 22, 1, 65535), username: bounded('ssh.username',ssh.username), hostKey: bounded('ssh.hostKey',ssh.hostKey) } : null };
    }
    function persistent(source) {
        source = object(source); const drafts = {};
        for (const [id, value] of Object.entries(object(source.drafts)).slice(0, 64)) {
            if (/^[a-zA-Z0-9._-]{1,80}$/.test(id)) drafts[id] = string(value).slice(0, 131072);
        }
        return { version: 1, connections: array(source.connections).slice(0, 32).map(config), drafts };
    }
    function windowRange(length, scroll, height, stride = 32) {
        const start = Math.min(length, Math.max(0, Math.floor(scroll / stride) - 5));
        return { start, end: Math.min(length, Math.max(start, Math.ceil((scroll + height) / stride) + 5)), total: length * stride };
    }
    function cell(value) {
        if (value === null || value === undefined) return 'NULL';
        if (typeof value === 'object' && Object.hasOwn(value, 'json')) return JSON.stringify(value.json);
        if (typeof value === 'object' && typeof value.base64 === 'string') return value.base64;
        if (typeof value === 'object' && value.encoding === 'base64' && typeof value.data === 'string') return value.data;
        return typeof value === 'object' ? JSON.stringify(value) : String(value);
    }
    function parseCell(text, type, isNull) {
        if (isNull) return null;
        if (/^(JSON|JSONB)$/i.test(type)) {
            try { return {json: JSON.parse(text)}; } catch { throw new Error('invalidJson'); }
        }
        if (/^(BLOB|BYTEA|BINARY|VARBINARY|LONGVARBINARY|RAW)(\b|\()/i.test(type)) {
            const value = text.trim();
            if (value.length > 87384 || value.length / 4 * 3 - (value.endsWith('==') ? 2 : value.endsWith('=') ? 1 : 0) > 65536 || !/^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/.test(value)) throw new Error('invalid_base64');
            return {base64:value};
        }
        if (/^(BOOL|BOOLEAN)$/i.test(type)) {
            if (/^(true|1)$/i.test(text)) return true;
            if (/^(false|0)$/i.test(text)) return false;
            throw new Error('invalid_boolean');
        }
        if (/^(SMALLINT|INT|INTEGER|INT2|INT4|TINYINT|MEDIUMINT)$/i.test(type)) {
            const value = Number(text);
            if (!text.trim() || !Number.isSafeInteger(value)) throw new Error('invalid_integer');
            return value;
        }
        // Keep decimal, bigint and date values exact; Rust binds against real column types.
        return text;
    }
    function csv(result) {
        const escaped = value => { const text = value == null ? '' : cell(value); return /[",\r\n]/.test(text) ? '"' + text.replaceAll('"', '""') + '"' : text; };
        return [array(result.columns).map(c => escaped(c.name)), ...array(result.rows).map(row => array(row).map(escaped))].map(row => row.join(',')).join('\r\n');
    }
    function changes(rows, columns, updates, inserts = [], deletes = new Set()) {
        const record = row => Object.fromEntries(columns.map((c, i) => [c.name, row[i] ?? null]));
        const result = [];
        for (const [index, original] of rows.entries()) {
            if (deletes.has(index)) result.push({ kind: 'delete', original: record(original), values: {} });
            else if (updates.has(index)) {
                const values = updates.get(index), changed = {};
                for (const [key, value] of Object.entries(values)) if (JSON.stringify(value) !== JSON.stringify(record(original)[key])) changed[key] = value;
                if (Object.keys(changed).length) result.push({ kind: 'update', original: record(original), values: changed });
            }
        }
        for (const values of inserts) result.push({ kind: 'insert', original: {}, values: { ...values } });
        return result;
    }
    function planNodes(plan, format = '') {
        let value = plan;
        if (typeof value === 'string') { try { value = JSON.parse(value); } catch { return []; } }
        if (value && Object.hasOwn(value,'json')) value=value.json;
        if (format==='sqlite' && array(value?.rows).length) {
            const columns=array(value.columns).map(c=>typeof c==='string'?c:c.name);
            const id=columns.indexOf('id'),parent=columns.indexOf('parent'),detail=columns.indexOf('detail');
            if(id<0 || parent<0 || detail<0)return[];
            const rows=value.rows.slice(0,1000), ids=new Map(rows.map((row,index)=>[row[id],index]));
            return rows.map((row,index)=>{
                const ancestor=ids.get(row[parent]);let depth=0,position=ancestor,seen=new Set([index]);
                while(position!=null && !seen.has(position) && depth<64){seen.add(position);depth++;position=ids.get(rows[position][parent]);}
                return{id:index,parent:ancestor==null||ancestor===index?-1:ancestor,depth,label:cell(row[detail]),raw:Object.fromEntries(columns.map((name,i)=>[name,row[i]]))};
            });
        }
        if (Array.isArray(value)) value = value[0];
        if (value?.query_block) {
            const nodes=[],labels={query_block:'Query Block',nested_loop:'Nested Loop',table:'Table',ordering_operation:'Sort',grouping_operation:'Group',duplicates_removal:'Distinct',union_result:'Union',materialized_from_subquery:'Materialize',read_sorted_file:'Sorted Read',filesort:'Sort','block-nl-join':'Block Nested Loop',buffer_result:'Buffer Result',attached_subqueries:'Subqueries',subqueries:'Subqueries',query_specifications:'Query Specifications'};
            const walk=(key,item,parent=-1,depth=0)=>{
                if(nodes.length>=1000||depth>64)return;
                if(Array.isArray(item)){for(const entry of item)for(const[k,v]of Object.entries(object(entry)))if(labels[k])walk(k,v,parent,depth);return;}
                item=object(item);if(!Object.keys(item).length)return;
                const id=nodes.length,cost=object(item.cost_info),time=item.r_total_time_ms;
                nodes.push({id,parent,depth,label:key==='table'?(item.access_type||'Table')+' '+(item.table_name||''):labels[key],relation:item.table_name,cost:cost.query_cost??cost.prefix_cost,rows:item.rows_produced_per_join??item.rows_examined_per_scan,actualRows:item.r_rows,actualTime:time,loops:item.r_loops,raw:item});
                for(const[k,v]of Object.entries(item))if(labels[k])walk(k,v,id,depth+1);
            };walk('query_block',value.query_block);return nodes;
        }
        const base = object(value).Plan || value;
        const nodes = [], walk = (node, parent = -1, depth = 0) => {
            node = object(node); const label=node['Node Type']||node.node_type||node.operation;if (!label || nodes.length >= 1000 || depth > 64) return;
            const id = nodes.length; nodes.push({ id, parent, depth, label, relation: node['Relation Name'], cost: node['Total Cost'], rows: node['Plan Rows'], actualRows: node['Actual Rows'], actualTime: node['Actual Total Time'], loops: node['Actual Loops'], raw: node });
            for (const child of array(node.Plans || node.children)) walk(child, id, depth + 1);
        }; walk(base); return nodes;
    }
    const api = { engines, engine, array, object, string, clamp, config, persistent, containerDraft, connectionLink, connectionPrompt, fieldLimit, windowRange, cell, parseCell, csv, changes, planNodes };
    if (typeof module !== 'undefined') module.exports = api;
    root.StrataModel = api;
})(typeof globalThis !== 'undefined' ? globalThis : this);
