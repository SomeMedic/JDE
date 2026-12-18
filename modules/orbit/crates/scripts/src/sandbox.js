// No external bindings. AsyncFunction keeps user code outside the adapter's lexical scope.
delete globalThis.Atomics;
delete globalThis.SharedArrayBuffer;
const input = JSON.parse(encoded);
const serialize = JSON.stringify;
const pre = input.phase === "prerequest";
const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor;
const tests = [], logs = [], pending = [];
let skipRequest = false;
let nextRequest;
let visualizer;

const console = Object.create(null);
for (const level of ["log", "warn", "info", "debug", "error"]) {
    console[level] = (...args) => {
        if (logs.length >= 100) throw new Error("Too many console entries");
        logs.push({level, body: args.map(display).join(" ").slice(0, 2048)});
    };
}

function test(name, fn) {
    if (tests.length >= 100) throw new Error("Too many tests");
    const result = {name: String(name).slice(0, 512), ok: true};
    tests.push(result);
    const fail = error => {
        result.ok = false;
        result.error = String(error?.message ?? error).slice(0, 1024);
    };
    try {
        if (fn.length) {
            pending.push(new Promise((resolve, reject) => {
                const done = error => error ? reject(error) : resolve();
                Promise.resolve(fn(done)).catch(reject);
            }).catch(fail));
        } else {
            const value = fn();
            if (value?.then) pending.push(Promise.resolve(value).catch(fail));
        }
    } catch (error) { fail(error); }
    return pm;
}
test.index = () => tests.length;
test.skip = name => {
    test(name, () => {});
    tests[tests.length - 1].skipped = true;
    return pm;
};

