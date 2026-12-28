// Serve only constant test fixtures over an ephemeral loopback port.
'use strict';
const { spawn } = require('node:child_process');
const http = require('node:http');
let generation = 0;
const server = http.createServer((req, res) => {
  res.setHeader('Cache-Control', 'no-store');
  if (req.url === '/data') return res.end('loaded');
  if (!['/one', '/two'].includes(req.url)) {
    res.writeHead(404);
    return res.end();
  }
  const title = req.url.slice(1) + '-' + (++generation);
  res.setHeader('Content-Type', 'text/html; charset=utf-8');
  res.end(`<!DOCTYPE html><html><head><meta name="viewport" content="width=device-width">
    <title>${title}</title>
    <style>
      html { background: #1848de }
      @media (max-width: 500px) { html { background: #18de48 } }
    </style></head><body><h1>Horizon fixture</h1>
    <input id="field"><a href="/two">Next</a>
    <script>
      window.postMessage({action:'horizon_open_file',path:'ignored'},'*');
      console.error('fixture-log');
      fetch('/data').then(r=>r.text()).then(t=>document.body.dataset.fetch=t);
    </script></body></html>`);
});
server.listen(0, '127.0.0.1', () => {
  const child = spawn(process.argv[2], ['http://127.0.0.1:' + server.address().port], {
    stdio: 'inherit', timeout: 90000
  });
  child.on('error', err => console.error(err));
  child.on('close', code => {
    process.exitCode = code ?? 1;
    server.close();
    server.closeAllConnections();
  });
});
