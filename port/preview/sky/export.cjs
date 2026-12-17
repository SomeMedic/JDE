// Convert the approved Station canvas artwork to separate, reusable GPUI layers.
// The only clip is Vesper's small character rig. Never bake controls or text into a sprite.
// NODE_PATH=... CHROMIUM=... node port/preview/sky/export.cjs [.omx/design/JDE-Projects-02/source]
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { chromium } = require('playwright-core');
const root = path.resolve(process.argv[2] || '.omx/design/JDE-Projects-02/source');
const read = f => fs.readFileSync(path.join(root,f));
const orbits = read('orbits.js').toString();
const scenes = read('scenes.js').toString();
const rig = scenes.slice(0,scenes.indexOf('  function thinPanel('))
  .replace('vesperMotion(canvas)', 'vesperMotion(canvas, 1.5)')
  .replace('explorer(t+1.66,', 'explorer(5.3+1.97*sin((t-3.64)*tau/12),')
  .replace('145+19*cos(t*1.64)', '145+19*cos(t*tau/4)')
  .replace('28*cos(t*1.41)', '28*cos(t*tau/4)')
  .replace('sin(2*t)', 'sin(t*tau/3)')
  .replace('.22*sin(t)', '.22*sin(t*tau/6)');
const layers = `
return {c,sky,buddy,star,planet,ice,mauve,aqua,landscape,moons,ellipse,linear,disk,glow,shooting};
}`;
(async()=>{
  const browser = await chromium.launch({executablePath:process.env.CHROMIUM,headless:true});
  try {
    const page = await browser.newPage({offline:true});
    const stills = await page.evaluate(async({source,skyData})=>{
      const canvas = document.createElement('canvas'), sky = new Image();
      sky.src = 'data:image/png;base64,'+skyData;
      await sky.decode();
      const f = new Function('canvas','sky',source)(canvas,sky);
      const {c,buddy,star,planet,ice,mauve,aqua,landscape,ellipse,linear,disk,glow,shooting}=f;
      const out = document.createElement('canvas'), ctx = out.getContext('2d');
      ctx.imageSmoothingQuality='high';
      function capture(x,y,w,h,scale,draw){
        c.clearRect(0,0,1440,900);
        c.save();draw();c.restore();
        out.width=Math.round(w*scale);out.height=Math.round(h*scale);
        ctx.imageSmoothingQuality='high';
        ctx.drawImage(canvas,1.5*x,1.5*y,1.5*w,1.5*h,0,0,out.width,out.height);
        return out.toDataURL('image/webp',w===396?.85:.94).split(',')[1];
      }
      window.renderTraveller=t=>capture(504,252,396,396,.95,
         ()=>buddy(t+.88,720,450,1,3.29+12*Math.floor((t+3)/12),518));
      const shot=(warm)=>capture(540,330,360,240,1.25,
         ()=>shooting(1,0,12,2,warm?915:507,warm?310:349,warm?-390:426,warm?269:191,1,warm));
      return {
        sky: capture(0,0,1440,900,1,()=>c.drawImage(sky,0,0,1440,900)),
        warp: capture(0,0,1440,900,.5,()=>{
          glow(720,423,624,'72,100,217',.39);
          c.translate(720,423);c.rotate(-Math.PI/4);
          [-384,-440,356,482].forEach((v,i)=>{
            c.save();c.translate(0,v);c.scale(4.83,1);
            glow(0,0,134,i<2?'79,219,207':'144,103,238',.252);
            c.restore();
          });
        }),
        light: capture(120,30,288,288,.75,()=>glow(264,174,144,'110,254,214',.4)),
        streak: capture(224,533,992,16,1,()=>disk(720,541,480,linear(240,0,1200,0,'#83fed500','#c2fff5','#83fed500'),1.4)),
        day: capture(0,400,1440,500,.5,()=>{
          c.fillStyle=linear(0,414,0,910,'#523c8700','#6742811b','#d472745b');c.fillRect(0,0,1440,900);
          glow(720,840,423,'238,156,163',.12);
        }),
        ridge: capture(0,540,1440,360,1.375,()=>landscape(2.92,777,937,586,true,1)),
        orbit: capture(0,712,1440,172,1.5,()=>{
          const trail=linear(0,0,1440,0,'#a1bdff0d','#b3dcff62','#eae1ff63','#c4d2ff55','#9ebcff0d');
          for(const [w,h,y] of [[1390,806,724],[1570,829,763]])
            ellipse(720,y+h,w,h,0,trail,1,-Math.PI/2-.73,-Math.PI/2+.73);
        }),
        rings: capture(576,348,288,204,1.5,()=>planet(720,450,74,mauve,-.371,true)),
        moon: capture(684,414,72,72,1.5,()=>planet(720,450,27,ice,.13)),
        ocean: capture(677,407,86,86,1.5,()=>planet(720,450,31,aqua,-.08)),
        mint: capture(672,402,96,96,1.5,()=>star(720,450,11,.12,true)),
        gold: capture(672,402,96,96,1.5,()=>star(720,450,11,.12,false)),
        ember: shot(true), comet:shot(false),
      };
    },{source:'const logoPaths=[];'+orbits+'\n'+rig+layers+'\nreturn createFilm(canvas,sky);', skyData:read('sky.png').toString('base64')});
    function webp(data) {
      const buf = Buffer.from(data,'base64');
      assert.equal(buf.toString('ascii',8,12),'WEBP');
      return buf;
    }
    for (const [name,data] of Object.entries(stills)) fs.writeFileSync(path.join(__dirname,name+'.webp'), webp(data));
    // Sample the original rig at ProMotion resolution, keeping its 12-second period.
    const fps = 120, duration = 12;
    const frames = [];
    for(let i=0;i<fps*duration;i+=12) {
      const batch = await page.evaluate(({i,fps})=>Array.from({length:12},(_,k)=>window.renderTraveller((i+k)/fps)),{i,fps});
      frames.push(...batch.map(webp));
    }
    assert.equal(frames.length, fps*duration);
    const header = Buffer.alloc((frames.length+1)*4);
    let at = header.length;
    frames.forEach((frame,i)=>{header.writeUInt32LE(at,i*4);at+=frame.length});
    header.writeUInt32LE(at,frames.length*4);
    fs.writeFileSync(path.join(__dirname,'traveller.frames'),Buffer.concat([header,...frames]));
    console.log(Object.keys(stills).length,'image layers and',frames.length,'traveller frames');
  } finally {await browser.close()}
})().catch(err=>{console.error(err);process.exitCode=1});
