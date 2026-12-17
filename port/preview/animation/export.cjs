// Offline conversion of the approved JDE canvas rigs into individually addressable frames.
// The packaged app has no browser dependency. No HTML, command output or labels are included.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { chromium } = require('playwright-core');
const root = path.resolve(process.argv[2] || '.omx/design');
const read = (project,file) => fs.readFileSync(path.join(root,'JDE-'+project,'source',file),'utf8');
const readBuild = name => read('Build-02',name);
const night = read('Loading-01','explorer.js').replace('/*episodes*/',()=>read('Loading-01','episodes.js'));
const kit = {mark:[...readBuild('A.svg').matchAll(/<path d="([^"]+)"/g)].map(m=>m[1])};
assert.equal(kit.mark.length,3);
const load = scene => night+'\nconst draw=loadingArtist(ctx);return t=>draw('+scene+',t);';
const look = read('Palette-02','explorer.js')+'\nconst a=explorerFigure(ctx);return t=>a.draw(t*4800);';
function section(source,a,b) {
    const i=source.indexOf(a), j=source.indexOf(b,i+1);
    assert(i>=0 && j>i,a);
    return source.slice(i,j);
}
const motion=readBuild('motion.js');
const build=i=>[
    'const kit='+JSON.stringify(kit)+'; const i='+i+';',
    readBuild('explorer.js'),readBuild('fold.js'),
    section(motion,'const clamp','function prepare'),
    section(motion,' const {c,glow',' let previous='),
    'return t=>{c.clearRect(0,0,364,208);c.save();draw(t);c.restore()}'
].join('\n');
const save=read('Save-02','motion.js');
const salute=[
    read('Save-02','explorer.js'),
    section(save,'const signatureEnd','function prepare'),
    'const {c,explorer}=traveller(canvas,3);c.translate(-253,-869);',
    section(save,' function companion','   c.globalAlpha=gate(t,.09'),
    'c.restore();}return t=>{c.clearRect(253,869,54,54);companion(140+t*760)};'
].join('\n');
// name, native canvas, square crop in source pixels (negative origin adds clear space),
// output resolution, samples, rig
const clips = [
    ['look',840,516,40,-122,760,288,144,look],
    ...[['constellation',3],['scanner',1],['orbit',0]].map(([name,i])=>[name,840,516,0,-162,840,240,180,load(i)]),
    ['dock',1092,624,366,162,360,104,30,build(0)],
    ['catch',1092,624,138,-54,816,168,45,build(1)],
    ['flip',1092,624,144,-72,804,168,54,build(2)],
    ['salute',162,162,0,0,162,72,30,salute]
];
(async()=>{
    const browser=await chromium.launch({executablePath:process.env.CHROMIUM,headless:true});
    try {
        const page=await browser.newPage({offline:true});
        for (const [name,w,h,x,y,side,dim,count,rig] of clips) {
            await page.evaluate(({w,h,dim,rig})=>{
                const canvas=document.createElement('canvas');
                canvas.width=w;canvas.height=h;
                const sprite=document.createElement('canvas');
                sprite.width=sprite.height=dim;
                const ctx=canvas.getContext('2d');
                const draw=new Function('canvas','ctx',rig)(canvas,ctx);
                const dest=sprite.getContext('2d',{willReadFrequently:true});
                dest.imageSmoothingQuality='high';
                window.paint=(i,n,x,y,s)=>{
                    draw(i/n);
                    dest.clearRect(0,0,sprite.width,sprite.height);
                    dest.drawImage(canvas,x,y,s,s,0,0,sprite.width,sprite.height);
                    // Keep fully opaque details. Quantise only the dim outer glow.
                    const pixels=dest.getImageData(0,0,dim,dim);
                    for(let j=3;j<pixels.data.length;j+=4){
                        const a=pixels.data[j];
                        if(a<3) pixels.data.fill(0,j-3,j+1);
                        else if(a<80) pixels.data[j]=Math.round(a/4)*4;
                    }
                    dest.putImageData(pixels,0,0);
                    return sprite.toDataURL('image/webp',0.88).split(',')[1];
                };
            },{w,h,dim,rig});
            const data=[];
            for(let start=0;start<count;start+=12){
                const result=await page.evaluate(([start,count,x,y,side])=>
                    Array.from({length:Math.min(count-start,12)},(_,j)=>window.paint(start+j,count,x,y,side)),[start,count,x,y,side]);
                for(const b of result){
                    const frame=Buffer.from(b,'base64');
                    assert.equal(frame.toString('ascii',8,12),'WEBP');
                    data.push(frame);
                }
            }
            const header=Buffer.alloc((count+1)*4);
            let pos=header.length;
            for(let i=0;i<count;i++){
                header.writeUInt32LE(pos,i*4);
                pos+=data[i].length;
            }
            header.writeUInt32LE(pos,count*4);
            fs.writeFileSync(path.join(__dirname,name+'.frames'),Buffer.concat([header,...data]));
            if(process.env.REVIEW_DIR)fs.writeFileSync(path.join(process.env.REVIEW_DIR,name+'.webp'),data[Math.floor(count*.56)]);
            console.log(name,count,pos);
        }
    } finally {await browser.close()}
})().catch(err=>{console.error(err);process.exitCode=1});