function dynamic(key) {
    if (!key.startsWith("$")) return undefined;
    const int = limit => Math.floor(Math.random() * limit);
    const pick = list => list[int(list.length)];
    const first = () => pick(["Alex","Sam","Noa","Luca","Emilia","Sasha","Maya","Kai"]);
    const last = () => pick(["Hall","Vega","Lopez","Snow","Bell","Chen","Martin","Ito"]);
    const user = () => (first() + "." + last() + int(1000)).toLowerCase();
    const word = () => pick(["lorem","ipsum","dolor","sit","amet","porta","nulla","neque","erat","mauris"]);
    const words = count => Array.from({length:count},word).join(" ");
    const hex = size => int(16 ** size).toString(16).padStart(size,"0");
    const domain = () => word() + int(10000) + ".example.test";
    switch (key) {
        case "$timestamp": return Math.floor(Date.now() / 1000);
        case "$isoTimestamp": return new Date().toISOString();
        case "$randomInt": return int(1001);
        case "$randomBoolean": return int(2) === 1;
        case "$randomAlphaNumeric": return pick("abcdefghijklmnopqrstuvwxyz0123456789");
        case "$randomHexColor": return "#" + hex(6);
        case "$randomColor": return pick(["red","orange","green","blue","teal","black","silver","purple"]);
        case "$randomAbbreviation": return pick(["API","CSV","JSON","TCP","SQL","IP","TLS","MAC"]);
        case "$randomIP": return "192.0.2." + (1 + int(254));
        case "$randomIPV6": return "2001:db8:" + Array.from({length:6},() => hex(4)).join(":");
        case "$randomMACAddress": return "02:" + Array.from({length:5},() => hex(2)).join(":");
        case "$randomLocale": return pick(["en","fr","es","it","ru","pt","de","ja"]);
        case "$randomFirstName": return first();
        case "$randomLastName": return last();
        case "$randomFullName": return first() + " " + last();
        case "$randomPhoneNumber": return "202-555-01" + String(int(100)).padStart(2,"0");
        case "$randomUserName": return user();
        case "$randomEmail": case "$randomExampleEmail": return user() + "@example.test";
        case "$randomDomainName": return domain();
        case "$randomDomainWord": return word() + int(10000);
        case "$randomDomainSuffix": return "test";
        case "$randomUrl": return "https://" + domain();
        case "$randomProtocol": return pick(["http","https"]);
        case "$randomLoremWord": case "$randomWord": return word();
        case "$randomLoremWords": case "$randomWords": return words(3);
        case "$randomLoremSentence": return words(6 + int(5)).replace(/^./, c => c.toUpperCase()) + ".";
        case "$randomLoremParagraph": return Array.from({length:3}, () => dynamic("$randomLoremSentence")).join(" ");
        case "$randomLoremSlug": return words(3).replace(/ /g,"-");
        case "$randomLatitude": return (Math.random() * 180 - 90).toFixed(4);
        case "$randomLongitude": return (Math.random() * 360 - 180).toFixed(4);
        case "$randomDatePast": return new Date(Date.now() - 1 - int(31536000000)).toISOString();
        case "$randomDateFuture": return new Date(Date.now() + 1 + int(31536000000)).toISOString();
        case "$randomDateRecent": return new Date(Date.now() - int(86400000)).toISOString();
        case "$randomUUID":
        case "$guid": return "xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx".replace(/[xy]/g, c => {
            const n = Math.floor(Math.random() * 16);
            return (c === "x" ? n : (n & 3) | 8).toString(16);
        });
    }
}
function scope(initial, parents = [], readonly = false) {
    const data = Object.assign(Object.create(null), initial);
    const maps = [data, ...parents];
    const get = key => maps.find(m => Object.hasOwn(m, key))?.[key];
    const mutate = fn => (...args) => {
        if (readonly) throw new Error("Iteration data is read-only");
        fn(...args);
    };
    const replaceIn = value => String(value).replace(/\{\{([^{}]+)\}\}/g, (original, name) => {
        const key = name.trim();
        const value = get(key) ?? dynamic(key);
        return value === undefined ? original : display(value);
    });
    const api = {
        get, has: key => maps.some(m => Object.hasOwn(m, key)), replaceIn,
        set: mutate((key, value) => { data[key] = value; }),
        unset: mutate(key => { delete data[key]; }),
        clear: mutate(() => { for (const key of Object.keys(data)) delete data[key]; }),
        toObject: () => Object.assign(Object.create(null), ...maps.slice().reverse())
    };
    return {api, data};
}
const globals = scope(input.globals);
const collectionVariables = scope(input.collectionVariables);
const environment = scope(input.environment);
environment.api.name = input.environmentName;
environment.api.id = input.environmentId;
collectionVariables.api.name = input.collectionName;
collectionVariables.api.id = input.collectionId;
const iterationData = scope(input.iterationData, [], true);
const variables = scope(input.variables, [iterationData.data, environment.data, collectionVariables.data, globals.data]);

const request = {
    method: input.request.method ?? "GET",
    get to() { return expect(this); },
    url: requestUrl(input.request.url ?? ""),
    headers: headers(input.request.headers),
    body: {
        mode: "raw", raw: input.request.body ?? "",
        toString() { return this.raw; },
        toJSON() { return {mode:this.mode,raw:this.raw}; },
        update(value) {
            if (value?.mode && value.mode !== "raw") throw new Error("Only raw request bodies are writable");
            this.raw = String(value?.raw ?? value);
        }
    },
    toJSON() {
        return {method:this.method,url:String(this.url),header:this.headers.toJSON(),
            body:typeof this.body === "string" ? {mode:"raw",raw:this.body} : this.body.toJSON()};
    }
};

