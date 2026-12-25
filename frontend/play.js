(function () {
  const parts = window.location.pathname.split('/').filter(Boolean);
  const urlParams = new URLSearchParams(window.location.search);
  let roomCode = (parts.length >= 2 && parts[0] === 'play' ? parts[1] : urlParams.get('code') || '').toUpperCase();
  let playerName = urlParams.get('name') || '';

  const joinView = document.getElementById('joinView');
  const gameView = document.getElementById('gameView');
  const joinForm = document.getElementById('joinForm');
  const joinCodeInput = document.getElementById('joinCodeInput');
  const joinNameInput = document.getElementById('joinNameInput');
  const joinError = document.getElementById('joinError');

  const hudAlive = document.getElementById('hudAlive');
  const hudKos = document.getElementById('hudKos');
  const hudBadges = document.getElementById('hudBadges');
  const hudAttacked = document.getElementById('hudAttacked');
  const hudLevel = document.getElementById('hudLevel');
  const hudRoom = document.getElementById('hudRoom');
  const playSoundBtn = document.getElementById('playSoundBtn');
  const hapticsToggleBtn = document.getElementById('hapticsToggleBtn');
  const targetChips = document.getElementById('targetChips');
  const boardShell = document.getElementById('boardShell');
  const boardCanvas = document.getElementById('playerBoardCanvas');
  const meterCanvas = document.getElementById('garbageMeterCanvas');
  const holdCanvas = document.getElementById('holdCanvas');
  const nextCanvas = document.getElementById('nextCanvas');
  const boardCallout = document.getElementById('boardCallout');
  const comboBadge = document.getElementById('comboBadge');
  const b2bBadge = document.getElementById('b2bBadge');

  const playModal = document.getElementById('playModal');
  const modalTitle = document.getElementById('modalTitle');
  const modalBody = document.getElementById('modalBody');
  const modalActions = document.getElementById('modalActions');

  let ws = null;
  let playerId = null;
  let currentPhase = 'lobby';
  let currentRuleset = 'ppt2';
  let latestChunks = [];
  let calloutTimer = null;
  let reconnectTimer = null;
  let shouldReconnect = false;
  let isUnloading = false;
  let wakeLock = null;
  let lastPendingGarbageLines = 0;
  let hadFlashingGarbage = false;

  const audio = window.T99Audio.createAudioEngine({
    defaultEnabled: true,
    storageKey: 't99_play_audio',
  });

  function syncSoundButton() {
    if (!playSoundBtn) return;
    const on = audio.isEnabled();
    playSoundBtn.textContent = on ? '🔊' : '🔇';
    playSoundBtn.classList.toggle('muted', !on);
    playSoundBtn.setAttribute('aria-pressed', on ? 'true' : 'false');
    playSoundBtn.title = on ? 'Mute sound & callouts' : 'Unmute sound & callouts';
  }
  syncSoundButton();

  if (playSoundBtn) {
    playSoundBtn.addEventListener('click', () => {
      const nowOn = audio.toggleEnabled();
      syncSoundButton();
      if (nowOn) audio.sfx.uiConfirm();
    });
  }

  function unlockAudioOnce() {
    if (audio.isEnabled()) {
      audio.unlock();
    }
  }
  window.addEventListener('pointerdown', unlockAudioOnce, { passive: true });
  window.addEventListener('keydown', unlockAudioOnce, { passive: true });

  const HAPTICS_KEY = 't99_haptics_enabled';
  const hapticsSupported = typeof navigator !== 'undefined' && typeof navigator.vibrate === 'function';
  let hapticsEnabled = hapticsSupported;
  if (hapticsSupported) {
    try {
      const savedPref = localStorage.getItem(HAPTICS_KEY);
      if (savedPref === '0') hapticsEnabled = false;
    } catch {}
  }

  function updateHapticsButton() {
    if (!hapticsToggleBtn) return;
    if (!hapticsSupported) {
      hapticsToggleBtn.classList.add('hidden');
      return;
    }
    hapticsToggleBtn.classList.remove('hidden');
    hapticsToggleBtn.textContent = hapticsEnabled ? 'VIB:ON' : 'VIB:OFF';
    hapticsToggleBtn.classList.toggle('active', hapticsEnabled);
  }

  function vibrate(pattern) {
    if (!hapticsSupported || !hapticsEnabled) return;
    try {
      navigator.vibrate(pattern);
    } catch {}
  }

  if (hapticsToggleBtn) {
    updateHapticsButton();
    hapticsToggleBtn.addEventListener('click', () => {
      hapticsEnabled = !hapticsEnabled;
      try { localStorage.setItem(HAPTICS_KEY, hapticsEnabled ? '1' : '0'); } catch {}
      updateHapticsButton();
      if (hapticsEnabled) vibrate(15);
    });
  }

  function triggerBoardShake(level) {
    if (!boardShell) return;
    boardShell.classList.remove('shake-sm', 'shake-md', 'shake-lg');
    // Force reflow so rapid consecutive clears re-trigger the animation cleanly
    void boardShell.offsetWidth;
    if (level === 'lg') boardShell.classList.add('shake-lg');
    else if (level === 'md') boardShell.classList.add('shake-md');
    else if (level === 'sm') boardShell.classList.add('shake-sm');
  }

  function playClearFeedback(payload) {
    const kind = payload.clear_kind;
    if (!kind || kind === 'none') return;

    const combo = Number(payload.combo) || 0;
    const isDifficult = kind === 'tetris' || kind.startsWith('t_spin');
    const isB2b = Boolean(payload.was_b2b) && isDifficult;
    const comboBoost = Math.min(28, combo >= 2 ? (combo - 1) * 6 : 0);
    const b2bBoost = isB2b ? 14 : 0;

    if (payload.perfect_clear) {
      vibrate([55, 24, 55, 24, 110]);
      triggerBoardShake('lg');
      return;
    }

    if (kind === 't_spin_triple') {
      vibrate([50, 22, 50, 22, 95 + b2bBoost]);
      triggerBoardShake('lg');
    } else if (kind === 'tetris' || kind === 't_spin_double') {
      vibrate([44 + b2bBoost, 24, 72 + comboBoost]);
      triggerBoardShake('lg');
    } else if (kind === 'triple') {
      vibrate([30, 22, 46 + comboBoost]);
      triggerBoardShake('md');
    } else if (kind === 'double' || kind === 't_spin_mini_double' || kind === 't_spin_single') {
      if (combo >= 2 || kind === 't_spin_single') {
        vibrate([24, 18, 28 + comboBoost]);
      } else {
        vibrate(26);
      }
      triggerBoardShake('sm');
    } else {
      // Single / Mini T-Spin Single
      if (combo >= 2) {
        vibrate([16, 16, 20 + comboBoost]);
        triggerBoardShake('sm');
      } else {
        vibrate(14);
      }
    }
  }

  const SESSION_TTL_MS = 6 * 60 * 60 * 1000;

  function sessionKey(code) {
    return `t99_session_${code.toUpperCase()}`;
  }

  function legacyTokenKey(code) {
    return `t99_token_${code.toUpperCase()}`;
  }

  function loadSavedSession(code) {
    if (!code) return null;
    const key = sessionKey(code);
    for (const store of [localStorage, sessionStorage]) {
      try {
        const raw = store.getItem(key);
        if (raw) {
          const parsed = JSON.parse(raw);
          if (parsed && parsed.token && (!parsed.savedAt || Date.now() - parsed.savedAt < SESSION_TTL_MS)) {
            return parsed;
          }
        }
      } catch {}
    }
    try {
      const legacy = sessionStorage.getItem(legacyTokenKey(code));
      if (legacy) return { token: legacy, name: '' };
    } catch {}
    return null;
  }

  function saveSession(code, token, name) {
    if (!code || !token) return;
    const payload = JSON.stringify({ token, name: name || '', savedAt: Date.now() });
    const key = sessionKey(code);
    try { localStorage.setItem(key, payload); } catch {}
    try { sessionStorage.setItem(key, payload); } catch {}
  }

  function clearSession(code) {
    if (!code) return;
    const key = sessionKey(code);
    const oldKey = legacyTokenKey(code);
    try { localStorage.removeItem(key); } catch {}
    try { sessionStorage.removeItem(key); } catch {}
    try { sessionStorage.removeItem(oldKey); } catch {}
  }

  const game = new window.TetrisClientGame(1, {
    onMove: () => audio.sfx.move(),
    onSoftDrop: () => audio.sfx.softDrop(),
    onRotate: (cw) => audio.sfx.rotate(cw),
    onHold: () => audio.sfx.hold(),
    onHardDrop: () => audio.sfx.hardDrop(),
    onLock: () => audio.sfx.lock(),
    onPieceLocked: (payload) => {
      if (payload.clear_kind && payload.clear_kind !== 'none') {
        audio.sfx.lineClear(payload.clear_kind, payload.combo, payload.was_b2b, payload.perfect_clear);
        audio.speakClear(payload.clear_kind, {
          b2b: payload.was_b2b,
          perfectClear: payload.perfect_clear,
          combo: payload.combo,
        });
      }
      playClearFeedback(payload);
      sendMsg({ type: 'piece_locked', ...payload });
      sendSnapshot();
    },
    onTopOut: () => {
      audio.sfx.topOut();
      vibrate([80, 40, 120]);
      sendMsg({ type: 'player_top_out' });
      sendSnapshot();
    },
  });

  if (roomCode && !playerName) {
    const saved = loadSavedSession(roomCode);
    if (saved && saved.name) {
      playerName = saved.name;
    }
  }
  if (roomCode) joinCodeInput.value = roomCode;
  if (playerName) joinNameInput.value = playerName;

  async function requestWakeLock() {
    try {
      if ('wakeLock' in navigator && !wakeLock) {
        wakeLock = await navigator.wakeLock.request('screen');
      }
    } catch {}
  }

  function showCallout(text) {
    if (!text) return;
    boardCallout.textContent = text;
    boardCallout.classList.add('visible');
    clearTimeout(calloutTimer);
    calloutTimer = setTimeout(() => boardCallout.classList.remove('visible'), 1100);
  }

  function sendMsg(msg) {
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify(msg));
    }
  }

  function sendSnapshot() {
    if (currentPhase !== 'playing' || !game.alive) return;
    sendMsg({
      type: 'player_snapshot',
      board: game.snapshot200(),
      stack_height: game.stackHeight(),
      hold_piece: game.hold ? window.TETRIS_PIECE_IDS[game.hold] : null,
      next_pieces: game.bag.peek(6).map((k) => window.TETRIS_PIECE_IDS[k]),
      b2b: game.b2b,
      combo: game.combo === null ? 0 : game.combo,
    });
  }

  function sizeBoardToStage() {
    const stage = boardCanvas.closest('.play-stage');
    if (!stage || gameView.classList.contains('hidden')) return;
    const availH = Math.max(220, stage.clientHeight - 14);
    const availW = Math.max(110, stage.clientWidth - 145);
    const cell = Math.max(11, Math.floor(Math.min(availH / 20, availW / 10)));
    boardCanvas.width = cell * 10;
    boardCanvas.height = cell * 20;
    meterCanvas.height = cell * 20;
  }

  window.addEventListener('resize', sizeBoardToStage);

  function showJoinScreen(errorMessage) {
    playModal.classList.add('hidden');
    gameView.classList.add('hidden');
    joinView.classList.remove('hidden');
    if (errorMessage) {
      joinError.textContent = errorMessage;
      joinError.classList.remove('hidden');
    } else {
      joinError.classList.add('hidden');
    }
  }

  function showClosedModal(message) {
    shouldReconnect = false;
    playModal.classList.remove('hidden');
    modalTitle.textContent = 'Lobby Closed';
    modalBody.textContent = message || 'This lobby was closed.';
    modalActions.innerHTML = '';
    const homeLink = document.createElement('a');
    homeLink.className = 'btn btn-primary';
    homeLink.href = window.T99Config.buildHomeUrl ? window.T99Config.buildHomeUrl() : './index.html';
    homeLink.textContent = 'Back to Home';
    modalActions.appendChild(homeLink);
  }

  function connectPlayer(code, name) {
    clearTimeout(reconnectTimer);
    reconnectTimer = null;

    if (ws) {
      const oldWs = ws;
      ws = null;
      oldWs.onclose = null;
      oldWs.onmessage = null;
      try { oldWs.close(); } catch {}
    }

    roomCode = code.toUpperCase();
    playerName = name;
    hudRoom.textContent = roomCode;
    joinCodeInput.value = roomCode;
    joinNameInput.value = playerName;
    requestWakeLock();

    const saved = loadSavedSession(roomCode);
    const savedToken = saved ? saved.token : '';
    const qs = new URLSearchParams({
      role: 'player',
      code: roomCode,
      name: playerName,
    });
    if (savedToken) qs.set('token', savedToken);

    const socket = new WebSocket(window.T99Config.wsUrl(`/ws?${qs.toString()}`));
    ws = socket;
    let receivedTerminal = false;

    socket.onmessage = (evt) => {
      if (ws !== socket) return;
      const msg = JSON.parse(evt.data);
      if (msg.type === 'room_joined') {
        playerId = msg.player_id;
        shouldReconnect = true;
        if (msg.ruleset) currentRuleset = msg.ruleset;
        if (msg.player_token) saveSession(roomCode, msg.player_token, playerName);
        window.history.replaceState({}, '', window.T99Config.buildPlayUrl(roomCode, { name: playerName }));
        joinError.classList.add('hidden');
        joinView.classList.add('hidden');
        gameView.classList.remove('hidden');
        sizeBoardToStage();
        currentPhase = msg.phase;
        updateModalForPhase(msg.phase, null);
      } else if (msg.type === 'room_closed') {
        receivedTerminal = true;
        shouldReconnect = false;
        playerId = null;
        clearSession(roomCode);
        showClosedModal(msg.message);
      } else if (msg.type === 'kicked') {
        receivedTerminal = true;
        shouldReconnect = false;
        playerId = null;
        clearSession(roomCode);
        window.history.replaceState({}, '', window.T99Config.buildJoinUrl(roomCode));
        showJoinScreen(msg.message || 'You were removed from the lobby. You can re-enter below.');
      } else if (msg.type === 'error') {
        receivedTerminal = true;
        shouldReconnect = false;
        if (msg.message && msg.message.toLowerCase().includes('not found')) {
          clearSession(roomCode);
        }
        showJoinScreen(msg.message);
      } else if (msg.type === 'countdown_tick') {
        currentPhase = 'countdown';
        audio.sfx.countdownTick(msg.seconds);
        updateModalForPhase('countdown', { seconds: msg.seconds });
      } else if (msg.type === 'game_started') {
        currentPhase = 'playing';
        if (msg.ruleset) currentRuleset = msg.ruleset;
        latestChunks = [];
        lastPendingGarbageLines = 0;
        hadFlashingGarbage = false;
        game.reset(msg.seed);
        game.setGravity(msg.gravity_level, msg.gravity_frames);
        playModal.classList.add('hidden');
        sizeBoardToStage();
        audio.sfx.matchStart();
        sendSnapshot();
      } else if (msg.type === 'player_state') {
        handlePlayerState(msg);
      } else if (msg.type === 'apply_garbage') {
        audio.sfx.garbageGrunt(msg.lines);
        game.insertGarbage(msg.lines, msg.hole_col, msg.hole_cols);
        vibrate(msg.lines >= 4 ? [40, 24, 65] : [35, 20, 35]);
        triggerBoardShake(msg.lines >= 4 ? 'md' : 'sm');
        sendSnapshot();
      } else if (msg.type === 'attack_feedback') {
        const parts = [];
        if (msg.b2b) parts.push('B2B');
        if (msg.clear_label) parts.push(msg.clear_label);
        if (msg.combo >= 1) parts.push(`${msg.combo} COMBO`);
        if (msg.sent > 0) parts.push(`SENT ${msg.sent}`);
        else if (msg.canceled > 0) parts.push(`DEFEND ${msg.canceled}`);
        showCallout(parts.join(' • '));
      } else if (msg.type === 'match_results') {
        currentPhase = 'results';
        const myRow = msg.standings ? msg.standings.find((s) => s.id === playerId) : null;
        if (myRow && myRow.placement === 1) {
          audio.sfx.victory();
          audio.speakImmediate('Victory Royale!', { rate: 1.08, pitch: 1.15 });
        }
        updateModalForPhase('results', { standings: msg.standings });
      }
    };

    socket.onclose = () => {
      if (ws !== socket) return;
      ws = null;
      if (!receivedTerminal && !isUnloading && roomCode && playerName && (shouldReconnect || !playerId)) {
        reconnectTimer = setTimeout(() => {
          if (!isUnloading && roomCode && playerName) {
            connectPlayer(roomCode, playerName);
          }
        }, 1200);
      }
    };
  }

  window.addEventListener('pagehide', () => {
    isUnloading = true;
    clearTimeout(reconnectTimer);
    if (ws) {
      try { ws.close(); } catch {}
    }
  });

  window.addEventListener('pageshow', () => {
    isUnloading = false;
    if (shouldReconnect && roomCode && playerName && (!ws || ws.readyState === WebSocket.CLOSED)) {
      connectPlayer(roomCode, playerName);
    }
  });

  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible' && shouldReconnect && !isUnloading && roomCode && playerName) {
      if (!ws || ws.readyState === WebSocket.CLOSED) {
        connectPlayer(roomCode, playerName);
      }
    }
  });

  function handlePlayerState(st) {
    currentPhase = st.phase;
    if (st.ruleset) currentRuleset = st.ruleset;
    latestChunks = st.pending_chunks || [];
    game.setGravity(st.gravity_level, st.gravity_frames);

    if (st.phase === 'playing' && st.you_alive) {
      const totalPending = latestChunks.reduce((sum, ch) => sum + (ch.lines || 0), 0);
      const isFlashing = latestChunks.some((ch) => ch.stage === 'flashing' || ch.stage === 'ready');
      if (totalPending - lastPendingGarbageLines >= 4 || (isFlashing && !hadFlashingGarbage && totalPending >= 3)) {
        audio.sfx.garbageWarning(totalPending);
      }
      lastPendingGarbageLines = totalPending;
      hadFlashingGarbage = isFlashing;
    } else {
      lastPendingGarbageLines = 0;
      hadFlashingGarbage = false;
    }

    hudAlive.textContent = `${st.alive_count}/${st.total_players}`;
    hudKos.textContent = `KO:${st.kos}`;
    if (currentRuleset === 'tetris99') {
      hudBadges.textContent = `+${st.badge_boost_pct}% ★${st.badges}`;
      hudBadges.classList.remove('hidden');
    } else {
      hudBadges.classList.add('hidden');
    }
    hudLevel.textContent = `LV${st.gravity_level}`;

    if (st.attacker_count > 0) {
      hudAttacked.textContent = `ATK×${st.attacker_count}`;
      hudAttacked.classList.remove('hidden');
      hudAttacked.classList.add('danger');
    } else {
      hudAttacked.classList.add('hidden');
    }

    renderOpponentChips(st.roster || [], st.resolved_targets || []);

    if (st.phase === 'lobby') {
      updateModalForPhase('lobby', st);
    } else if (st.phase === 'playing' && !st.you_alive) {
      updateModalForPhase('eliminated', st);
    }
  }

  const chipElements = new Map();

  function renderOpponentChips(roster, resolvedTargets) {
    const activeIds = new Set();
    for (const opp of roster) {
      activeIds.add(opp.id);
      let entry = chipElements.get(opp.id);
      if (!entry) {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'opp-chip';
        const nameEl = document.createElement('div');
        nameEl.className = 'opp-chip-name';
        const barBg = document.createElement('div');
        barBg.className = 'opp-bar-bg';
        const barFill = document.createElement('div');
        barFill.className = 'opp-bar-fill';
        barBg.appendChild(barFill);
        btn.appendChild(nameEl);
        btn.appendChild(barBg);

        btn.addEventListener('click', () => {
          if (btn.classList.contains('dead')) return;
          vibrate(10);
          for (const item of chipElements.values()) {
            item.btn.classList.remove('selected');
          }
          btn.classList.add('selected');
          sendMsg({ type: 'set_target_mode', mode: 'manual', target_id: opp.id });
        });

        entry = { btn, nameEl, barFill };
        chipElements.set(opp.id, entry);
        targetChips.appendChild(btn);
      }

      const { btn, nameEl, barFill } = entry;
      if (nameEl.textContent !== opp.name) {
        nameEl.textContent = opp.name;
      }
      btn.classList.toggle('dead', !opp.alive);
      btn.classList.toggle('attacking-me', Boolean(opp.targeting_me));
      btn.classList.toggle('selected', resolvedTargets.includes(opp.id));

      const pct = Math.min(100, Math.round((opp.stack_height / 20) * 100));
      barFill.style.width = `${pct}%`;
      barFill.className = `opp-bar-fill${opp.stack_height >= 15 ? ' crit' : opp.stack_height >= 10 ? ' warn' : ''}`;
    }

    for (const [id, entry] of chipElements.entries()) {
      if (!activeIds.has(id)) {
        entry.btn.remove();
        chipElements.delete(id);
      }
    }
  }

  function updateModalForPhase(phase, data) {
    modalActions.innerHTML = '';
    if (phase === 'lobby') {
      playModal.classList.remove('hidden');
      const count = data ? data.total_players : 1;
      const modeName = currentRuleset === 'tetris99' ? 'Tetris 99' : 'Puyo Puyo Tetris 2';
      modalTitle.textContent = `Room ${roomCode} Lobby`;
      modalBody.textContent = `${count}/20 players ready (${modeName} rules). Waiting for the TV host to start the battle...`;
    } else if (phase === 'countdown') {
      playModal.classList.remove('hidden');
      modalTitle.textContent = `Starting in ${data.seconds}...`;
      modalBody.textContent = 'Get ready!';
    } else if (phase === 'eliminated') {
      playModal.classList.remove('hidden');
      modalTitle.textContent = `K.O. — #${data.placement}`;
      modalBody.textContent = `Watch the remaining ${data.alive_count} survivors battle it out on the TV screen!`;
    } else if (phase === 'results') {
      playModal.classList.remove('hidden');
      const myRow = data && data.standings ? data.standings.find((s) => s.id === playerId) : null;
      const rank = myRow ? myRow.placement : '-';
      modalTitle.textContent = rank === 1 ? 'Victory Royale! #1' : `Finished #${rank}`;
      modalBody.textContent = myRow
        ? `KOs: ${myRow.kos} • Lines: ${myRow.lines_cleared} • Sent: ${myRow.attacks_sent}. Waiting for the TV host to start the next match.`
        : 'Match finished. Waiting for the TV host to start the next match.';
    } else {
      playModal.classList.add('hidden');
    }
  }

  joinForm.addEventListener('submit', (e) => {
    e.preventDefault();
    unlockAudioOnce();
    joinError.classList.add('hidden');
    const c = joinCodeInput.value.trim().toUpperCase();
    const n = joinNameInput.value.trim() || 'Player';
    if (c.length < 4) return;
    window.history.replaceState({}, '', window.T99Config.buildPlayUrl(c, { name: n }));
    connectPlayer(c, n);
  });

  if (roomCode && playerName) {
    connectPlayer(roomCode, playerName);
  }

  // Ergonomic DAS/ARR touch button binding with crisp mobile haptics
  function bindRepeatable(el, fn) {
    let dasTimer = null;
    let arrTimer = null;
    const stop = () => {
      clearTimeout(dasTimer);
      clearInterval(arrTimer);
      el.classList.remove('pressed');
    };
    el.addEventListener('pointerdown', (e) => {
      e.preventDefault();
      el.setPointerCapture(e.pointerId);
      el.classList.add('pressed');
      vibrate(10);
      fn();
      dasTimer = setTimeout(() => {
        arrTimer = setInterval(() => {
          if (fn()) vibrate(5);
        }, 42);
      }, 145);
    });
    el.addEventListener('pointerup', stop);
    el.addEventListener('pointercancel', stop);
  }

  bindRepeatable(document.getElementById('btnLeft'), () => game.move(-1, 0));
  bindRepeatable(document.getElementById('btnRight'), () => game.move(1, 0));

  const softBtn = document.getElementById('btnSoftDrop');
  softBtn.addEventListener('pointerdown', (e) => {
    e.preventDefault();
    softBtn.setPointerCapture(e.pointerId);
    softBtn.classList.add('pressed');
    vibrate(8);
    game.softDropping = true;
    game.move(0, -1, { isSoftDrop: true });
  });
  const endSoft = () => {
    softBtn.classList.remove('pressed');
    game.softDropping = false;
  };
  softBtn.addEventListener('pointerup', endSoft);
  softBtn.addEventListener('pointercancel', endSoft);

  document.getElementById('btnHardDrop').addEventListener('pointerdown', (e) => {
    e.preventDefault();
    vibrate(16);
    game.hardDrop();
  });
  document.getElementById('btnRotCW').addEventListener('pointerdown', (e) => {
    e.preventDefault();
    vibrate(10);
    game.rotate(true);
  });
  document.getElementById('btnRotCCW').addEventListener('pointerdown', (e) => {
    e.preventDefault();
    vibrate(10);
    game.rotate(false);
  });
  document.getElementById('btnHold').addEventListener('pointerdown', (e) => {
    e.preventDefault();
    vibrate(12);
    game.holdPiece();
  });

  // Board canvas swipe & tap gestures for one-thumb mobile play
  let touchStart = null;
  let lastDragX = 0;
  let lastDragY = 0;
  let movedOnDrag = false;
  boardCanvas.addEventListener('pointerdown', (e) => {
    e.preventDefault();
    boardCanvas.setPointerCapture(e.pointerId);
    touchStart = { x: e.clientX, y: e.clientY, t: performance.now() };
    lastDragX = e.clientX;
    lastDragY = e.clientY;
    movedOnDrag = false;
  });
  boardCanvas.addEventListener('pointermove', (e) => {
    if (!touchStart || currentPhase !== 'playing') return;
    const dx = e.clientX - lastDragX;
    const dy = e.clientY - lastDragY;
    const stepPx = Math.max(18, boardCanvas.width / 10);
    if (Math.abs(dx) >= stepPx) {
      const steps = Math.trunc(dx / stepPx);
      let moved = false;
      for (let i = 0; i < Math.abs(steps); i++) {
        if (game.move(steps > 0 ? 1 : -1, 0)) moved = true;
      }
      if (moved) vibrate(6);
      lastDragX += steps * stepPx;
      movedOnDrag = true;
    }
    if (dy >= stepPx) {
      if (game.move(0, -1, { isSoftDrop: true })) vibrate(5);
      lastDragY += stepPx;
      movedOnDrag = true;
    }
  });
  boardCanvas.addEventListener('pointerup', (e) => {
    if (!touchStart) return;
    const totalDx = e.clientX - touchStart.x;
    const totalDy = e.clientY - touchStart.y;
    const dt = performance.now() - touchStart.t;
    touchStart = null;

    if (currentPhase !== 'playing') return;
    if (!movedOnDrag && Math.hypot(totalDx, totalDy) < 12 && dt < 240) {
      vibrate(10);
      game.rotate(true);
    } else if (totalDy > 48 && dt < 220 && Math.abs(totalDy) > Math.abs(totalDx)) {
      vibrate(16);
      game.hardDrop();
    } else if (totalDy < -44 && dt < 260 && Math.abs(totalDy) > Math.abs(totalDx)) {
      vibrate(12);
      game.holdPiece();
    }
  });

  // Desktop keyboard support for testing & hybrid play
  window.addEventListener('keydown', (e) => {
    if (currentPhase !== 'playing' || !game.alive) return;
    if (e.code === 'ArrowLeft') { e.preventDefault(); game.move(-1, 0); }
    else if (e.code === 'ArrowRight') { e.preventDefault(); game.move(1, 0); }
    else if (e.code === 'ArrowDown') { e.preventDefault(); game.softDropping = true; game.move(0, -1, { isSoftDrop: true }); }
    else if (e.code === 'Space') { e.preventDefault(); if (!e.repeat) game.hardDrop(); }
    else if (e.code === 'ArrowUp' || e.code === 'KeyX') { e.preventDefault(); if (!e.repeat) game.rotate(true); }
    else if (e.code === 'KeyZ') { e.preventDefault(); if (!e.repeat) game.rotate(false); }
    else if (e.code === 'KeyC' || e.code === 'ShiftLeft') { e.preventDefault(); if (!e.repeat) game.holdPiece(); }
  });
  window.addEventListener('keyup', (e) => {
    if (e.code === 'ArrowDown') game.softDropping = false;
  });

  function drawGarbageMeter(now) {
    const ctx = meterCanvas.getContext('2d');
    const w = meterCanvas.width;
    const h = meterCanvas.height;
    ctx.fillStyle = '#090b0f';
    ctx.fillRect(0, 0, w, h);

    const rowH = h / 20;
    let yCursor = h;
    for (const ch of latestChunks) {
      const chH = ch.lines * rowH;
      yCursor -= chH;
      let col = '#64748b';
      if (ch.stage === 'yellow') col = '#facc15';
      else if (ch.stage === 'red') col = '#ef4444';
      else if (ch.stage === 'flashing' || ch.stage === 'ready') {
        col = Math.floor(now / 90) % 2 === 0 ? '#ffffff' : '#ef4444';
      }
      ctx.fillStyle = col;
      ctx.fillRect(1, Math.max(0, yCursor) + 1, w - 2, Math.max(2, chH - 2));
    }
  }

  function drawPreviews() {
    const hctx = holdCanvas.getContext('2d');
    hctx.clearRect(0, 0, holdCanvas.width, holdCanvas.height);
    if (game.hold) game.drawMiniPiece(hctx, game.hold, holdCanvas.width / 2, holdCanvas.height / 2, 10);

    const nctx = nextCanvas.getContext('2d');
    nctx.clearRect(0, 0, nextCanvas.width, nextCanvas.height);
    const nexts = game.bag.peek(6);
    nexts.forEach((k, i) => {
      game.drawMiniPiece(nctx, k, nextCanvas.width / 2, 18 + i * 30, 8);
    });
  }

  let lastFrame = performance.now();
  let lastSnapshotSent = 0;

  function loop(now) {
    requestAnimationFrame(loop);
    const dt = Math.min(100, now - lastFrame);
    lastFrame = now;

    if (currentPhase === 'playing') {
      game.step(dt);
      game.drawBoard(boardCanvas);
      drawGarbageMeter(now);
      drawPreviews();
      comboBadge.textContent = game.combo !== null && game.combo >= 1 ? `${game.combo} COMBO` : '';
      b2bBadge.textContent = game.b2b ? 'B2B READY' : '';

      if (now - lastSnapshotSent >= 100) {
        lastSnapshotSent = now;
        sendSnapshot();
      }
    }
  }
  requestAnimationFrame(loop);
})();
