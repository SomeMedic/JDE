// The workbench supplies this bridge to pinned built-ins only. It never gives
// a page access to a peer's private handle or another acquireVsCodeApi call.
(() => {
  'use strict';
  let api;
  Object.defineProperty(window, 'jdeLinks', {value: Object.freeze({
    bind(host, receive) {
      if (api || !host || typeof receive !== 'function') return;
      api = host;
      window.addEventListener('message', ({data}) => {
        if (data?.kind === 'jde_link') receive(data);
      });
      api.postMessage({action: 'jde_links_ready'});
    },
    send(target, type, data) {
      if (!api) return false;
      api.postMessage({action: 'jde_link', target, type, data});
      return true;
    }
  })});
})();