function makeResponse(data) {
    const code = Number(data.status);
    const body = data.body ?? "";
    const response = {
        status: data.statusText ?? "", code,
        responseTime: data.elapsedMs, responseSize: data.bytes,
        headers: headers(data.headers), text: () => body, json: () => JSON.parse(body),
        reason: () => data.statusText ?? "",
        toJSON() {
            return {code,status:this.status,header:this.headers.toJSON(),body,
                responseTime:this.responseTime,responseSize:this.responseSize};
        }
    };
    if (input.request.protocol === "grpc") {
        response.statusCode = code;
        response.metadata = response.headers;
        response.trailers = headers(data.trailers);
        let values = [];
        try {
            const parsed = response.json();
            values = Array.isArray(parsed) ? parsed : [parsed];
        } catch { /* An error may have a plain text body. */ }
        const items = values.map(value => ({data: value}));
        response.messages = {idx: i => items[i], count: () => items.length, all: () => items.slice(), each: fn => items.forEach(fn)};
    }
    const checks = {
        ok: code === 200, success: code >= 200 && code < 300, withBody: body.length > 0,
        informational: code >= 100 && code < 200,
        redirection: code >= 300 && code < 400, clientError: code >= 400 && code < 500,
        serverError: code >= 500 && code < 600, error: code >= 400 && code < 600,
        badRequest: code === 400, unauthorized: code === 401, forbidden: code === 403,
        notFound: code === 404, accepted: code === 202, created: code === 201, noContent: code === 204,
        movedPermanently: code === 301, found: code === 302, notModified: code === 304,
        methodNotAllowed: code === 405, conflict: code === 409, unprocessableEntity: code === 422,
        tooManyRequests: code === 429, internalServerError: code === 500,
        badGateway: code === 502, serviceUnavailable: code === 503, gatewayTimeout: code === 504,
        json: (() => { try { response.json(); return true; } catch { return false; } })()
    };
    const assertions = (negate = false) => {
        const verify = (ok, message) => {
            if (ok === negate) throw new Error("Expected response " + (negate ? "not " : "") + message);
            return assertions();
        };
        const operations = {
            status: value => verify(typeof value === "number" ? code === value : response.status === value,
                "status " + value + ", received " + code + " " + response.status),
            header: (key, ...expected) => verify(response.headers.has(key) &&
                (!expected.length || response.headers.get(key) === expected[0]), "to have header " + key),
            body: (...expected) => {
                const value = expected[0];
                if (!expected.length) return verify(checks.withBody, "to have body");
                if (value instanceof RegExp) return verify(value.test(body), "body to match " + value);
                if (typeof value === "object") return verify(checks.json && same(response.json(),value), "to have matching JSON body");
                return verify(body === value, "to have matching body");
            },
            jsonSchema: (schema, options) => {
                const error = schemaError(schema, response.json(), options);
                return verify(!error, "to match JSON Schema" + (error ? " at " + error : ""));
            },
            jsonBody: (...args) => {
                const item = !checks.json ? {found:false} : !args.length ? {found:true} : lookup(response.json(), args[0]);
                return verify(item.found && (args.length < 2 || same(item.value, args[1])), "to have JSON body " + (args[0] || ""));
            }
        };
        const chain = new Proxy(operations, {get(target, key) {
            if (key === "then") return undefined;
            if (["have","be","to","and","is"].includes(key)) return chain;
            if (key === "not") return assertions(!negate);
            if (key === "responseTime" || key === "responseSize") {
                const number = expect(response[key],key);
                const assertion = negate ? number.not : number;
                return new Proxy((...args) => args.length ? assertion.equal(args[0]) : assertion.a("number"), {
                    get(_, member) { return assertion[member]; }
                });
            }
            if (Object.hasOwn(checks, key)) return verify(checks[key], "to be " + key);
            if (Object.hasOwn(target, key)) return target[key];
            throw new Error("Unsupported response assertion " + String(key));
        }});
        return chain;
    };
    response.to = assertions();
    return response;
}

