// Runs in the page world. No WebKit message handler or JDE API is installed in
// this world. The isolated probe treats these events just like untrusted DOM.
(() => {
  'use strict';
  const dispatch = window.dispatchEvent.bind(window);
  const Event = CustomEvent;
  const stringify = JSON.stringify;
  const now = Date.now;
  let budget = 32, since = now();
  function value(v) {
    if (typeof v === 'string') return v.slice(0, 512);
    if (v === null || ['boolean', 'undefined', 'number', 'bigint'].includes(typeof v)) return String(v).slice(0, 96);
    // Don't stringify objects, enumerate secrets or invoke custom getters.
    return Array.isArray(v) ? '[Array]' : '[' + typeof v + ']';
  }
  for (const level of ['log', 'debug', 'info', 'warn', 'error']) {
    const original = console[level];
    if (typeof original !== 'function') continue;
    try {
      console[level] = function (...args) {
        const result = original.apply(this, args);
        try {
          if (now() - since >= 1000) { budget = 32; since = now(); }
          if (budget-- > 0) {
            const text = args.slice(0, 10).map(value).join(' ').slice(0, 768);
            dispatch(new Event('jde-horizon-console', { detail: stringify({ level, text }) }));
          }
        } catch { /* Diagnostic output must not interrupt the page. */ }
        return result;
      };
    } catch { /* Site locked the console. */ }
  }
})();
