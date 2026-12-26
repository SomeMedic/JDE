-- Redis 7+ EVAL_RO. Size checks, expiration and data all see one key version.
-- Limit collections before reading their members. The Rust side additionally
-- checks the exact encoded JSON size, including escaping, before returning it.
local key = KEYS[1]
local kind = redis.call("TYPE", key).ok
local max_count, max_bytes = tonumber(ARGV[1]), tonumber(ARGV[2])
local counts = {list="LLEN", set="SCARD", zset="ZCARD", hash="HLEN", stream="XLEN"}
local function failure(reason)
    return {reason, -2, -2, false}
end
if kind == "none" then return failure("none") end
if kind == "string" then
    if redis.call("STRLEN", key) > max_bytes then return failure("too_large") end
elseif counts[kind] then
    if redis.call(counts[kind], key) > max_count then return failure("too_large") end
    -- SAMPLES 0 inspects all members only after the cardinality check.
    if redis.call("MEMORY", "USAGE", key, "SAMPLES", 0) > max_bytes * 4 then
        return failure("too_large")
    end
else
    return failure("unsupported")
end
local v
if kind == "string" then v = redis.call("GET", key)
elseif kind == "list" then v = redis.call("LRANGE", key, 0, -1)
elseif kind == "set" then v = redis.call("SMEMBERS", key)
elseif kind == "hash" then v = redis.call("HGETALL", key)
elseif kind == "zset" then v = redis.call("ZRANGE", key, 0, -1, "WITHSCORES")
elseif kind == "stream" then v = redis.call("XRANGE", key, "-", "+")
end
return {kind, redis.call("PTTL", key), redis.call("PEXPIRETIME", key), v}
