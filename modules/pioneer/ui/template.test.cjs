'use strict';
const {test}=require('node:test');
const assert=require('node:assert/strict');
const {html,fontCss}=require('../tests/template.cjs');

test('Pioneer leaves at least 20% of the host HTML budget free with real terminal assets',t=>{
  const bytes=Buffer.byteLength(html),limit=800*1024;
  t.diagnostic('HTML '+bytes+' bytes, '+(limit-bytes)+' free, '+(bytes-730286)+' vs. audited template');
  assert.ok(bytes<=640*1024);
  assert.ok(Buffer.byteLength(JSON.stringify({html}))<980*1024);
  assert.ok(html.includes('JDE_NONCE')&&html.includes('<!--CSP-->'));
  assert.doesNotMatch(html,/<!--(SCRIPT|ICONS|STYLE|BURAN|SPACE|BEACON)-->/);
  assert.equal(html.split('</script>').length,2);
  assert.doesNotMatch(html,/data:font\/woff2;base64,/);
  assert.equal(fontCss.match(/data:font\/woff2;base64,/g).length,3);
  for(const locale of ['ru','en']){
    const state={kind:'state',locale,servers:[],fontCss};
    assert.ok(Buffer.byteLength(JSON.stringify(state))+400*1024<512*1024);
  }
});
