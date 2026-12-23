// Backend endpoint & URL helpers so the static frontend works seamlessly both:
// 1. Hosted on GitHub Pages (connecting cross-origin to a deployed Rust backend)
// 2. Served directly from the Rust server (same-origin)
(function (global) {
  // Optional: set your deployed Cloud Run / Fly.io / VPS backend URL here before pushing to GitHub Pages,
  // e.g. "https://tetris-party-omega-xxxx.a.run.app"
  const DEFAULT_REMOTE_BACKEND = '';

  const STORAGE_KEY = 't99_backend_url';
  const params = new URLSearchParams(window.location.search);

  function normalizeOrigin(raw) {
    if (!raw) return '';
    let s = String(raw).trim();
    if (!s) return '';
    if (!/^https?:\/\//i.test(s)) {
      s = (s.startsWith('localhost') || s.startsWith('127.0.0.1') ? 'http://' : 'https://') + s;
    }
    try {
      const u = new URL(s);
      return u.origin;
    } catch {
      return '';
    }
  }

  // Allow override via ?server=https://... (automatically embedded in TV QR codes)
  const serverParam = params.get('server');
  if (serverParam !== null) {
    const cleaned = normalizeOrigin(serverParam);
    if (cleaned) {
      localStorage.setItem(STORAGE_KEY, cleaned);
    } else if (serverParam === '') {
      localStorage.removeItem(STORAGE_KEY);
    }
  }

  function isGitHubPagesHost() {
    return window.location.hostname.endsWith('.github.io') || window.location.protocol === 'file:';
  }

  function getBackendOrigin() {
    const saved = normalizeOrigin(localStorage.getItem(STORAGE_KEY));
    if (saved) return saved;
    if (DEFAULT_REMOTE_BACKEND) return normalizeOrigin(DEFAULT_REMOTE_BACKEND);
    if (isGitHubPagesHost()) return 'http://localhost:8080';
    return window.location.origin;
  }

  function setBackendOrigin(raw) {
    const cleaned = normalizeOrigin(raw);
    if (cleaned) {
      localStorage.setItem(STORAGE_KEY, cleaned);
    } else {
      localStorage.removeItem(STORAGE_KEY);
    }
    return getBackendOrigin();
  }

  function apiUrl(path) {
    const base = getBackendOrigin();
    return `${base}${path.startsWith('/') ? path : '/' + path}`;
  }

  function wsUrl(pathAndQuery) {
    const base = getBackendOrigin();
    const u = new URL(base);
    const wsProto = u.protocol === 'https:' ? 'wss:' : 'ws:';
    return `${wsProto}//${u.host}${pathAndQuery.startsWith('/') ? pathAndQuery : '/' + pathAndQuery}`;
  }

  function shouldAppendServerParam(backend) {
    const def = normalizeOrigin(DEFAULT_REMOTE_BACKEND);
    return Boolean(backend && backend !== window.location.origin && backend !== def);
  }

  function buildJoinUrl(roomCode) {
    const url = new URL('./play.html', window.location.href);
    url.searchParams.set('code', roomCode.toUpperCase());
    const backend = getBackendOrigin();
    if (shouldAppendServerParam(backend)) {
      url.searchParams.set('server', backend);
    }
    return url.toString();
  }

  function buildTvUrl(roomCode, extraParams = {}) {
    const url = new URL('./tv.html', window.location.href);
    if (roomCode) url.searchParams.set('code', roomCode.toUpperCase());
    const backend = getBackendOrigin();
    if (shouldAppendServerParam(backend)) {
      url.searchParams.set('server', backend);
    }
    for (const [k, v] of Object.entries(extraParams)) {
      url.searchParams.set(k, v);
    }
    return url.toString();
  }

  function buildPlayUrl(roomCode, extraParams = {}) {
    const url = new URL('./play.html', window.location.href);
    if (roomCode) url.searchParams.set('code', roomCode.toUpperCase());
    const backend = getBackendOrigin();
    if (shouldAppendServerParam(backend)) {
      url.searchParams.set('server', backend);
    }
    for (const [k, v] of Object.entries(extraParams)) {
      url.searchParams.set(k, v);
    }
    return url.toString();
  }

  function hasMixedContentRisk() {
    const backend = getBackendOrigin();
    return (
      window.location.protocol === 'https:' &&
      backend.startsWith('http://') &&
      !backend.startsWith('http://localhost') &&
      !backend.startsWith('http://127.0.0.1')
    );
  }

  global.T99Config = {
    getBackendOrigin,
    setBackendOrigin,
    isGitHubPagesHost,
    hasMixedContentRisk,
    apiUrl,
    wsUrl,
    buildJoinUrl,
    buildTvUrl,
    buildPlayUrl,
  };
})(window);