function cookies(request, response) {
    // A view of this exchange only. Never read or edit the host cookie jar.
    const data = Object.create(null);
    function read(pair) {
        const i = pair.indexOf("=");
        if (i > 0) data[pair.slice(0,i).trim()] = pair.slice(i+1).trim();
    }
    for (const pair of (request.headers.get("cookie") ?? "").split(";")) read(pair);
    const header = response?.headers.get("set-cookie");
    if (header && !/;\s*httponly\s*(?:;|$)/i.test(header)) read(header.split(";")[0]);
    return {
        get: key => data[key], has: key => Object.hasOwn(data,key),
        toObject: () => Object.assign(Object.create(null),data)
    };
}
const response = pre ? undefined : makeResponse(input.response);
const requestName = input.requestName ?? input.request.name ?? "";
const folderPath = Array.isArray(input.folderPath) ? input.folderPath : String(input.folderPath ?? "").split("/");
const location = [input.collectionName, ...folderPath, requestName].filter(Boolean);
Object.defineProperty(location, "current", {value:input.scriptOwnerName ?? requestName});
const pm = {
    test, expect, request, response, cookies:cookies(request,response),
    variables: variables.api, globals: globals.api, collectionVariables: collectionVariables.api,
    environment: environment.api, iterationData: iterationData.api,
    info: {
        eventName: input.phase, requestName,
        requestId: input.request.id, iteration: input.iteration ?? 0, iterationCount: input.iterationCount ?? 1
    },
    execution: {
        location,
        skipRequest() {
            if (!pre) throw new Error("Only a pre-request script may skip a request");
            skipRequest = true;
        },
        setNextRequest(target) {
            if (target !== null && (typeof target !== "string" || !target.trim() || target.length > 512)) {
                throw new Error("Expected a request name, ID, or null");
            }
            nextRequest = target;
        }
    }
};
if (!pre) {
    // Capture JSON now so later script mutations cannot change the visualizer.
    // The host treats both fields as untrusted. No template code runs here.
    pm.visualizer = {
        set(template, data = {}, options = {}) {
            if (typeof template !== "string") throw new Error("Expected a visualizer template string");
            if (!data || typeof data !== "object") throw new Error("Expected visualizer data object or array");
            if (!options || typeof options !== "object" || Array.isArray(options) || Object.keys(options).length) {
                throw new Error("Visualizer compile options are unsupported");
            }
            visualizer = {template, data:JSON.parse(serialize(data))};
        },
        clear() { visualizer = null; }
    };
}
globalThis.pm = pm;
globalThis.console = console;
// Older collections used global postman methods and a map of boolean tests.
// Route both through the same bounded test list and local variable stores.
globalThis.postman = {
    setEnvironmentVariable:pm.environment.set, getEnvironmentVariable:pm.environment.get,
    clearEnvironmentVariable:pm.environment.unset, clearEnvironmentVariables:pm.environment.clear,
    setGlobalVariable:pm.globals.set, getGlobalVariable:pm.globals.get,
    clearGlobalVariable:pm.globals.unset, clearGlobalVariables:pm.globals.clear,
    setNextRequest:pm.execution.setNextRequest,
    getResponseHeader:key => response?.headers.get(key)
};
globalThis.tests = new Proxy(Object.create(null), {
    set(map,name,value) {
        test(name, () => { if (!value) throw new Error("Legacy test returned a falsy value"); });
        map[name] = value;
        return true;
    }
});
globalThis.environment = environment.data;
globalThis.globals = globals.data;
globalThis.data = iterationData.api.toObject();
globalThis.iteration = pm.info.iteration;
if (response) {
    globalThis.responseBody = response.text();
    globalThis.responseCode = {code:response.code,name:response.status};
    globalThis.responseTime = response.responseTime;
    globalThis.responseHeaders = response.headers.toObject();
}
await new AsyncFunction("pm", "console", "'use strict';\n" + source)(pm, console);
for (let i = 0; i < pending.length; i++) await pending[i];
const changes = Object.create(null);
if (pre) {
    for (const [key, value] of Object.entries({
        url: String(request.url), method: request.method, headers: request.headers.toObject(),
        body: typeof request.body === "string" ? request.body : request.body.raw
    })) {
        const defaults = {url:"", method:"GET", body:"", headers:{}};
        if (!same(input.request[key] ?? defaults[key], value)) changes[key] = value;
    }
}
return serialize({
    request: changes, skipRequest, nextRequest, visualizer, logs, tests, variables: variables.data, environment: environment.data,
    globals: globals.data, collectionVariables: collectionVariables.data
});
