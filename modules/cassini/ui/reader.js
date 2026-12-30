'use strict';
// Pure page geometry and search rules, shared by the panel and node:test.
const Reader = (() => {
  const clamp = (n,min,max) => Math.max(min,Math.min(max,n));
  function visible(page,pages,mode) {
    if (mode !== 'spread' || page === 1) return [page];
    const left = page - page % 2;
    return left < pages ? [left,left+1] : [left];
  }
  function step(page,pages,mode,delta) {
    const pair = visible(page,pages,mode);
    return clamp(delta > 0 ? pair.at(-1)+1 : pair[0]-1,1,pages);
  }
  function layout(width,height,dimensions,position) {
    const gap=dimensions.length>1 ? 2 : 0;
    const full=dimensions.reduce((sum,d)=>sum+d.w,0);
    const fitWidth=Math.max(100,width-gap)/full;
    const scale=position.fit==='page' ? Math.min(fitWidth,height/Math.max(...dimensions.map(d=>d.h)))
      : position.fit==='width' ? fitWidth : position.zoom/100;
    return {scale:clamp(scale,.08,4),gap};
  }
  function matches(text,query,limit=10000) {
    const words=query.trim().split(/\s+/u);
    if (!words[0] || limit<=0) return [];
    const pattern=words.map(w=>w.replace(/[.*+?^$()|[\]\\]/g,'\\$&')).join('\\s+');
    const found=[];
    for (const m of text.matchAll(new RegExp(pattern,'giu'))) {
      const start=m.index, end=start+m[0].length;
      const left=Math.max(0,start-32), right=Math.min(text.length,end+48);
      found.push({start,end, label:(left?'…':'')+text.slice(left,right).replace(/\s+/gu,' ')+(right<text.length?'…':'')});
      if (found.length===limit) break;
    }
    return found;
  }
  function position(saved,pages) {
    const p=Object.assign({page:1, offset:0, fit:'page', zoom:100, mode:'atlas',
      section:'pages',bookmarks:[],query:'',hit:0},saved);
    p.page=clamp(p.page,1,pages);
    p.bookmarks=p.bookmarks.filter(n=>n<=pages);
    return p;
  }
  // Mission also holds older links without a revision. The broker separately
  // enforces project access and validates the path before reading a document.
  function documentLink(id) {
    if(typeof id!=='string'||id.length>2048||/[\\\p{Cc}]/u.test(id))return;
    const bytes=s=>new TextEncoder().encode(s).length;
    const ref=/^([1-9][0-9]{0,9})(?:@([0-9a-f]{16}))?:(.+)$/u.exec(id);
    if(!ref||Number(ref[1])>0xffffffff||bytes(id)>2048)return;
    const path=ref[3];
    if(!/[^/]\.(?:pdf|docx?|odt)$/iu.test(path)||
      path.split('/').some(s=>!s||s==='.'||s==='..'||bytes(s)>255))return;
    return {path,page:Number(ref[1]),fingerprint:ref[2]};
  }
  function linkReview(link,file) {
    const unversioned=!link.fingerprint;
    const changed=!unversioned&&link.fingerprint!==file.fingerprint;
    const missingPage=link.page>file.pages;
    return unversioned||changed||missingPage?{unversioned,changed,missingPage}:null;
  }
  // The labels cross into GPUI. Strip direction overrides and control bytes
  // without changing the case-sensitive path used to read the original file.
  const label=s=>Array.from(String(s).replace(/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/gu,' ')).slice(0,240).join('');
  // WebKit can embed device colour profiles in canvas exports. Only send
  // the pixel chunks the native navigator accepts. Never forward a bad
  // thumbnail, since that would invalidate the entire navigation revision.
  function thumbnailPng(url) {
    const prefix='data:image/png;base64,';
    if(!url.startsWith(prefix)||url.length>128*1024)return;
    const bytes=atob(url.slice(prefix.length));
    if(!bytes.startsWith('\x89PNG\r\n\x1a\n'))return;
    let output=bytes.slice(0,8),pixels=false;
    for(let i=8;i+12<=bytes.length;){
      const size=bytes.charCodeAt(i)*16777216+bytes.charCodeAt(i+1)*65536+
        bytes.charCodeAt(i+2)*256+bytes.charCodeAt(i+3);
      const end=i+12+size,kind=bytes.slice(i+4,i+8);
      if(end>bytes.length||(i===8&&(kind!=='IHDR'||size!==13)))return;
      if(['IHDR','PLTE','tRNS','IDAT','IEND'].includes(kind))output+=bytes.slice(i,end);
      if(kind==='IDAT')pixels=true;
      if(kind==='IEND'){
        if(!pixels||size||end!==bytes.length||output.length>21747)return;
        return btoa(output);
      }
      i=end;
    }
  }
  return {visible,step,layout,matches,position,clamp,label,thumbnailPng,documentLink,linkReview};
})();
if (typeof module!=='undefined') module.exports=Reader;
