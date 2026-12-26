-- WATCH / EXEC has already compared the old content and absolute expiry.
-- Never delete the original before building its replacement. A single
-- RENAME publishes the fully populated collection with its intended TTL.
local dest, tmp = KEYS[1], KEYS[2]
local kind, expiry, time = ARGV[1], ARGV[2], ARGV[3]
if kind == "string" then
    if expiry == "persistent" then redis.call("SET", dest, ARGV[4])
    else redis.call("SET", dest, ARGV[4], expiry, time) end
    return 1
end
if redis.call("EXISTS", tmp) ~= 0 then return 0 end
-- Redis 7.4+ supports independent hash field expirations. A whole-hash
-- rewrite would silently discard them, so refuse that operation.
if kind == "hash" and redis.REDIS_VERSION_NUM >= 0x070400 then
    local names = redis.call("HKEYS", dest)
    if #names > 0 then
        local ttls = redis.call("HPTTL", dest, "FIELDS", #names, unpack(names))
        for _, ttl in ipairs(ttls) do
            if ttl >= 0 then return -2 end
        end
    end
end
if not redis.acl_check_cmd("DEL", tmp) or not redis.acl_check_cmd("RENAME", tmp, dest) then
    return -1
end
local commands = {list="RPUSH", hash="HSET", set="SADD", zset="ZADD"}
redis.call(commands[kind], tmp, unpack(ARGV, 4))
if expiry ~= "persistent" then
    local timer = expiry == "PX" and "PEXPIRE" or "PEXPIREAT"
    local status = redis.pcall(timer, tmp, time)
    if status ~= 1 then
        redis.call("DEL", tmp)
        return status
    end
end
local result = redis.pcall("RENAME", tmp, dest)
if result.err then
    redis.call("DEL", tmp)
    return result
end
return 1
