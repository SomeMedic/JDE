// Compare two Mission models inside the same working-tree panel and WebKit process.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const vm = require('node:vm');
const {execFileSync} = require('node:child_process');
const {createHash} = require('node:crypto');
const {parseArgs} = require('node:util');
const assert = require('node:assert/strict');
const {values} = parseArgs({options: {
  base: {type: 'string', default: 'HEAD'}, report: {type: 'string'}, check: {type: 'boolean'},
  rounds: {type: 'string', default: '10'}, repeats: {type: 'string', default: '3'},
}});
const rounds = Number(values.rounds), repeats = Number(values.repeats);
assert(Number.isInteger(rounds) && rounds >= 1 && rounds <= 100, 'Use 1–100 rounds');
assert(Number.isInteger(repeats) && repeats >= 1 && repeats <= 20, 'Use 1–20 repeats');
const root = path.resolve(__dirname, '../../..');
const git = (...args) => execFileSync('git', args, {cwd: root, encoding: 'utf8'}).trimEnd();
const read = file => fs.readFileSync(path.resolve(root, file), 'utf8');
const ui = file => read('modules/mission/ui/' + file);
const digest = text => createHash('sha256').update(text).digest('hex');
const base = git('rev-parse', '--verify', '--end-of-options', values.base + '^{commit}');
const models = [git('show', base + ':modules/mission/ui/model.js'), ui('model.js').trimEnd()];
const variants = ['base', 'current'];
const sizes = [1000, 5000, 10000];
const plan = [];
for (let round = 0; round < rounds; ++round) {
  for (let i = 0; i < sizes.length; ++i) {
    const first = (round + i) % 2;
    for (const variant of [first, 1 - first]) plan.push({variant, round: round + 1, size: sizes[i], repeats});
  }
}

// Keep in sync with modules/mission/src/main.rs template() and the panel CSP.
const panel = ui('index.html')
  .replace('<!--CSP-->', () => read('native/crates/app/src/workbench/jde_modules/panel_csp.html') +
    '<style>body{padding:0 20px}</style>')
  .replace('<!--STYLE-->', () => [read('modules/strata/ui/fonts.css'), ui('style.css'), ui('hero.css'), ui('detail.css')].join('\n'))
  .replace('<!--ICONS-->', () => read('modules/pioneer/ui/icons.svg'))
  .replace('<!--ORBIT-->', () => read('port/preview/icons/pebble/mission.svg'));
const probe = fs.readFileSync(path.join(__dirname, 'mission-search-probe.js'), 'utf8');
const scripts = ['icons.js', 'detail.js', 'views.js', 'dialogs.js', 'linear.js', 'app.js'].map(ui);
const pages = models.map(model => {
  const source = ['window.missionRun = /*MISSION_RUN*/', probe, model, ...scripts].join('\n;\n');
  new vm.Script(source.replace('/*MISSION_RUN*/', JSON.stringify(plan[0])));
  const html = panel.replace('<!--SCRIPT-->', () => source);
  assert(html.includes('/*MISSION_RUN*/') && !source.includes('</script>'), 'Mission template changed');
  return html;
});

function stats(values) {
  assert(values.length && values.every(x => Number.isFinite(x) && x >= 0));
  const sorted = [...values].sort((a, b) => a - b);
  const half = sorted.length >> 1;
  const median = sorted.length % 2 ? sorted[half] : (sorted[half - 1] + sorted[half]) / 2;
  return {n: sorted.length, median, p95: sorted[Math.ceil(sorted.length * 0.95) - 1], max: sorted.at(-1)};
}

function summarize(runs) {
  const rows = [];
  for (const size of sizes) for (const variant of variants) {
    const group = runs.filter(row => row.size === size && row.variant === variant);
    assert.equal(group.length, rounds);
    const samples = group.flatMap(row => row.samples);
    const timing = {};
    for (const kind of ['cold', 'repeat', 'typing', 'alternate', 'empty']) {
      const selected = samples.filter(sample => sample.kind === kind);
      assert.equal(selected.length, rounds * ({repeat: repeats, alternate: repeats, typing: 'Щит ФАКЕЛ'.length}[kind] ?? 1));
      timing[kind] = {
        domMs: stats(selected.map(x => x.domMs)),
        nextFrameMs: stats(selected.map(x => x.nextFrameMs)),
        frameGapMs: stats(selected.flatMap(x => x.gaps)),
      };
    }
    rows.push({size, variant, setupMs: stats(group.map(row => row.setupMs)),
      idleGapMs: stats(group.flatMap(row => row.idleGaps)), timing});
  }
  return rows;
}

if (values.check) {
  console.log('Both offline Mission pages assembled and parsed. WebKit was not launched.');
  process.exit(0);
}
assert(values.report, 'Supply --report /path/to/new-file.json');
assert(!fs.existsSync(values.report), 'Report already exists');
assert.equal(process.platform, 'darwin', 'The native WKWebView probe requires macOS');
const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'jde-mission-'));
try {
  fs.writeFileSync(path.join(temp, 'plan.json'), JSON.stringify(plan));
  pages.forEach((page, i) => fs.writeFileSync(path.join(temp, variants[i] + '.html'), page));
  const started = new Date().toISOString();
  const raw = execFileSync('/usr/bin/swift', [path.join(__dirname, 'mission-search.swift'), temp],
    {stdio: ['ignore', 'pipe', 'inherit'], encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
      timeout: 60000 + plan.length * 30000});
  const lines = raw.trim().split('\n');
  assert.equal(lines.length, plan.length);
  const runs = lines.map((line, i) => ({...JSON.parse(line), ...plan[i], variant: variants[plan[i].variant]}));
  const summary = summarize(runs);
  const report = {started, ended: new Date().toISOString(), platform: os.release(), arch: os.arch(),
    cpu: os.cpus()[0].model, rounds, repeats, base, head: git('rev-parse', 'HEAD'),
    modelSha256: {base: digest(models[0]), current: digest(models[1])},
    panelSha256: digest([panel, probe, ...scripts].join('\n')), summary, runs};
  fs.writeFileSync(values.report, JSON.stringify(report, null, 2) + '\n', {flag: 'wx'});
  const pair = stat => [stat.median, stat.p95].map(x => x.toFixed(1)).join('/');
  console.table(summary.map(({size, variant, setupMs, idleGapMs, timing}) => ({
    size, variant, setup: pair(setupMs), idleGap: pair(idleGapMs),
    coldDOM: pair(timing.cold.domMs), coldFrame: pair(timing.cold.nextFrameMs),
    repeatDOM: pair(timing.repeat.domMs), repeatFrame: pair(timing.repeat.nextFrameMs),
    typingFrame: pair(timing.typing.nextFrameMs), typingGap: pair(timing.typing.frameGapMs),
  })));
  console.log('Median/p95 in ms. Full report:', values.report);
} finally {
  fs.rmSync(temp, {recursive: true, force: true});
}
