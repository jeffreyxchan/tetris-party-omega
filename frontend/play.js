(function () {
  const parts = window.location.pathname.split('/').filter(Boolean);
  const urlParams = new URLSearchParams(window.location.search);
  let roomCode = (parts.length >= 2 && parts[0] === 'play' ? parts[1] : urlParams.get('code') || '').toUpperCase();
  let playerName = urlParams.get('name') || '';
  const isSoloQuick = urlParams.get('solo') === '1';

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
  const targetChips = document.getElementById('targetChips');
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
  let currentTargetMode = 'random';
  let manualTargetId = null;
  let latestChunks = [];
  let calloutTimer = null;
  let wakeLock = null;
  let soloBootstrapped = false;

  const game = new window.TetrisClientGame(1, {
    onPieceLocked: (payload) => {
      sendMsg({ type: 'piece_locked', ...payload });
      sendSnapshot();
    },
    onTopOut: () => {
      sendMsg({ type: 'player_top_out' });
      sendSnapshot();
    },
  });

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

  function connectPlayer(code, name) {
    roomCode = code.toUpperCase();
    playerName = name;
    hudRoom.textContent = roomCode;
    requestWakeLock();

    const tokenKey = `t99_token_${roomCode}`;
    const savedToken = sessionStorage.getItem(tokenKey) || '';
    const qs = new URLSearchParams({
      role: 'player',
      code: roomCode,
      name: playerName,
    });
    if (savedToken) qs.set('token', savedToken);

    ws = new WebSocket(window.T99Config.wsUrl(`/ws?${qs.toString()}`));

    ws.onmessage = (evt) => {
      const msg = JSON.parse(evt.data);
      if (msg.type === 'room_joined') {
        playerId = msg.player_id;
        if (msg.player_token) sessionStorage.setItem(tokenKey, msg.player_token);
        joinView.classList.add('hidden');
        gameView.classList.remove('hidden');
        sizeBoardToStage();
        currentPhase = msg.phase;
        updateModalForPhase(msg.phase, null);

        if (isSoloQuick && !soloBootstrapped) {
          soloBootstrapped = true;
          sendMsg({ type: 'fill_bots' });
          sendMsg({ type: 'start_game' });
        }
      } else if (msg.type === 'error') {
        joinError.textContent = msg.message;
        joinError.classList.remove('hidden');
      } else if (msg.type === 'countdown_tick') {
        currentPhase = 'countdown';
        updateModalForPhase('countdown', { seconds: msg.seconds });
      } else if (msg.type === 'game_started') {
        currentPhase = 'playing';
        latestChunks = [];
        game.reset(msg.seed);
        game.setGravity(msg.gravity_level, msg.gravity_frames);
        playModal.classList.add('hidden');
        sizeBoardToStage();
        sendSnapshot();
      } else if (msg.type === 'player_state') {
        handlePlayerState(msg);
      } else if (msg.type === 'apply_garbage') {
        game.insertGarbage(msg.lines, msg.hole_col);
        if (navigator.vibrate) navigator.vibrate(45);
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
        updateModalForPhase('results', { standings: msg.standings });
      }
    };

    ws.onclose = () => {
      setTimeout(() => {
        if (roomCode && playerName) connectPlayer(roomCode, playerName);
      }, 1500);
    };
  }

  function handlePlayerState(st) {
    currentPhase = st.phase;
    latestChunks = st.pending_chunks || [];
    game.setGravity(st.gravity_level, st.gravity_frames);

    hudAlive.textContent = `${st.alive_count}/${st.total_players}`;
    hudKos.textContent = `KO:${st.kos}`;
    hudBadges.textContent = `+${st.badge_boost_pct}% ★${st.badges}`;
    hudLevel.textContent = `LV${st.gravity_level}`;

    if (st.attacker_count > 0) {
      hudAttacked.textContent = `ATK×${st.attacker_count}`;
      hudAttacked.classList.remove('hidden');
      hudAttacked.classList.add('danger');
    } else {
      hudAttacked.classList.add('hidden');
    }

    currentTargetMode = st.target_mode;
    manualTargetId = st.manual_target_id;
    document.querySelectorAll('.tmode-btn').forEach((btn) => {
      const m = btn.dataset.mode;
      btn.classList.toggle('active', m === currentTargetMode);
      if (m === 'attackers') {
        btn.textContent = st.attacker_count > 0 ? `Attackers (${st.attacker_count})` : 'Attackers';
      }
    });

    renderOpponentChips(st.roster || [], st.resolved_targets || []);

    if (st.phase === 'lobby') {
      updateModalForPhase('lobby', st);
    } else if (st.phase === 'playing' && !st.you_alive) {
      updateModalForPhase('eliminated', st);
    }
  }

  function renderOpponentChips(roster, resolvedTargets) {
    targetChips.innerHTML = '';
    for (const opp of roster) {
      const btn = document.createElement('button');
      btn.className = 'opp-chip';
      if (!opp.alive) btn.classList.add('dead');
      if (opp.targeting_me) btn.classList.add('attacking-me');
      if (resolvedTargets.includes(opp.id)) btn.classList.add('selected');

      const pct = Math.min(100, Math.round((opp.stack_height / 20) * 100));
      const barClass = opp.stack_height >= 15 ? 'crit' : opp.stack_height >= 10 ? 'warn' : '';
      btn.innerHTML = `
        <div class="opp-chip-name">${escapeHtml(opp.name)}</div>
        <div class="opp-bar-bg"><div class="opp-bar-fill ${barClass}" style="width:${pct}%"></div></div>
      `;
      btn.addEventListener('click', () => {
        sendMsg({ type: 'set_target_mode', mode: 'manual', target_id: opp.id });
      });
      targetChips.appendChild(btn);
    }
  }

  function updateModalForPhase(phase, data) {
    modalActions.innerHTML = '';
    if (phase === 'lobby') {
      playModal.classList.remove('hidden');
      const count = data ? data.total_players : 1;
      modalTitle.textContent = `Room ${roomCode} Lobby`;
      modalBody.textContent = `${count}/20 players ready. Start from the TV screen—or fill bots below for quick testing.`;

      const fillBtn = document.createElement('button');
      fillBtn.className = 'btn';
      fillBtn.textContent = 'Fill to 20 with Computer Bots';
      fillBtn.onclick = () => sendMsg({ type: 'fill_bots' });
      modalActions.appendChild(fillBtn);

      const startBtn = document.createElement('button');
      startBtn.className = 'btn btn-primary';
      startBtn.textContent = 'Start Battle Now';
      startBtn.disabled = count < 2;
      startBtn.onclick = () => sendMsg({ type: 'start_game' });
      modalActions.appendChild(startBtn);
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
      const myRow = data.standings.find((s) => s.id === playerId);
      const rank = myRow ? myRow.placement : '-';
      modalTitle.textContent = rank === 1 ? 'Victory Royale! #1' : `Finished #${rank}`;
      modalBody.textContent = myRow
        ? `KOs: ${myRow.kos} • Lines: ${myRow.lines_cleared} • Sent: ${myRow.attacks_sent}`
        : 'Match finished.';
      const againBtn = document.createElement('button');
      againBtn.className = 'btn btn-primary';
      againBtn.textContent = 'Play Again';
      againBtn.onclick = () => sendMsg({ type: 'start_game' });
      modalActions.appendChild(againBtn);
    } else {
      playModal.classList.add('hidden');
    }
  }

  function escapeHtml(s) {
    return String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  }

  joinForm.addEventListener('submit', (e) => {
    e.preventDefault();
    joinError.classList.add('hidden');
    const c = joinCodeInput.value.trim().toUpperCase();
    const n = joinNameInput.value.trim() || 'Player';
    if (c.length < 4) return;
    window.history.replaceState({}, '', window.T99Config.buildPlayUrl(c, { name: n }));
    connectPlayer(c, n);
  });

  if (roomCode && (playerName || isSoloQuick)) {
    connectPlayer(roomCode, playerName || 'You');
  }

  // Target mode buttons
  document.querySelectorAll('.tmode-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      sendMsg({ type: 'set_target_mode', mode: btn.dataset.mode, target_id: null });
    });
  });

  // Ergonomic DAS/ARR touch button binding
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
      fn();
      dasTimer = setTimeout(() => {
        arrTimer = setInterval(fn, 42);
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
    game.softDropping = true;
    game.move(0, -1);
  });
  const endSoft = () => {
    softBtn.classList.remove('pressed');
    game.softDropping = false;
  };
  softBtn.addEventListener('pointerup', endSoft);
  softBtn.addEventListener('pointercancel', endSoft);

  document.getElementById('btnHardDrop').addEventListener('pointerdown', (e) => { e.preventDefault(); game.hardDrop(); });
  document.getElementById('btnRotCW').addEventListener('pointerdown', (e) => { e.preventDefault(); game.rotate(true); });
  document.getElementById('btnRotCCW').addEventListener('pointerdown', (e) => { e.preventDefault(); game.rotate(false); });
  document.getElementById('btnHold').addEventListener('pointerdown', (e) => { e.preventDefault(); game.holdPiece(); });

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
      for (let i = 0; i < Math.abs(steps); i++) {
        game.move(steps > 0 ? 1 : -1, 0);
      }
      lastDragX += steps * stepPx;
      movedOnDrag = true;
    }
    if (dy >= stepPx) {
      game.move(0, -1);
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
      game.rotate(true);
    } else if (totalDy > 48 && dt < 220 && Math.abs(totalDy) > Math.abs(totalDx)) {
      game.hardDrop();
    } else if (totalDy < -44 && dt < 260 && Math.abs(totalDy) > Math.abs(totalDx)) {
      game.holdPiece();
    }
  });

  // Desktop keyboard support for testing & hybrid play
  window.addEventListener('keydown', (e) => {
    if (currentPhase !== 'playing' || !game.alive) return;
    if (e.code === 'ArrowLeft') { e.preventDefault(); game.move(-1, 0); }
    else if (e.code === 'ArrowRight') { e.preventDefault(); game.move(1, 0); }
    else if (e.code === 'ArrowDown') { e.preventDefault(); game.softDropping = true; game.move(0, -1); }
    else if (e.code === 'Space') { e.preventDefault(); if (!e.repeat) game.hardDrop(); }
    else if (e.code === 'ArrowUp' || e.code === 'KeyX') { e.preventDefault(); if (!e.repeat) game.rotate(true); }
    else if (e.code === 'KeyZ') { e.preventDefault(); if (!e.repeat) game.rotate(false); }
    else if (e.code === 'KeyC' || e.code === 'ShiftLeft') { e.preventDefault(); if (!e.repeat) game.holdPiece(); }
    else if (e.key === '1') sendMsg({ type: 'set_target_mode', mode: 'random', target_id: null });
    else if (e.key === '2') sendMsg({ type: 'set_target_mode', mode: 'attackers', target_id: null });
    else if (e.key === '3') sendMsg({ type: 'set_target_mode', mode: 'kos', target_id: null });
    else if (e.key === '4') sendMsg({ type: 'set_target_mode', mode: 'badges', target_id: null });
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
