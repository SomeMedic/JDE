// Common synchronous Chai-style checks for JSON values. Unsupported matchers fail loudly.
function display(value) {
    if (typeof value === "string") return value;
    try { return JSON.stringify(value) ?? String(value); }
    catch { return String(value); }
}

function same(left, right) {
    if (Object.is(left, right)) return true;
    if (!left || !right || typeof left !== "object" || typeof right !== "object") return false;
    if (Array.isArray(left) !== Array.isArray(right)) return false;
    if (left instanceof Date || right instanceof Date) {
        return left instanceof Date && right instanceof Date && +left === +right;
    }
    if (left instanceof RegExp || right instanceof RegExp) {
        return left instanceof RegExp && right instanceof RegExp && String(left) === String(right);
    }
    if (left instanceof Map || right instanceof Map || left instanceof Set || right instanceof Set) {
        if (left.constructor !== right.constructor || left.size !== right.size) return false;
        const remaining = Array.from(right);
        for (const value of left) {
            const index = remaining.findIndex(entry => same(entry,value));
            if (index < 0) return false;
            remaining.splice(index,1);
        }
        return true;
    }
    const keys = Object.keys(left);
    return keys.length === Object.keys(right).length &&
        keys.every(k => Object.hasOwn(right, k) && same(left[k], right[k]));
}

function lookup(value, path) {
    const keys = String(path).replace(/\[(\d+)\]/g, ".$1").replace(/^\./,"").split(".");
    for (const key of keys) {
        if (value == null || !Object.hasOwn(value, key)) return { found: false };
        value = value[key];
    }
    return { found: true, value };
}

