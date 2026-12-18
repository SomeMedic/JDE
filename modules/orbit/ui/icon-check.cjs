// --sync refreshes both offline copies. --check checks them without a browser.
// Without either flag, use the same Playwright environment as check.cjs.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const icons = path.resolve(__dirname,'../../../port/preview/icons/pebble');
const labels = {
    orbit:'Orbit', http:'HTTP', soap:'SOAP', sse:'SSE', graphql:'GraphQL', 'graphql-ws':'GraphQL WS', ws:'WebSocket', socketio:'Socket.IO',
    grpc:'gRPC', mqtt:'MQTT', kafka:'Kafka', ai:'AI', mcp:'MCP', data:'Data / SQL', webhook:'Webhook', mock:'Mock Server'
};
const drawings = Object.entries(labels).map(([key,label]) => {
    const name = key === 'orbit' ? key : 'orbit-' + key;
    const svg = fs.readFileSync(path.join(icons,name + '.svg'),'utf8').trim();
    assert(svg.includes('viewBox="0 0 24 24"') && svg.includes('currentColor'));
    const symbol = svg.replace(/^<svg [^>]+?viewBox=/,'<symbol id="i-' + name + '" viewBox=').replace('</svg>','</symbol>');
    return {key,label,name,svg,symbol};
});
assert.equal(new Set(drawings.map(g => g.svg)).size,drawings.length);
const source = name => fs.readFileSync(path.join(__dirname,name),'utf8');
const index = source('index.html');
const sprite = ['<!-- Pebble Orbit -->',...drawings.map(g => g.symbol),'<!-- /Pebble Orbit -->'].join('\n');
const next = index.replace(/<!-- Pebble Orbit -->[\s\S]*?<!-- \/Pebble Orbit -->/,() => sprite);
assert(next.includes(sprite),'Missing Pebble SVG insertion point');
const catalogPath = path.resolve(icons,'../../settings/pebble.tsv');
const catalog = fs.readFileSync(catalogPath,'utf8');
const expected = new Map(drawings.map(g => ['jde.' + g.name.replace('-', '.'), g.svg]));
const refreshed = catalog.replace(/^(jde\.orbit(?:\.[\w-]+)?)\t[^\r\n]*$/gm, (_, id) => {
    const svg = expected.get(id);
    assert(svg, 'Unexpected or duplicate native glyph ' + id);
    expected.delete(id);
    return id + '\t' + svg;
});
assert.equal(expected.size, 0, 'Missing native glyphs: ' + [...expected.keys()].join(', '));
if (process.argv.includes('--sync')) {
    if (next !== index) fs.writeFileSync(path.join(__dirname,'index.html'),next);
    if (refreshed !== catalog) fs.writeFileSync(catalogPath,refreshed);
    process.exit(0);
}
assert(next === index,'Orbit sprite is stale. Run node icon-check.cjs --sync');
assert(refreshed === catalog,'Native Orbit glyphs are stale. Run node icon-check.cjs --sync');
if (process.argv.includes('--check')) {
    console.log(drawings.length, 'unique Orbit drawings match JDE and the embedded UI');
    process.exit(0);
}

function proof() {
    const use = (name,x,y,n) => '<use href="#i-' + name + '" x="' + x + '" y="' + y + '" width="' + n + '" height="' + n + '"/>';
    return '<svg xmlns="http://www.w3.org/2000/svg" width="896" height="702" viewBox="0 0 896 702">' +
        '<defs>' + sprite + '</defs><rect width="896" height="702" fill="#252b39"/>' +
        '<g font-family="system-ui, sans-serif" fill="#e7edf9" color="#99efd6">' + use('orbit',28,23,48) +
        '<text x="88" y="58" font-size="32" font-weight="600">Orbit</text><text x="864" y="55" font-size="18" text-anchor="end">JDE Pebble · 24 × 24</text>' +
        [32,460].map(x => '<g transform="translate(' + x + ',0)"><rect y="88" width="404" height="584" rx="18" fill="#333c50"/>' +
            '<rect x="323" y="101" width="68" height="557" rx="11" fill="#edf1f8"/>' +
            '<g text-anchor="middle" fill="#b9c9de" font-size="13"><text x="44" y="130">40 px</text><text x="225" y="130">16 px</text>' +
            '<text x="286" y="130">17 px</text><text x="357" y="130" fill="#45536b">17 px</text></g></g>').join('') +
        drawings.map(({name,label},i) => '<g transform="translate(' + (i < 8 ? 32 : 460) + ',' + (177 + i%8*64) + ')">' +
            use(name,24,-20,40) + '<text x="79" y="6" font-size="16">' + label + '</text><g color="#d5dff2">' +
            use(name,217,-8,16) + use(name,278,-8,17) + '</g><g color="#303c51">' + use(name,349,-8,17) + '</g></g>').join('') +
        '</g></svg>';
}

