// A deliberately small data grammar. Never hand a user's query to a JS engine.
(() => {
  'use strict';
  function fail(code = 'invalid_query') { throw new Error(code); }
  class Reader {
    constructor(code) {
      if (typeof code !== 'string' || code.length > 448 * 1024) fail('limit_exceeded');
      this.s = code;
      this.p = 0;
    }
    space() {
      while (this.p < this.s.length) {
        if (/\s/.test(this.s[this.p])) this.p++;
        else if (this.s.startsWith('//',this.p)) {
          const end=this.s.indexOf('\n',this.p+2);
          this.p = end<0 ? this.s.length : end;
        } else if (this.s.startsWith('/*',this.p)) {
          const end=this.s.indexOf('*/',this.p+2);
          if (end<0) fail();
          this.p=end+2;
        } else break;
      }
    }
    take(ch) {
      this.space();
      if (this.s[this.p] !== ch) return false;
      this.p++; return true;
    }
    need(ch) { if (!this.take(ch)) fail(); }
    word() {
      this.space();
      const re = /[a-zA-Z_$][a-zA-Z_$0-9]*/y;
      re.lastIndex=this.p;
      const match = re.exec(this.s);
      if (!match) fail();
      this.p=re.lastIndex;
      return match[0];
    }
    str() {
      this.space();
      const q=this.s[this.p++];
      if (q!=='"' && q!=="'") fail();
      let value='';
      while (this.p<this.s.length) {
        const c=this.s[this.p++];
        if (c===q) return value;
        if (c<' ') fail();
        if (c!=='\\') value+=c;
        else {
          const escaped=this.s[this.p++];
          if (escaped==='u') {
            const hex=this.s.slice(this.p,this.p+4);
            if(!/^[a-f\d]{4}$/i.test(hex)) fail();
            value+=String.fromCharCode(parseInt(hex,16));
            this.p+=4;
          } else if ("'\"\\/".includes(escaped)) value+=escaped;
          else value+=({t:'\t',n:'\n',r:'\r',f:'\f',b:'\b'})[escaped]??fail();
        }
      }
      fail();
    }
    number() {
      const re=/-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?/y;
      re.lastIndex=this.p;
      const n=re.exec(this.s);
      if (!n) fail();
      this.p = re.lastIndex;
      const num=Number(n[0]);
      if (!Number.isFinite(num) || (Number.isInteger(num) && !Number.isSafeInteger(num))) fail('unsafe_integer');
      return num;
    }
    sequence(end,depth) {
      const items=[];
      if (!this.take(end)) {
        do { items.push(this.read(depth+1)); } while (this.take(',') && !this.at(end));
        this.need(end);
      }
      return items;
    }
    at(ch) { this.space(); return this.s[this.p]===ch; }
    read(depth=0) {
      if(depth>48) fail('limit_exceeded');
      if(this.take('{')) {
        const obj={};
        if (!this.take('}')) {
          do {
            const key=this.at('"')||this.at("'") ? this.str() : this.word();
            if (Object.hasOwn(obj,key) || key.includes('\0')) fail();
            this.need(':');
            Object.defineProperty(obj,key,{value:this.read(depth+1),enumerable:true,writable:true,configurable:true});
          } while (this.take(',')&&!this.at('}'));
          this.need('}');
        }
        return obj;
      }
      if (this.take('[')) return this.sequence(']',depth);
      if(this.at('"')||this.at("'")) return this.str();
      if(/[-0-9]/.test(this.s[this.p])) return this.number();
      const key=this.word();
      if (key==='true'||key==='false'||key==='null') return JSON.parse(key);
      const tags={ObjectId:'$oid',NumberInt:'$numberInt',NumberLong:'$numberLong',NumberDecimal:'$numberDecimal',NumberDouble:'$numberDouble',ISODate:'$date'};
      if (!Object.hasOwn(tags,key)) fail('unsupported_query');
      this.need('(');
      const v=this.read(depth+1);
      if(typeof v!=='string'&&typeof v!=='number') fail();
      this.need(')');
      return {[tags[key]]:String(v)};
    }
    finish() { this.space(); if (this.p!==this.s.length) fail(); }
  }
  function value(source) {
    const r=new Reader(source), v=r.read();
    r.finish();
    return v;
  }
  function object(v) {if(!v || typeof v!=='object' || Array.isArray(v)) fail();return v;}
  function parse(source,current) {
    const r=new Reader(source);
    let operation, collection=current, args={};
    if (r.at('{')) {operation='find';args.filter=r.read();}
    else if(r.at('[')) {operation='aggregate';args.pipeline=r.read();}
    else {
      if (r.word()!=='db') fail('unsupported_query');
      r.need('.');
      collection=r.word();
      if(collection==='getCollection'){
        r.need('(');collection=r.str();r.need(')');
      }
      r.need('.');
      const method=r.word();
      r.need('(');
      const values=r.sequence(')',0);
      if(method==='find'||method==='countDocuments'){
        operation=method==='find'?'find':'count';
        if(values.length>(operation==='find'?2:1)) fail();
        args.filter=values.length?object(values[0]):{};
        if(values.length===2) args.projection=object(values[1]);
      }else if(method==='aggregate'){
        operation=method;
        if (values.length!==1||!Array.isArray(values[0])) fail();
        args.pipeline=values[0];
      }else fail('unsupported_query');
      while(operation==='find'&&r.take('.')){
        const name=r.word();
        if(!['sort','limit','skip'].includes(name)||Object.hasOwn(args,name))fail('unsupported_query');
        r.need('(');const v=r.read();r.need(')');
        if(name==='sort')object(v);
        else if(!Number.isSafeInteger(v)||v<(name==='limit'?1:0)) fail('invalid_pagination');
        args[name]=v;
      }
    }
    r.take(';');r.finish();
    if(!collection || collection.includes('\0'))fail('invalid_collection');
    return {operation,collection,args};
  }
  const api=Object.freeze({value,parse});
  if(typeof module!=='undefined')module.exports=api;
  else window.NexusParser=api;
})();