function expect(subject, label) {
    let negate = false, deep = false, nested = false, contains = false, useLength = false, any = false;
    let ordered = false, own = false;
    const matches = (x, y) => deep ? same(x, y) : x === y;
    const collection = () => subject instanceof Map || subject instanceof Set;
    const length = () => collection() ? subject.size : subject.length;
    const amount = () => useLength ? length() : subject;
    const itemAt = key => {
        if (nested && own) throw new Error("Cannot combine nested and own");
        if (nested) return lookup(subject,key);
        return {found:subject != null && (own ? Object.hasOwn(subject,key) : key in Object(subject)), value:subject?.[key]};
    };
    const check = (condition, message) => {
        if (!!condition === negate) {
            throw new Error((label ? label + ": " : "") + "expected " + display(subject).slice(0, 256)
                + (negate ? " not " : " ") + message.slice(0, 256));
        }
        negate = deep = nested = contains = useLength = any = ordered = own = false;
        return chain;
    };
    const methods = {
        equal: expected => check(matches(subject, expected), "to equal " + display(expected)),
        eql: expected => check(same(subject, expected), "to deeply equal " + display(expected)),
        a: type => {
            const actual = Object.prototype.toString.call(subject).slice(8, -1).toLowerCase();
            return check(actual === type.toLowerCase(), "to be a " + type);
        },
        above: n => check(amount() > n, "to be above " + n),
        below: n => check(amount() < n, "to be below " + n),
        least: n => check(amount() >= n, "to be at least " + n),
        most: n => check(amount() <= n, "to be at most " + n),
        within: (a, b) => check(amount() >= a && amount() <= b, "to be within " + a + ".." + b),
        closeTo: (n, delta) => check(Math.abs(subject - n) <= delta, "to be close to " + n),
        lengthOf: expected => check(length() === expected, "to have length " + expected),
        instanceOf: ctor => check(subject instanceof ctor, "to be an instance of " + ctor.name),
        respondTo: method => check(typeof (typeof subject === "function" ? subject.prototype : subject)?.[method] === "function", "to respond to " + method),
        jsonSchema: (schema,options) => {
            const error = schemaError(schema, subject && subject === pm.response ? subject.json() : subject, options);
            return check(!error, "to match JSON Schema" + (error ? " at " + error : ""));
        },
        header: (key, ...expected) => {
            if (subject !== pm.request && (!subject || subject !== pm.response)) throw new Error("Expected a request or response");
            return check(subject.headers.has(key) && (!expected.length || subject.headers.get(key) === expected[0]), "to have header " + key);
        },
        match: regex => check(regex.test(subject), "to match " + regex),
        satisfy: condition => check(condition(subject), "to satisfy the predicate"),
        oneOf: values => check(values.some(v => contains ? subject.includes(v) : matches(subject, v)), "to be one of " + display(values)),
        ownProperty: (...args) => { own = true; return methods.property(...args); },
        property: (key, ...expected) => {
            const item = itemAt(key);
            check(item.found && (!expected.length || matches(item.value, expected[0])), "to have property " + key);
            subject = item.value;
            return chain;
        },
        include: expected => {
            let yes;
            if (typeof subject === "string") yes = subject.includes(expected);
            else if (Array.isArray(subject)) yes = subject.some(v => matches(v, expected));
            else if (collection()) yes = Array.from(subject.values()).some(v => matches(v, expected));
            else yes = Object.keys(expected).every(k => {
                const item = itemAt(k);
                return item.found && matches(item.value, expected[k]);
            });
            return check(yes, "to include " + display(expected));
        },
        keys: (...keys) => {
            if (keys.length === 1 && Array.isArray(keys[0])) keys = keys[0];
            else if (keys.length === 1 && keys[0] && typeof keys[0] === "object") keys = Object.keys(keys[0]);
            if (!keys.length) throw new Error("Expected at least one key");
            const available = collection() ? Array.from(subject.keys()) : Object.keys(subject);
            const has = key => available.some(k => matches(k, collection() ? key : String(key)));
            if (any) return check(keys.some(has), "to have any key in " + display(keys));
            const valid = (contains || keys.length === available.length) && keys.every(has);
            return check(valid, "to have keys " + display(keys));
        },
        members: expected => {
            if (!Array.isArray(subject) || !Array.isArray(expected)) throw new Error("Expected arrays");
            if (ordered) return check((contains ? subject.length >= expected.length : subject.length === expected.length) &&
                expected.every((v,i) => matches(subject[i],v)), "to have ordered members " + display(expected));
            const remaining = subject.slice();
            const yes = expected.every(v => {
                const index = remaining.findIndex(item => matches(item, v));
                if (index < 0) return false;
                if (!contains) remaining.splice(index, 1);
                return true;
            });
            return check(yes && (contains || !remaining.length), "to have members " + display(expected));
        },
        throw: (expected, message) => {
            if (typeof subject !== "function") throw new Error("Expected a function");
            try { subject(); }
            catch (e) {
                const isType = typeof expected === "function" || expected instanceof Error;
                const wanted = isType ? message : expected;
                const text = String(e?.message ?? e);
                const ok = (!isType || (typeof expected === "function" ? e instanceof expected : e === expected)) &&
                    (wanted === undefined || (wanted instanceof RegExp ? wanted.test(text) : text.includes(wanted)));
                check(ok, "to throw the expected error");
                subject = e;
                return chain;
            }
            return check(false, "to throw");
        }
    };
    const aliases = { an:"a", equals:"equal", eq:"equal", eqls:"eql", gt:"above", greaterThan:"above",
        lt:"below", lessThan:"below", gte:"least", lte:"most", contain:"include", includes:"include",
        contains:"include", key:"keys", length:"lengthOf", matches:"match", string:"include", throws:"throw",
        greaterThanOrEqual:"least", lessThanOrEqual:"most", approximately:"closeTo", instanceof:"instanceOf",
        respondToMethod:"respondTo", respondsTo:"respondTo", haveOwnProperty:"ownProperty", Throw:"throw" };
    const chain = new Proxy(function () {}, {
        get(_, key) {
            if (key === "then") return undefined;
            if (["to","be","been","is","that","which","and","has","have","with","at","of","same","but","does","still","also"].includes(key)) return chain;
            if (key === "not") { negate = !negate; return chain; }
            if (key === "deep") { deep = true; return chain; }
            if (key === "nested") { nested = true; return chain; }
            if (key === "own") { own = true; return chain; }
            if (key === "ordered") { ordered = true; return chain; }
            if (key === "any" || key === "all") { any = key === "any"; return chain; }
            if (key === "ok") return check(subject, "to be truthy");
            if (key === "exist" || key === "exists") return check(subject != null, "to exist");
            if (key === "empty") {
                if (collection() || typeof subject === "string" || Array.isArray(subject)) return check(!length(), "to be empty");
                if (!subject || typeof subject !== "object") throw new Error("Expected an object, collection or string");
                return check(!Object.keys(subject).length, "to be empty");
            }
            if (key === "finite") return check(Number.isFinite(subject), "to be finite");
            if (key === "sealed") return check(Object.isSealed(subject), "to be sealed");
            if (key === "frozen") return check(Object.isFrozen(subject), "to be frozen");
            if (key === "extensible") return check(Object.isExtensible(subject), "to be extensible");
            if (key === "true") return check(subject === true, "to be true");
            if (key === "false") return check(subject === false, "to be false");
            if (key === "null") return check(subject === null, "to be null");
            if (key === "undefined") return check(subject === undefined, "to be undefined");
            if (key === "NaN") return check(Number.isNaN(subject), "to be NaN");
            const name = Object.hasOwn(aliases, key) ? aliases[key] : key;
            if (subject && subject === pm.response && !Object.hasOwn(methods,name)) {
                return (negate ? subject.to.not : subject.to)[key];
            }
            if (!Object.hasOwn(methods, name)) throw new Error("Unsupported assertion " + String(key));
            if (name === "include" || name === "lengthOf") {
                return new Proxy(methods[name], {
                    get(_, member) {
                        if (name === "include") contains = true;
                        else useLength = true;
                        return chain[member];
                    }
                });
            }
            return methods[name];
        }
    });
    return chain;
}
expect.fail = message => { throw new Error(message || "Assertion failed"); };
