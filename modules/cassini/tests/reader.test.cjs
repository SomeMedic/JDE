'use strict';
const test=require('node:test');
const assert=require('node:assert/strict');
const {visible,step,matches,layout,position,label,thumbnailPng,documentLink,linkReview}=require('../ui/reader.js');

test('only the linked revision and an existing page can open without confirmation',()=>{
  const file={pages:4,fingerprint:'0123456789abcdef'};
  const link=documentLink('4@0123456789abcdef:docs/Атлас 2.pdf');
  assert.deepEqual(link,{path:'docs/Атлас 2.pdf',page:4,fingerprint:file.fingerprint});
  assert.equal(linkReview(link,file),null);
  assert.deepEqual(linkReview(link,{...file,pages:3}),{unversioned:false,changed:false,missingPage:true});
  assert.equal(linkReview(link,{...file,fingerprint:'0123456789abcdef'.replace('f','1')}).changed,true);
  assert.equal(linkReview(documentLink('4:docs/Атлас 2.pdf'),file).unversioned,true);
  assert.deepEqual(linkReview(link,{pages:1}),{unversioned:false,changed:true,missingPage:true});
});

test('document links preserve safe project paths and fit the broker byte limit',()=>{
  for(const id of ['0:file.pdf','01:file.pdf','4294967296:file.pdf','5@xx:file.pdf',
    '4@0123456789abcdef0:a.pdf','4@0123456789ABCDEF:a.pdf','1:.pdf','1:dir/.pdf',
    '4:/a.pdf','4:foo/../a.pdf','3:foo//a.pdf','2:\\x.pdf','2:a.pdf\n','3:a.exe',
    '2:'+'я'.repeat(126)+'.pdf',null,{},''])assert.equal(documentLink(id),undefined);
  const prefix='4@0123456789abcdef:'+('я'.repeat(120)+'/').repeat(8);
  const id=prefix+'s'.repeat(2048-Buffer.byteLength(prefix)-4)+'.odt';
  assert.equal(documentLink(id).page,4);
  assert.equal(documentLink(id.replace('.odt','s.odt')),undefined);
});

test('canvas thumbnails keep the PNG pixels without platform-specific ancillary chunks',()=>{
  const png=Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=','base64');
  const url=bytes=>'data:image/png;base64,'+bytes.toString('base64');
  const withMetadata=Buffer.concat([png.subarray(0,33),Buffer.from([0,0,0,3]),Buffer.from('iCCPabc'),Buffer.alloc(4),png.subarray(33)]);
  assert.equal(thumbnailPng(url(withMetadata)),png.toString('base64'));
  assert.equal(thumbnailPng(url(png)),png.toString('base64'));
  assert.equal(thumbnailPng(url(png.subarray(0,46))),undefined);
  assert.equal(thumbnailPng('data:,'),undefined);
});

test('spread has a single cover and no phantom final page',()=>{
  for(let total=1;total<=24;total++){
    const seen=[];
    let n=1;
    for(;;){
      const pair=visible(n,total,'spread');
      seen.push(...pair);
      if(pair.at(-1)===total)break;
      const next=step(n,total,'spread',1);
      assert.deepEqual(visible(step(next,total,'spread',-1),total,'spread'),pair);
      n=next;
    }
    assert.deepEqual(seen,Array.from({length:total},(_,i)=>i+1));
  }
  assert.deepEqual(visible(5,8,'spread'),[4,5]);
  assert.deepEqual(visible(5,8,'split'),[5]);
});

test('fit modes respect the gap and mixed page aspect ratios',()=>{
  const pair=[{w:800,h:1100},{w:1000,h:800}];
  assert.equal(layout(902,700,pair,{fit:'width'}).scale,.5);
  assert.equal(layout(1000,440,pair,{fit:'page'}).scale,.4);
  assert.equal(layout(420,390,pair,{fit:'custom',zoom:125}).scale,1.25);
});

test('Cyrillic search preserves UTF-16 ranges and treats metacharacters literally',()=>{
  const input='🪐 Деление\n КасСини. Деление Кассини. [x] * (a+)';
  const found=matches(input,'деление кассини');
  assert.equal(found.length,2);
  assert.equal(input.slice(found[0].start,found[0].end),'Деление\n КасСини');
  assert.equal(matches(input,'[x] * (a+)').length,1);
  assert.equal(matches(input,'  ').length,0);
  assert.equal(matches('a'.repeat(900),'a',20).length,20);
});

test('resume clamps a replaced document and strips unsafe labels only for display',()=>{
  const saved={page:12,bookmarks:[2,5,12],mode:'spread'};
  const p=position(saved,5);
  assert.equal(p.page,5);
  assert.deepEqual(p.bookmarks,[2,5]);
  assert.deepEqual(saved.bookmarks,[2,5,12]);
  assert.equal(label('file\u202E.txt\nРусский'),'file .txt Русский');
  assert.ok(Buffer.byteLength(label('🚀'.repeat(1024)))<=1024);
});
