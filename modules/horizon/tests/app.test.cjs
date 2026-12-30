'use strict';
const { test } = require('node:test');
const assert = require('node:assert/strict');
const { destination, webURL, geometry, caption, trimHistory, local, shortcut } = require('../ui/app.js');

test('browser shortcuts respect window and application shortcuts',()=>{
  assert.equal(shortcut({metaKey:true,key:'w'}),'close');
  assert.equal(shortcut({metaKey:true,key:'W',shiftKey:true}),undefined);
  assert.equal(shortcut({metaKey:true,key:'w',altKey:true}),undefined);
  assert.equal(shortcut({metaKey:true,key:'Tab'}),undefined);
  assert.equal(shortcut({key:'w'}),undefined);
  assert.equal(shortcut({metaKey:true,key:'L'}),'location');
  assert.equal(shortcut({ctrlKey:true,key:'Tab',shiftKey:true}),'previous');
  assert.equal(shortcut({metaKey:true,key:'i',altKey:true}),'inspector');
  assert.equal(shortcut({metaKey:true,key:'T',shiftKey:true}),'restoreClosed');
});

test('the address bar distinguishes URLs from searches and defaults to TLS off loopback', () => {
  assert.equal(destination('example.org:443/blog', 'google'), 'https://example.org/blog');
  assert.equal(destination('localhost:5173/Page', 'google'), 'http://localhost:5173/Page');
  assert.equal(destination('127.0.0.1:8787', 'google'), 'http://127.0.0.1:8787/');
  assert.equal(destination('[::1]:3000', 'google'), 'http://[::1]:3000/');
  assert.equal(destination('https://localhost:5173/', 'google'), 'https://localhost:5173/');
  assert.equal(destination('Исландия и лёд', 'duckduckgo'), 'https://duckduckgo.com/?q=' + encodeURIComponent('Исландия и лёд'));
  assert.equal(destination('github.com search', 'bing'), 'https://www.bing.com/search?q=github.com%20search');
  assert.equal(destination('example.org', null), 'https://example.org/');
  assert.equal(destination('some search', null), '');
  assert.equal(local('localhost.example.org'), false);
});
test('unsupported schemes, credentials, ambiguous and oversized URLs never reach WebKit', () => {
  for (const invalid of ['file:///Library/test', 'javascript:void(0)', 'data:text/html,abc', 'about:blank',
    'https://me:pass@site.org', 'me:pass@site.org', 'mailto:somebody@example.org', 'https://bad\\path/',
    'http://localhost:90000', 'https://example!.org/', 'https://example.org/'+'x'.repeat(4096)]) {
    assert.equal(webURL(invalid), '', invalid);
    assert.equal(destination(invalid, 'google'), '', invalid);
  }
});
test('page and project labels are bounded by encoded bytes and strip control characters', () => {
  const label=caption('  Норд\n\u202e'+'🌎'.repeat(200));
  assert.ok(Buffer.byteLength(label)<=160);
  assert.ok(!label.includes('\u202e')&&!label.includes('\n'));
  assert.equal(label,Buffer.from(label).toString());
  assert.equal(caption('a🌎',2),'a');
  assert.equal(destination('\udfff','google'),'');
});
test('only the oldest history entries are pruned to fit a single broker frame', () => {
  const value={tabs:[{id:'abc',title:'Пример'}],history:Array.from({length:505},(_,i)=>({at:i,url:'https://localhost/'+i,title:'🌎'.repeat(80)}))};
  assert.equal(trimHistory(value),true);
  assert.ok(Buffer.byteLength(JSON.stringify(value))<154*1024);
  assert.ok(value.history.length<500&&value.history.length>300);
  assert.equal(value.history[0].at,0);
  assert.equal(value.history.at(-1).at,value.history.length-1);
  const full={bookmarks:['abc'.repeat(65536)],history:[{at:0}]};
  assert.equal(trimHistory(full),false);
  assert.equal(full.history.length,1);
});
test('inspector canvases retain logical width and height at every scale', () => {
  for(const [w,h] of [[1440,810],[720,500],[340,300]]) {
    for(const landscape of [true,false]){
      const [desktop,mobile]=geometry(w,h,true,false,landscape,1280);
      assert.equal(Math.round(desktop.w/desktop.scale),1280);
      assert.equal(Math.round(desktop.h/desktop.scale),800);
      assert.equal(Math.round(mobile.w/mobile.scale),landscape?844:390);
      assert.equal(Math.round(mobile.h/mobile.scale),landscape?390:844);
      assert.ok(desktop.w+mobile.w+w*.04<w);
      assert.ok(desktop.h+40<h);
    }
  }
  assert.equal(geometry(600,640,false,true,false,1280).length,1);
  assert.equal(geometry(0,0,false,false,false,1280).length,0);
});
