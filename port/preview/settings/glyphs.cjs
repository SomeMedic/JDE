// Rebuild the native, sorted catalogue from the approved Settings-04 drawing sources.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const root = path.resolve(process.argv.slice(2).find(arg => !arg.startsWith('--')) || '.omx/design/JDE-Gallery-02/kits/Settings-04/source');
const {shapes, marks, rows} = require(path.join(root, 'catalog-icons.cjs'));
const fit = require(path.join(root, 'fit.json'));
const svg = content => '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="none">'+content+'</svg>';
const entries = Object.keys(rows).sort().map(key => {
    const [base, mark] = rows[key];
    let drawing = shapes[base];
    if (mark) {
        const s = fit[key] / 100;
        assert(s > 0 && s < 1);
        drawing = '<g transform="translate(2.42 2.42) scale('+s+') translate(-2 -2)">'+drawing+'</g><g transform="translate(13 13) scale(.75)">'+marks[mark]+'</g>';
    }
    assert(!/[\t\n]/.test(key + drawing));
    return [key, svg(drawing)];
});
// Six rounded branches, with the same two-pixel optical inset as the Pebble set.
const arm = '<path d="M12 12V2.8 M9.6 5.2 12 7.6l2.4-2.4"/>';
const flake = Array.from({length: 6}, (_, i) => '<g transform="rotate('+60*i+' 12 12)">'+arm+'</g>').join('');
entries.push(['jde.winter.snow', svg('<g stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">'+flake+'</g>')]);
const letter = '<path d="M2.8 18.8 7.6 5.7Q8.2 4.1 8.8 5.7L13.6 18.8M4.6 14H11.8"/>';
const typeIcon = path => svg('<g stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">'+letter+'<path d="'+path+'"/></g>');
entries.push(['jde.ui.fontFamily', typeIcon('M15.5 11Q21 9 21 13V19M21 14H18Q15.6 14 15.6 16.5Q15.6 20.7 21 17.7')]);
entries.push(['jde.ui.fontSize', typeIcon('M18.5 5.2V18.8M16 7.6L18.5 5.2L21 7.6M16 16.4L18.5 18.8L21 16.4')]);
assert.equal(entries.length, 2151);
const pebble = path.join(__dirname, '../icons/pebble');
for (const name of fs.readdirSync(pebble).filter(file => /^orbit(?:-[\w-]+)?\.svg$/.test(file))) {
    const key = 'jde.' + name.slice(0,-4).replace('-', '.');
    const drawing = fs.readFileSync(path.join(pebble, name), 'utf8').trim();
    assert(!/[\t\n]/.test(drawing));
    entries.push([key, drawing]);
}
entries.sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0);
assert.equal(entries.length, 2167);
assert.equal(new Set(entries.map(([,drawing])=>drawing)).size, entries.length);
assert(shapes.settings);
const output = [['',svg(shapes.settings)], ...entries].map(pair=>pair.join('\t')+'\n').join('');
const file = path.join(__dirname, 'pebble.tsv');
if (process.argv.includes('--check')) assert.equal(fs.readFileSync(file, 'utf8'),output);
else fs.writeFileSync(file, output);
console.log(entries.length, 'unique entries and a fallback');
