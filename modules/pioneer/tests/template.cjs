// Mirrors src/main.rs::template for the offline UI and size regression tests.
const fs=require('node:fs'),path=require('node:path');
const read=p=>fs.readFileSync(path.resolve(__dirname,'../ui',p),'utf8');
const bundle=(files,sep='\n')=>files.map(read).join(sep);
const script=bundle(['vendor/xterm.js','model.js','app.js','terminal.js','files.js'],'\n;\n');
const fontCss=read('../../strata/ui/fonts.css');
const css=bundle(['vendor/xterm.css','style.css','terminal.css','files.css']);
let html=read('index.html');
for(const [name,replacement] of Object.entries({
  STYLE:css,ICONS:read('icons.svg'),SPACE:read('space.svg'),BEACON:read('../../../port/preview/icons/pebble/pioneer.svg'),
  BURAN:read('../../../port/preview/icons/pebble/buran.svg'),SCRIPT:script
}))html=html.replace('<!--'+name+'-->',()=>replacement);
module.exports={html,fontCss};
