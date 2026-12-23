// Backend endpoint & URL helpers pointing to the deployed Rust WebSocket backend.
(function (global) {
  const BACKEND_ORIGIN = 'https://tetris-party-omega-1029215148482.us-west1.run.app';

  function getBackendOrigin() {
    return BACKEND_ORIGIN;
  }

  function apiUrl(path) {
    return `${BACKEND_ORIGIN}${path.startsWith('/') ? path : '/' + path}`;
  }

  function wsUrl(pathAndQuery) {
    const u = new URL(BACKEND_ORIGIN);
    const wsProto = u.protocol === 'https:' ? 'wss:' : 'ws:';
    return `${wsProto}//${u.host}${pathAndQuery.startsWith('/') ? pathAndQuery : '/' + pathAndQuery}`;
  }

  function buildJoinUrl(roomCode) {
    const url = new URL('./play.html', window.location.href);
    url.searchParams.set('code', roomCode.toUpperCase());
    return url.toString();
  }

  function buildTvUrl(roomCode, extraParams = {}) {
    const url = new URL('./tv.html', window.location.href);
    if (roomCode) url.searchParams.set('code', roomCode.toUpperCase());
    for (const [k, v] of Object.entries(extraParams)) {
      url.searchParams.set(k, v);
    }
    return url.toString();
  }

  function buildPlayUrl(roomCode, extraParams = {}) {
    const url = new URL('./play.html', window.location.href);
    if (roomCode) url.searchParams.set('code', roomCode.toUpperCase());
    for (const [k, v] of Object.entries(extraParams)) {
      url.searchParams.set(k, v);
    }
    return url.toString();
  }

  function buildHomeUrl() {
    if (/^\/tv\/[^/]+$/.test(window.location.pathname) || /^\/play\/[^/]+$/.test(window.location.pathname)) {
      return new URL('/', window.location.href).toString();
    }
    return new URL('./index.html', window.location.href).toString();
  }

  global.T99Config = {
    getBackendOrigin,
    apiUrl,
    wsUrl,
    buildJoinUrl,
    buildTvUrl,
    buildPlayUrl,
    buildHomeUrl,
  };
})(window);
