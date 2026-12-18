// A strict, local draft-07 subset. Invalid/unknown schemas throw before matching,
// including in a negation or an unused branch. Never load a remote reference.
function schemaError(root, data, options = {}) {
    const fail = name => { throw new Error("Invalid or unsupported JSON Schema " + name); };
    const types = {
        array: Array.isArray, object: v => v !== null && typeof v === "object" && !Array.isArray(v),
        string: v => typeof v === "string", boolean: v => typeof v === "boolean",
        null: v => v === null, number: Number.isFinite, integer: Number.isInteger
    };
    if (!types.object(options)) fail("options");
    for (const [key, value] of Object.entries(options)) {
        if (!["allErrors","verbose","nullable","format","strictKeywords"].includes(key) ||
            typeof value !== "boolean") fail("option " + key);
    }
    const date = value => {
        if (!/^\d{4}-\d\d-\d\d$/.test(value)) return false;
        const parsed = new Date(value + "T00:00:00Z");
        return Number.isFinite(+parsed) && parsed.toISOString().slice(0, 10) === value;
    };
    const formats = {
        date, "date-time": v => date(v.slice(0,10)) &&
            /^[Tt ](?:[01]\d|2[0-3]):[0-5]\d:[0-5]\d(?:\.\d+)?(?:Z|[+-](?:[01]\d|2[0-3]):[0-5]\d)$/i.test(v.slice(10)),
        email: v => /^[^\s@]+@[^\s@]+$/.test(v),
        uuid: v => /^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/i.test(v),
        hostname: v => v.length <= 253 && v.split(".").every(part =>
            /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/i.test(part)),
        ipv4: v => v.split(".").length === 4 && v.split(".").every(p => /^(0|[1-9]\d{0,2})$/.test(p) && +p <= 255),
        uri: v => /^[a-z][a-z0-9+.-]*:[^\s]+$/i.test(v),
        "uri-reference": v => !/\s/.test(v)
    };
    const stringList = v => Array.isArray(v) && v.every(types.string) && new Set(v).size === v.length;
    const pattern = value => {
        if (!types.string(value) || value.length > 1024) fail("pattern");
        try { return new RegExp(value, "u"); }
        catch { fail("pattern"); }
    };
    const reference = ref => {
        if (ref === "#") return root;
        if (!types.string(ref) || !ref.startsWith("#/")) fail("reference (local pointers only)");
        let value = root;
        for (const token of decodeURIComponent(ref.slice(2)).split("/")) {
            const key = token.replace(/~1/g,"/").replace(/~0/g,"~");
            if (value == null || !Object.hasOwn(value, key)) fail("reference");
            value = value[key];
        }
        return value;
    };
    let remaining = 24000;
    const visit = depth => {
        if (depth > 48 || --remaining < 0) fail("complexity limit");
    };
    const compiled = new Map();
    function prepare(s, depth) {
        visit(depth);
        if (typeof s === "boolean" || compiled.has(s)) return;
        if (!types.object(s)) fail("node");
        const meta = {patterns:[]};
        compiled.set(s, meta);
        const child = next => prepare(next, depth + 1);
        for (const [key,v] of Object.entries(s)) {
            switch (key) {
                case "$schema":
                    if (typeof v !== "string" || !/^https?:\/\/json-schema\.org\/draft-07\/schema#?$/.test(v)) fail("dialect");
                    break;
                case "$comment": case "title": case "description": case "default": case "examples":
                case "readOnly": case "writeOnly": case "const": case "$id": break;
                case "$ref": meta.ref = reference(v); child(meta.ref); break;
                case "type": {
                    meta.types = Array.isArray(v) ? v : [v];
                    if (!meta.types.length || !stringList(meta.types) || !meta.types.every(t => Object.hasOwn(types,t))) fail(key);
                    break;
                }
                case "enum": if (!Array.isArray(v) || !v.length) fail(key); break;
                case "minimum": case "maximum": case "exclusiveMinimum": case "exclusiveMaximum":
                    if (!Number.isFinite(v)) fail(key);
                    break;
                case "multipleOf": if (!Number.isFinite(v) || v <= 0) fail(key); break;
                case "minProperties": case "maxProperties": case "minLength": case "maxLength":
                case "minItems": case "maxItems":
                    if (!Number.isSafeInteger(v) || v < 0) fail(key);
                    break;
                case "required": if (!stringList(v)) fail(key); break;
                case "pattern": meta.pattern = pattern(v); break;
                case "format": if (options.format !== false && !Object.hasOwn(formats,v)) fail(key); break;
                case "nullable": case "uniqueItems": if (typeof v !== "boolean") fail(key); break;
                case "definitions": case "$defs": case "properties": case "patternProperties": case "dependencies":
                    if (!types.object(v)) fail(key);
                    for (const [name,n] of Object.entries(v)) {
                        if (key === "patternProperties") meta.patterns.push([pattern(name),n]);
                        if (key !== "dependencies" || !stringList(n)) child(n);
                    }
                    break;
                case "items":
                    if (Array.isArray(v)) v.forEach(child);
                    else child(v);
                    break;
                case "contains": case "additionalItems": case "additionalProperties": case "propertyNames":
                case "not": case "if": case "then": case "else": child(v); break;
                case "anyOf": case "oneOf": case "allOf":
                    if (!Array.isArray(v) || !v.length) fail(key);
                    v.forEach(child);
                    break;
                default: fail("keyword " + key);
            }
        }
    }
    prepare(root,0);
    function validate(s, v, path, depth) {
        visit(depth);
        const error = key => (path || "/") + " failed " + key;
        if (typeof s === "boolean") return s ? null : error("false schema");
        const m = compiled.get(s);
        const check = (child, data = v, location = path) => validate(child, data, location, depth + 1);
        if (Object.hasOwn(m,"ref")) return check(m.ref);
        if (m.types && !(s.nullable && v === null && options.nullable !== false) && !m.types.some(t => types[t](v))) return error("type");
        if (s.enum && !s.enum.some(item => same(item,v))) return error("enum");
        if (Object.hasOwn(s,"const") && !same(s.const,v)) return error("const");
        for (const branch of s.allOf ?? []) {
            const issue = check(branch);
            if (issue) return issue;
        }
        if (s.anyOf && !s.anyOf.some(branch => !check(branch))) return error("anyOf");
        if (s.oneOf && s.oneOf.filter(branch => !check(branch)).length !== 1) return error("oneOf");
        if (s.not !== undefined && !check(s.not)) return error("not");
        if (s.if !== undefined) {
            const branch = check(s.if) ? s.else : s.then;
            if (branch !== undefined) {
                const issue = check(branch);
                if (issue) return issue;
            }
        }
        if (types.string(v)) {
            if (s.minLength != null || s.maxLength != null) {
                let length = 0;
                for (const _ of v) length++;
                if (length < s.minLength || length > s.maxLength) return error("length");
            }
            if (m.pattern && !m.pattern.test(v)) return error("pattern");
            if (s.format && options.format !== false && !formats[s.format](v)) return error("format " + s.format);
        } else if (types.number(v)) {
            if (v < s.minimum || v > s.maximum || v <= s.exclusiveMinimum || v >= s.exclusiveMaximum) return error("range");
            if (s.multipleOf) {
                const n = v/s.multipleOf;
                if (!Number.isFinite(n) || Math.abs(n - Math.round(n)) > Number.EPSILON * Math.max(1,Math.abs(n))) return error("multipleOf");
            }
        } else if (Array.isArray(v)) {
            if (v.length < s.minItems || v.length > s.maxItems) return error("item count");
            if (s.contains !== undefined && !v.some((item,i) => !check(s.contains,item,path+"/"+i))) return error("contains");
            for (let i = 0; i < v.length; i++) {
                if (s.uniqueItems) for (let j = 0; j < i; j++) {
                    visit(depth);
                    if (same(v[j],v[i])) return error("uniqueItems");
                }
                const spec = Array.isArray(s.items) ? s.items[i] ?? s.additionalItems : s.items;
                if (spec !== undefined) {
                    const issue = check(spec,v[i],path+"/"+i);
                    if (issue) return issue;
                }
            }
        } else if (types.object(v)) {
            const keys = Object.keys(v);
            if (keys.length < s.minProperties || keys.length > s.maxProperties) return error("property count");
            for (const name of s.required ?? []) if (!Object.hasOwn(v,name)) return error("required " + name);
            for (const [name,dep] of Object.entries(s.dependencies ?? {})) {
                if (!Object.hasOwn(v,name)) continue;
                if (Array.isArray(dep)) {
                    if (dep.some(k => !Object.hasOwn(v,k))) return error("dependencies");
                } else {
                    const issue = check(dep);
                    if (issue) return issue;
                }
            }
            for (const name of keys) {
                const location = path + "/" + name.replace(/~/g,"~0").replace(/\//g,"~1");
                if (s.propertyNames !== undefined) {
                    const issue = check(s.propertyNames,name,location);
                    if (issue) return issue;
                }
                const specs = [];
                if (Object.hasOwn(s.properties ?? {}, name)) specs.push(s.properties[name]);
                for (const [regex,sub] of m.patterns) if (regex.test(name)) specs.push(sub);
                if (!specs.length && s.additionalProperties !== undefined) specs.push(s.additionalProperties);
                for (const sub of specs) {
                    const issue = check(sub,v[name],location);
                    if (issue) return issue;
                }
            }
        }
        return null;
    }
    return validate(root,data,"",0);
}
