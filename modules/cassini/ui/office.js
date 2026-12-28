// Fixed logical paper keeps pagination independent of the viewport and zoom.
// Build DOM from inert values only. The original document never supplies HTML.
const Office=(()=>{
  const W=794, H=1123;
  const element=(tag,text)=>{
    const n=document.createElement(tag);
    if(text!==undefined)n.textContent=text;
    return n;
  };
  const pause=()=>new Promise(r=>setTimeout(r,0));
  function paragraph(block,start,end) {
    const p=element(block.level?'h'+Reader.clamp(block.level,1,6):'p');
    if(block.align)p.style.textAlign=block.align;
    if(!block.runs)p.textContent=block.text.slice(start,end);
    else {
      let offset=0;
      for(const run of block.runs) {
        const from=Math.max(0,start-offset),to=Math.min(run.text.length,end-offset);
        if(from<to) {
          const span=element('span',run.text.slice(from,to));
          if(run.bold)span.style.fontWeight='bold';
          if(run.italic)span.style.fontStyle='italic';
          if(run.underline)span.style.textDecoration='underline';
          p.append(span);
        }
        offset+=run.text.length;
        if(offset>=end)break;
      }
    }
    if(!p.textContent)p.append(element('br'));
    p.append(document.createTextNode('\n'));
    return p;
  }
  function pageText(page) {
    return page.textContent;
  }
  async function paginate(blocks,valid) {
    const measure=document.getElementById('measure');
    const pages=[],outline=[];
    let paper;
    function begin() {
      if(pages.length>=20000) throw new Error('limit_exceeded');
      paper=element('div');
      paper.className='office';
      paper.style.width=W+'px';
      pages.push(paper);
      measure.replaceChildren(paper);
    }
    const full=()=>paper.scrollHeight>H;
    const append=el=>{
      paper.append(el);
      if(full() && paper.childElementCount>1){begin();paper.append(el);}
    };
    const hardWrap=s=>{
      let end=s.length;
      if(/[\uD800-\uDBFF]$/.test(s))end--;
      return end;
    };
    // Split long paragraphs at a measured line break, keeping span styles.
    function addParagraph(b) {
      let start=0;
      do {
        let end=Math.min(b.text.length,start+5200);
        const piece=paragraph(b,start,end);
        paper.append(piece);
        if(full()) {
          piece.remove();
          if(paper.childElementCount) {begin();continue;}
          let lo=start,hi=end;
          while(hi-lo>1) {
            const mid=(hi+lo)>>1;
            const test=paragraph(b,start,mid);
            paper.append(test);
            if(full())hi=mid;else lo=mid;
            test.remove();
          }
          end=Math.max(start+1,lo);
          const space=b.text.lastIndexOf(' ',end-1);
          if(space>start+(end-start)*.85)end=space+1;
          end=start+hardWrap(b.text.slice(start,end));
          if(end<=start) throw new Error('limit_exceeded');
          paper.append(paragraph(b,start,end));
        }
        if(!start && b.level && b.text.trim())outline.push({title:b.text.trim(),level:b.level-1,page:pages.length});
        start=end;
        if(start<b.text.length)begin();
      }while(start<b.text.length);
    }
    let omitted=false;
    begin();
    try{
      for(let i=0;i<blocks.length;i++){
        if(i%60===0) {await pause(); if(!valid())throw new Error('stale_document');}
        const b=blocks[i];
        if(b.type==='p')addParagraph(b);
        else if(b.type==='break'){if(i+1<blocks.length)begin();}
        else if(b.type==='image'){
          if(!/^data:image\/(png|jpeg|gif|webp);base64,/.test(b.src)){omitted=true;continue;}
          const img=element('img');
          img.alt=b.alt || '';
          img.src=b.src;
          if(b.width)img.style.width=b.width+'px';
          try{await img.decode();append(img);}catch{omitted=true;}
        }else if(b.type==='table') {
          let table;
          for(const [n,cells] of b.rows.entries()) {
            if(n%50===49){await pause();if(!valid())throw new Error('stale_document');}
            if(!table){table=element('table');paper.append(table);}
            const row=element('tr');
            cells.forEach((txt,j)=>row.append(element(n?'td':'th',txt+(j===cells.length-1?'\n':'\t'))));
            table.append(row);
            if(full()){
              row.remove();
              if(!table.childElementCount)table.remove();
              if(paper.childElementCount)begin();
              table=element('table');
              paper.append(table);
              table.append(row);
              if(full()){
                table.remove();
                table=null;
                addParagraph({text:cells.join('   ')});
              }
            }
          }
        }
      }
      return {pages,outline,omitted};
    } finally {measure.replaceChildren();}
  }
  // Use the same laid-out text and images for the compact native page tiles.
  function thumbnail(page) {
    const canvas=element('canvas');
    const height=page.scrollHeight||H;
    const scale=Math.min(126/W,320/height);
    canvas.width=Math.max(1,Math.round(W*scale));canvas.height=Math.round(height*scale);
    const ctx=canvas.getContext('2d');
    ctx.fillStyle='white';ctx.fillRect(0,0,canvas.width,canvas.height);
    ctx.scale(scale,scale);
    for(const child of page.children){
      const x=child.offsetLeft,y=child.offsetTop;
      if(child.tagName==='IMG')ctx.drawImage(child,x,y,child.offsetWidth,child.offsetHeight);
      else if(child.tagName==='TABLE'){
        for(const row of child.rows) for(const cell of row.cells) {
          ctx.strokeStyle='#adbacf';ctx.lineWidth=2;
          ctx.strokeRect(x+cell.offsetLeft,y+cell.offsetTop,cell.offsetWidth,cell.offsetHeight);
          ctx.fillStyle='#485569';ctx.font='14px serif';
          ctx.fillText(cell.textContent.slice(0,35),x+cell.offsetLeft+6,y+cell.offsetTop+16,cell.offsetWidth-8);
        }
      } else {
        const style=getComputedStyle(child),range=document.createRange();
        range.selectNodeContents(child);
        const parent=page.getBoundingClientRect();
        ctx.fillStyle=style.color;
        for(const r of range.getClientRects())if(r.width>1)
          ctx.fillRect(r.x-parent.x,r.y-parent.y+4,r.width,Math.max(2,r.height*.36));
      }
    }
    return Reader.thumbnailPng(canvas.toDataURL('image/png'));
  }
  return {W,H,paginate,pageText,thumbnail};
})();