async function check(browser) {
    const page = await browser.newPage({offline:true,viewport:{width:896,height:702}});
    page.setDefaultTimeout(3000);
    const out = process.env.ORBIT_SCREENSHOTS;
    if (out) {
        fs.mkdirSync(out,{recursive:true});
        fs.writeFileSync(path.join(out,'pebble-orbit.svg'),proof());
        await page.setContent('<style>body{margin:0}</style>' + proof());
        await page.screenshot({path:path.join(out,'pebble-orbit.png')});
    }
    // At 1x even faintly antialiased edge pixels are a failure for Pebble 1.1.
    const issues = await page.evaluate(async drawings => {
        const issues = [];
        for (const {name,svg} of drawings) {
            const image = new Image();
            image.src = 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(svg);
            await image.decode();
            for (const n of [16,17,20,23,24,32,48]) {
                const canvas = document.createElement('canvas');
                canvas.width = canvas.height = n;
                const ctx = canvas.getContext('2d',{willReadFrequently:true});
                ctx.drawImage(image,0,0,n,n);
                const data = ctx.getImageData(0,0,n,n).data;
                let edge = 0, ink = 0;
                for (let y=0;y<n;y++) for (let x=0;x<n;x++) {
                    const alpha = data[4*(y*n+x)+3];
                    if (!x || !y || x === n-1 || y === n-1) edge = Math.max(edge,alpha);
                    ink += alpha;
                }
                if (edge || ink < 0.1*255*n*n) issues.push({name,n,edge,ink:ink/255/n/n});
            }
        }
        return issues;
    },drawings);
    const html = index.replace('<!--STYLE-->',() => '<style>' + source('style.css') + '</style>')
        .replace('<!--SCRIPT-->',() => '<script>' + source('app.js') + '</script>');
    await page.setViewportSize({width:1200,height:1090});
    await page.evaluate(() => { window.acquireVsCodeApi = () => ({postMessage:() => {}}); });
    await page.setContent(html);
    await page.evaluate(() => window.dispatchEvent(new MessageEvent('message',{data:{kind:'init',locale:'en',state:{}}})));
    await page.locator('.welcome .primary').click();
    const href = selector => page.locator(selector + ' use').first().getAttribute('href');
    assert.equal(await href('.brand'),'#i-orbit');
    assert.equal(await href('aside button:has-text("Mock Server")'),'#i-orbit-mock');
    assert.equal(await href('.method-button'),'#i-orbit-http');
    await page.locator('.method-button').click();
    const popup = page.locator('dialog.popup');
    if (out) {
        await popup.screenshot({path:path.join(out,'pebble-orbit-http.png')});
        await popup.evaluate(node => { node.scrollTop = node.scrollHeight; });
        await popup.screenshot({path:path.join(out,'pebble-orbit-menu.png')});
    }
    for (const {key,label,name} of drawings.slice(1,-1)) {
        const row = popup.getByText(label,{exact:true});
        assert.equal(await row.locator('use').first().getAttribute('href'),'#i-' + name);
        assert.equal(await row.locator('svg').first().getAttribute('width'),'17');
        if (key === 'http') continue;
        await row.click();
        assert.equal(await href('.method-button'),'#i-' + name);
        if (['graphql','graphql-ws','grpc'].includes(key)) assert.equal(await href('.body-tools'),'#i-' + name);
        await page.locator('.method-button').click();
    }
    assert.deepEqual(issues,[]);
    console.log(drawings.length + ' unique Pebble icons × 7 sizes. Protocol menu and active choices passed.');
}

(async () => {
    const browser = await require('playwright-core').chromium.launch({executablePath:process.env.CHROMIUM,headless:true,args:['--disable-background-networking','--disable-sync']});
    try { await check(browser); } finally { await browser.close(); }
})().catch(err => {console.error(err); process.exitCode = 1;});
