const test = require('node:test');
const assert = require('node:assert/strict');
const {value,parse}=require('./parser.js');
test('typed BSON values, comments, escaped quotes and exact numeric data',()=>{
 assert.deepEqual(value('{ _id:ObjectId("655e1a1e1337cafe27298a65"), /* int */ n:NumberLong("9223372036854775807"), list:[1.2e-2,true,null,], s:\'can\\\'t\'}'),
 {_id:{$oid:"655e1a1e1337cafe27298a65"},n:{$numberLong:"9223372036854775807"},list:[0.012,true,null],s:"can't"});
 assert.equal(Object.getPrototypeOf(value('{"__proto__":{x:1}}')),Object.prototype);
 assert.throws(()=>value('9007199254740993'));
});
test('console maps fluent reads and pipelines to typed operations',()=>{
 assert.deepEqual(parse('db.getCollection("foo.bar").find({paid:true},{email:1}).sort({n:-1}).skip(2).limit(9); //test'),
 {operation:'find',collection:'foo.bar',args:{filter:{paid:true},projection:{email:1},sort:{n:-1},skip:2,limit:9}});
 assert.equal(parse('db.orders.countDocuments({})').operation,'count');
 assert.equal(parse('db.orders.aggregate([{$match:{x:"y"}}])').args.pipeline[0].$match.x,'y');
 assert.equal(parse('[]','abc').operation,'aggregate');
 assert.equal(parse('{total:{$gte:5000}}','orders').args.filter.total.$gte,5000);
});
test('rejects ambiguous data, dangling syntax and executable expressions',()=>{
 for(const bad of ['db.x.drop()','db.x.find({});db.y.find()','db.x.find(null)','db.x.find({a:5,a:4})','db.x.find().limit(-1)','db.x.find().limit(2).limit(3)','[function(){}]','db.x.aggregate({})','db.x.find({a:fetch("test")})',"'x'","/*",'{a:01}','['.repeat(5000)]) assert.throws(()=>parse(bad,'x'),bad);
});
