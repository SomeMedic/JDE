// Accessors for Postman-style property lists. The HTTP adapter has a header
// map, whereas a URL can carry repeated names and valueless parameters.
function properties(initial, header) {
    const normalize = key => header ? String(key).toLowerCase() : String(key);
    const find = name => list.find(item => normalize(item.key) === normalize(name));
    const make = item => {
        if (typeof item === "string") {
            const i = item.indexOf(header ? ":" : "=");
            item = i < 0 ? {key:item} : {key:item.slice(0,i).trim(),value:item.slice(i+1).trim()};
        }
        if (typeof item?.key !== "string" || (header && (!item.key || item.value == null))) {
            throw new Error("Expected " + (header ? "header" : "query parameter") + " key and value");
        }
        return {key:item.key, value:item.value == null ? null : String(item.value),
            ...(item.disabled ? {disabled:true} : {})};
    };
    let list = initial.slice();
    const upsert = item => {
        const value = make(item), old = find(value.key);
        if (!old) list.push(value);
        else {
            old.value = value.value;
            if (value.disabled) old.disabled = true;
            else delete old.disabled;
        }
    };
    const add = header ? upsert : item => { list.push(make(item)); };
    return {
        get: key => find(key)?.value, has: key => !!find(key), one: find, idx: i => list[i],
        all: () => list.slice(), each: fn => list.forEach(fn), count: () => list.length,
        map: fn => list.map(fn), filter: fn => list.filter(fn), find: fn => list.find(fn),
        toJSON: () => list.map(item => ({...item})),
        add, upsert, populate: items => items.forEach(add),
        remove: key => { list = list.filter(item => typeof key === "function" ? !key(item) :
            normalize(item.key) !== normalize(key?.key ?? key)); },
        clear: () => { list = []; },
        toObject: () => Object.fromEntries(list.filter(h => !h.disabled).map(h => [h.key, h.value]))
    };
}

function headers(initial) {
    return properties(Object.entries(initial || {}).map(([key,value]) => ({key,value:String(value)})),true);
}

function requestUrl(initial) {
    // Preserve all unmodified bytes, including escaped delimiters, repeated
    // names, empty flags and template expressions. Nothing here resolves DNS.
    const raw = new WeakMap();
    const decode = value => {
        try { return decodeURIComponent(value); }
        catch { return value; }
    };
    const parse = value => value ? value.split("&").map(pair => {
        const split = pair.indexOf("=");
        const item = split < 0 ? {key:decode(pair),value:null}
            : {key:decode(pair.slice(0,split)),value:decode(pair.slice(split+1))};
        raw.set(item,{...item,pair});
        return item;
    }) : [];
    const format = item => {
        const old = raw.get(item);
        if (old && old.key === item.key && old.value === item.value) return old.pair;
        const encode = text => String(text).split(/(\{\{[^{}]+\}\})/g)
            .map((part,i) => i % 2 ? part : encodeURIComponent(part)).join("");
        return encode(item.key) + (item.value == null ? "" : "=" + encode(item.value));
    };
    let auth, slash, emptyQuery;
    const url = {
        update(value) {
            const text = String(value);
            const hash = text.indexOf("#");
            url.hash = hash === -1 ? undefined : text.slice(hash+1);
            const base = hash === -1 ? text : text.slice(0,hash);
            const q = base.indexOf("?");
            const address = q === -1 ? base : base.slice(0,q);
            emptyQuery = q !== -1 && q === base.length-1;
            url.query = properties(q === -1 ? [] : parse(base.slice(q+1)),false);
            const scheme = address.indexOf("://");
            url.protocol = scheme === -1 ? undefined : address.slice(0,scheme);
            const rest = scheme === -1 ? address : address.slice(scheme+3);
            const i = rest.indexOf("/");
            slash = i !== -1;
            url.path = slash ? rest.slice(i+1).split("/") : [];
            const authority = slash ? rest.slice(0,i) : rest;
            const at = authority.lastIndexOf("@");
            auth = authority.slice(0,at+1);
            let host = authority.slice(at+1);
            // Colons within bracketed IPv6 addresses are not port separators.
            const colon = host.lastIndexOf(":");
            url.port = undefined;
            if (colon > host.lastIndexOf("]")) {
                url.port = host.slice(colon+1);
                host = host.slice(0,colon);
            }
            url.host = host.split(".");
        },
        getHost: () => Array.isArray(url.host) ? url.host.join(".") : String(url.host),
        getRemote(forcePort = false) {
            const port = url.port || (forcePort ? url.protocol === "https" ? "443" : "80" : "");
            return url.getHost() + (port ? ":" + port : "");
        },
        getPath: () => "/" + (Array.isArray(url.path) ? url.path.join("/") : String(url.path).replace(/^\//,"")),
        getQueryString: () => url.query.all().filter(p => !p.disabled).map(format).join("&"),
        getPathWithQuery() {
            const query = url.getQueryString();
            return url.getPath() + (query || emptyQuery ? "?" + query : "");
        },
        addQueryParams(params) {
            if (typeof params === "string") params = parse(params.replace(/^\?/,""));
            url.query.populate(Array.isArray(params) ? params : [params]);
        },
        removeQueryParams(params) {
            for (const key of Array.isArray(params) ? params : [params]) url.query.remove(key);
        },
        toString() {
            const path = url.getPathWithQuery();
            return (url.protocol == null ? "" : url.protocol + "://") + auth + url.getHost() +
                (url.port == null ? "" : ":" + url.port) + (slash || url.path.length ? path : path.slice(1)) +
                (url.hash == null ? "" : "#" + url.hash);
        },
        toJSON: () => url.toString()
    };
    url.update(initial);
    return url;
}
