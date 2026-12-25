(function () {
  const PIECE_COLORS = {
    0: null,
    1: '#22d3ee', // I
    2: '#facc15', // O
    3: '#e879f9', // T
    4: '#4ade80', // S
    5: '#f87171', // Z
    6: '#60a5fa', // J
    7: '#fb923c', // L
    8: '#64748b', // Garbage
  };

  const parts = window.location.pathname.split('/').filter(Boolean);
  const urlParams = new URLSearchParams(window.location.search);
  let roomCode = (urlParams.get('code') || (parts.length >= 2 && parts[0] === 'tv' ? parts[1] : '')).toUpperCase();
  const autoFill = urlParams.get('fill') === '1';

  const topRoomCode = document.getElementById('topRoomCode');
  const lobbyCodeBig = document.getElementById('lobbyCodeBig');
  const lobbyJoinUrl = document.getElementById('lobbyJoinUrl');
  const aliveStat = document.getElementById('aliveStat');
  const gravityStat = document.getElementById('gravityStat');
  const rulesetStat = document.getElementById('rulesetStat');
  const lobbyOverlay = document.getElementById('lobbyOverlay');
  const countdownOverlay = document.getElementById('countdownOverlay');
  const countdownNumber = document.getElementById('countdownNumber');
  const resultsOverlay = document.getElementById('resultsOverlay');
  const closedOverlay = document.getElementById('closedOverlay');
  const closedMessage = document.getElementById('closedMessage');
  const authOverlay = document.getElementById('authOverlay');
  const authMessage = document.getElementById('authMessage');
  const tvAuthForm = document.getElementById('tvAuthForm');
  const tvAuthPasswordInput = document.getElementById('tvAuthPasswordInput');
  const tvAuthError = document.getElementById('tvAuthError');
  const lobbySlots = document.getElementById('lobbySlots');
  const lobbyCount = document.getElementById('lobbyCount');
  const ruleSetSelect = document.getElementById('ruleSetSelect');
  const botDiffSelect = document.getElementById('botDiffSelect');
  const startMatchBtn = document.getElementById('startMatchBtn');
  const backLobbyBtn = document.getElementById('backLobbyBtn');
  const koList = document.getElementById('koList');
  const resultsBody = document.getElementById('resultsBody');
  const winnerHeading = document.getElementById('winnerHeading');
  const qrCanvas = document.getElementById('qrCanvas');
  const arenaCanvas = document.getElementById('tvArenaCanvas');
  const ctx = arenaCanvas.getContext('2d');

  const soundToggleBtn = document.getElementById('soundToggleBtn');
  const voiceToggleBtn = document.getElementById('voiceToggleBtn');

  let ws = null;
  let shouldReconnect = true;
  let latestState = null;
  let boardRects = new Map();
  let activeAnimations = [];
  let lastCountdown = null;
  let lastPhase = null;
  let seededInitialState = false;
  let announcedWinner = false;
  let lastGlobalDangerAt = 0;
  let phraseCounter = 0;

  const announcedKoIds = new Set();
  const prevAliveIds = new Set();
  const dangerState = new Map();
  const announcedMilestones = new Set();

  const audio = window.T99Audio.createAudioEngine({
    defaultEnabled: false,
    voiceDefaultEnabled: true,
    voiceStorageKey: 't99_tv_voice',
  });
  const announcer = audio.createAnnouncer();

  function syncAudioButtons() {
    const on = audio.isEnabled();
    const voiceOn = audio.isVoiceEnabled();
    if (soundToggleBtn) {
      soundToggleBtn.textContent = on ? 'Audio: ON' : 'Audio: OFF';
      soundToggleBtn.setAttribute('aria-pressed', on ? 'true' : 'false');
    }
    if (voiceToggleBtn) {
      voiceToggleBtn.textContent = voiceOn ? 'Voice: ON' : 'Voice: OFF';
      voiceToggleBtn.setAttribute('aria-pressed', voiceOn ? 'true' : 'false');
      voiceToggleBtn.style.opacity = on ? '1' : '0.55';
    }
  }
  syncAudioButtons();

  soundToggleBtn.addEventListener('click', () => {
    const nowOn = audio.toggleEnabled();
    syncAudioButtons();
    if (nowOn) {
      audio.sfx.uiConfirm();
      if (audio.isVoiceEnabled()) {
        announcer.enqueue('Audio ready!', { priority: 2, rate: 1.14, pitch: 1.06 });
      }
    } else {
      announcer.reset();
    }
  });

  if (voiceToggleBtn) {
    voiceToggleBtn.addEventListener('click', () => {
      const voiceOn = audio.toggleVoice();
      if (voiceOn && !audio.isEnabled()) {
        audio.setEnabled(true);
      }
      syncAudioButtons();
      if (voiceOn && audio.isEnabled()) {
        audio.sfx.uiConfirm();
        announcer.enqueue('Announcer on!', { priority: 2, rate: 1.14, pitch: 1.06 });
      } else {
        announcer.reset();
      }
    });
  }

  function resetMatchAudioTracking(players = []) {
    announcedKoIds.clear();
    prevAliveIds.clear();
    dangerState.clear();
    announcedMilestones.clear();
    announcedWinner = false;
    lastGlobalDangerAt = 0;
    announcer.reset();
    for (const p of players) {
      if (p.alive) prevAliveIds.add(p.id);
    }
  }

  function pickTemplate(list) {
    const item = list[phraseCounter % list.length];
    phraseCounter++;
    return item;
  }

  function buildKoAnnouncement(newKos, state) {
    let text = '';
    if (newKos.length === 1) {
      const k = newKos[0];
      if (k.killer_name) {
        text = pickTemplate([
          `${k.killer_name} knocked out ${k.victim_name}!`,
          `${k.victim_name} eliminated by ${k.killer_name}!`,
          `${k.killer_name} takes out ${k.victim_name}!`,
        ]);
      } else {
        text = pickTemplate([
          `${k.victim_name} topped out!`,
          `${k.victim_name} is out!`,
        ]);
      }
    } else if (newKos.length === 2) {
      text = `Double knockout! ${newKos[0].victim_name} and ${newKos[1].victim_name} are out!`;
    } else {
      text = `Multi knockout! ${newKos.length} players eliminated!`;
    }

    if (state.total_players >= 3 && state.alive_count === 2 && !announcedMilestones.has(2)) {
      announcedMilestones.add(2);
      text += ' Down to the final two!';
    } else if (state.total_players >= 5 && state.alive_count === 3 && !announcedMilestones.has(3)) {
      announcedMilestones.add(3);
      text += ' Three left!';
    } else if (state.total_players >= 8 && state.alive_count === 5 && !announcedMilestones.has(5)) {
      announcedMilestones.add(5);
      text += ' Five players left!';
    }
    return text;
  }

  function checkDangerAnnouncements(state) {
    if (state.phase !== 'playing' || state.alive_count <= 1) return;
    const now = performance.now();
    const candidates = [];

    for (const p of state.players) {
      if (!p.alive) {
        dangerState.delete(p.id);
        continue;
      }
      const stack = p.stack_height || 0;
      const pending = p.pending_garbage || 0;
      const effective = stack + pending;
      const isCritical = stack >= 16 || effective >= 18;
      const isRecovered = stack <= 12 && effective <= 14;

      let entry = dangerState.get(p.id);
      if (!entry) {
        entry = { inDanger: false, lastWarnedAt: 0 };
        dangerState.set(p.id, entry);
      }

      if (isRecovered) {
        entry.inDanger = false;
      } else if (isCritical) {
        const sinceWarn = now - entry.lastWarnedAt;
        const canRewarn = (!entry.inDanger && sinceWarn >= 12000) || sinceWarn >= 22000;
        if (canRewarn) {
          candidates.push({ player: p, entry, effective });
        }
      }
    }

    if (!candidates.length || now - lastGlobalDangerAt < 5500) return;

    // Prefer human players first, then highest combined danger
    candidates.sort((a, b) => {
      if (a.player.is_bot !== b.player.is_bot) return a.player.is_bot ? 1 : -1;
      return b.effective - a.effective;
    });

    const chosen = candidates[0];
    chosen.entry.inDanger = true;
    chosen.entry.lastWarnedAt = now;
    lastGlobalDangerAt = now;

    audio.sfx.dangerAlert();
    const name = chosen.player.name;
    const line = pickTemplate([
      `Watch out, ${name} is close to topping out!`,
      `${name} is in big trouble!`,
      `${name} is right near the top!`,
      `Danger for ${name}!`,
    ]);
    announcer.enqueue(line, { priority: 1, rate: 1.15, pitch: 1.1 });
  }

  document.getElementById('copyLinkBtn').addEventListener('click', async (e) => {
    if (!roomCode) return;
    const link = window.T99Config.buildJoinUrl(roomCode);
    try {
      await navigator.clipboard.writeText(link);
      e.target.textContent = 'Copied!';
      setTimeout(() => (e.target.textContent = 'Copy Join Link'), 1400);
    } catch {
      window.prompt('Share this join URL:', link);
    }
  });

  function sendMsg(msg) {
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify(msg));
    }
  }

  document.getElementById('addOneBotBtn').addEventListener('click', () => sendMsg({ type: 'add_bots', count: 1 }));
  document.getElementById('addFiveBotsBtn').addEventListener('click', () => sendMsg({ type: 'add_bots', count: 5 }));
  document.getElementById('fillBotsBtn').addEventListener('click', () => sendMsg({ type: 'fill_bots' }));
  document.getElementById('clearBotsBtn').addEventListener('click', () => sendMsg({ type: 'remove_bots' }));
  ruleSetSelect.addEventListener('change', () => sendMsg({ type: 'set_rule_set', ruleset: ruleSetSelect.value }));
  botDiffSelect.addEventListener('change', () => sendMsg({ type: 'set_bot_difficulty', difficulty: botDiffSelect.value }));
  startMatchBtn.addEventListener('click', () => sendMsg({ type: 'start_game' }));
  document.getElementById('playAgainBtn').addEventListener('click', () => sendMsg({ type: 'start_game' }));
  document.getElementById('resultsLobbyBtn').addEventListener('click', () => sendMsg({ type: 'return_to_lobby' }));
  backLobbyBtn.addEventListener('click', () => sendMsg({ type: 'return_to_lobby' }));

  const homeBrandLink = document.getElementById('homeBrandLink');
  if (homeBrandLink && window.T99Config.buildHomeUrl) {
    homeBrandLink.href = window.T99Config.buildHomeUrl();
  }

  let isUnloading = false;
  window.addEventListener('beforeunload', () => {
    isUnloading = true;
  });

  function showClosed(message) {
    shouldReconnect = false;
    authOverlay.classList.add('hidden');
    lobbyOverlay.classList.add('hidden');
    countdownOverlay.classList.add('hidden');
    resultsOverlay.classList.add('hidden');
    backLobbyBtn.classList.add('hidden');
    closedMessage.textContent = message || 'This lobby was closed.';
    closedOverlay.classList.remove('hidden');
  }

  function showAuthPrompt(errorMsg = '') {
    shouldReconnect = false;
    lobbyOverlay.classList.add('hidden');
    countdownOverlay.classList.add('hidden');
    resultsOverlay.classList.add('hidden');
    closedOverlay.classList.add('hidden');
    if (errorMsg) {
      tvAuthError.textContent = errorMsg;
      tvAuthError.classList.remove('hidden');
    } else {
      tvAuthError.classList.add('hidden');
    }
    authMessage.textContent = roomCode
      ? `Enter the host password to connect this TV screen to lobby ${roomCode}.`
      : 'Enter the host password to connect this TV screen.';
    authOverlay.classList.remove('hidden');
    tvAuthPasswordInput.focus();
  }

  tvAuthForm.addEventListener('submit', (e) => {
    e.preventDefault();
    const pw = tvAuthPasswordInput.value.trim();
    if (!pw) return;
    sessionStorage.setItem('t99_host_password', pw);
    tvAuthPasswordInput.value = '';
    tvAuthError.classList.add('hidden');
    authOverlay.classList.add('hidden');
    shouldReconnect = true;
    connectWs();
  });

  function connectWs() {
    if (!shouldReconnect) return;
    const qs = new URLSearchParams({ role: 'tv' });
    if (roomCode) {
      qs.set('code', roomCode);
      const savedToken = sessionStorage.getItem(`t99_tv_token_${roomCode}`);
      if (savedToken) qs.set('tv_token', savedToken);
    }
    const savedHostPw = sessionStorage.getItem('t99_host_password');
    if (savedHostPw) qs.set('host_password', savedHostPw);

    ws = new WebSocket(window.T99Config.wsUrl(`/ws?${qs.toString()}`));

    ws.onmessage = (evt) => {
      const msg = JSON.parse(evt.data);
      if (msg.type === 'room_joined') {
        authOverlay.classList.add('hidden');
        roomCode = msg.room_code;
        if (msg.tv_token) {
          sessionStorage.setItem(`t99_tv_token_${roomCode}`, msg.tv_token);
        }
        const tvHref = window.T99Config.buildTvUrl(roomCode);
        if (window.location.href !== tvHref) {
          window.history.replaceState({}, '', tvHref);
        }
        updateJoinQr(roomCode);
        if (autoFill) {
          sendMsg({ type: 'fill_bots' });
        }
      } else if (msg.type === 'room_closed') {
        if (roomCode) sessionStorage.removeItem(`t99_tv_token_${roomCode}`);
        showClosed(msg.message);
      } else if (msg.type === 'error') {
        if (roomCode) sessionStorage.removeItem(`t99_tv_token_${roomCode}`);
        const hadPw = Boolean(sessionStorage.getItem('t99_host_password'));
        sessionStorage.removeItem('t99_host_password');
        showAuthPrompt(hadPw ? 'Incorrect host password. Please try again.' : '');
      } else if (msg.type === 'tv_state') {
        handleTvState(msg);
      }
    };

    ws.onclose = () => {
      if (!isUnloading && shouldReconnect) {
        setTimeout(connectWs, 1200);
      }
    };
  }

  function updateJoinQr(code) {
    topRoomCode.textContent = code;
    lobbyCodeBig.textContent = code;
    const playUrl = window.T99Config.buildJoinUrl(code);
    lobbyJoinUrl.textContent = playUrl;
    try {
      window.PartyQR.drawQrToCanvas(qrCanvas, playUrl);
    } catch (err) {
      console.warn('QR render error', err);
    }
  }

  function handleTvState(state) {
    latestState = state;
    aliveStat.textContent = `${state.alive_count} / ${state.total_players}`;
    gravityStat.textContent = `LV ${state.gravity_level}`;
    const ruleset = state.ruleset || 'ppt2';
    if (rulesetStat) {
      rulesetStat.textContent = ruleset === 'ppt2' ? 'PPT2' : 'T99';
    }
    if (ruleSetSelect) {
      ruleSetSelect.value = ruleset;
    }
    botDiffSelect.value = state.bot_difficulty;

    const inLobby = state.phase === 'lobby';
    const inCountdown = state.phase === 'countdown';
    const inResults = state.phase === 'results';

    if (!seededInitialState) {
      seededInitialState = true;
      if (state.phase === 'playing' || state.phase === 'results') {
        for (const k of state.recent_kos || []) announcedKoIds.add(k.victim_id);
        for (const p of state.players || []) {
          if (p.alive) prevAliveIds.add(p.id);
          else announcedKoIds.add(p.id);
        }
        if (state.phase === 'results') announcedWinner = true;
      }
    } else if (state.phase !== lastPhase && (inLobby || inCountdown)) {
      resetMatchAudioTracking(state.players || []);
    }

    lobbyOverlay.classList.toggle('hidden', !inLobby);
    countdownOverlay.classList.toggle('hidden', !inCountdown);
    resultsOverlay.classList.toggle('hidden', !inResults);
    backLobbyBtn.classList.toggle('hidden', inLobby);

    if (inLobby) {
      renderLobby(state);
    }
    if (inCountdown) {
      countdownNumber.textContent = state.countdown_secs || 'GO';
      if (lastCountdown !== state.countdown_secs) {
        lastCountdown = state.countdown_secs;
        audio.sfx.countdownTick(state.countdown_secs);
      }
    } else if (lastCountdown !== null && state.phase === 'playing') {
      lastCountdown = null;
      audio.sfx.matchStart();
      announcer.enqueue('Battle start!', { priority: 2, rate: 1.15, pitch: 1.08 });
    }

    if (inResults) {
      renderResults(state.players, ruleset);
      if (!announcedWinner && lastPhase === 'playing') {
        announcedWinner = true;
        const winner = (state.players || []).find((p) => p.placement === 1) || (state.players || []).find((p) => p.alive);
        audio.sfx.victory();
        if (winner) {
          announcer.enqueue(`${winner.name} wins the match!`, { priority: 3, rate: 1.06, pitch: 1.12 });
        }
      }
    }

    if (state.recent_beams && state.recent_beams.length) {
      const now = performance.now();
      let maxLines = 0;
      for (const b of state.recent_beams) {
        activeAnimations.push({ ...b, createdAt: now, duration: 550 });
        if (b.lines > maxLines) maxLines = b.lines;
      }
      if (maxLines >= 4) {
        audio.sfx.attackBeam(maxLines);
      }
    }

    const playerById = new Map((state.players || []).map((p) => [p.id, p]));
    const newKos = [];
    if (state.recent_kos) {
      const chronoKos = [...state.recent_kos].reverse();
      for (const k of chronoKos) {
        if (!announcedKoIds.has(k.victim_id)) {
          announcedKoIds.add(k.victim_id);
          newKos.push(k);
        }
      }
      renderKoFeed(state.recent_kos);
    }

    for (const p of state.players || []) {
      if (!p.alive && prevAliveIds.has(p.id) && !announcedKoIds.has(p.id)) {
        announcedKoIds.add(p.id);
        newKos.push({
          victim_id: p.id,
          victim_name: p.name,
          killer_id: null,
          killer_name: null,
          placement: p.placement,
        });
      }
    }

    prevAliveIds.clear();
    for (const p of state.players || []) {
      if (p.alive) prevAliveIds.add(p.id);
    }

    if (state.phase === 'playing') {
      if (newKos.length > 0) {
        newKos.sort((a, b) => {
          const aHuman = playerById.get(a.victim_id) && !playerById.get(a.victim_id).is_bot;
          const bHuman = playerById.get(b.victim_id) && !playerById.get(b.victim_id).is_bot;
          if (aHuman !== bHuman) return aHuman ? -1 : 1;
          return 0;
        });
        audio.sfx.koBoom();
        announcer.enqueue(buildKoAnnouncement(newKos, state), { priority: 2, rate: 1.14, pitch: 1.05 });
      } else {
        checkDangerAnnouncements(state);
      }
    }

    lastPhase = state.phase;
  }

  function renderLobby(state) {
    lobbyCount.textContent = state.total_players;
    startMatchBtn.disabled = state.total_players < 2;
    lobbySlots.innerHTML = '';
    for (const p of state.players) {
      const el = document.createElement('div');
      el.className = `lobby-slot ${p.is_bot ? 'bot' : ''}${!p.connected ? ' disconnected' : ''}`;

      const nameSpan = document.createElement('span');
      nameSpan.className = 'lobby-slot-name';
      nameSpan.textContent = p.name;

      const meta = document.createElement('div');
      meta.className = 'lobby-slot-meta';

      const tag = document.createElement('span');
      tag.className = `badge-tag ${p.is_bot ? '' : 'human'}`;
      tag.textContent = p.is_bot ? 'BOT' : (p.connected ? 'PHONE' : 'OFFLINE');

      const kickBtn = document.createElement('button');
      kickBtn.type = 'button';
      kickBtn.className = 'lobby-kick-btn';
      kickBtn.title = `Remove ${p.name} from lobby`;
      kickBtn.setAttribute('aria-label', `Remove ${p.name}`);
      kickBtn.textContent = '×';
      kickBtn.addEventListener('click', () => {
        sendMsg({ type: 'kick_player', player_id: p.id });
      });

      meta.appendChild(tag);
      meta.appendChild(kickBtn);
      el.appendChild(nameSpan);
      el.appendChild(meta);
      lobbySlots.appendChild(el);
    }
  }

  function renderKoFeed(kos) {
    if (!kos.length) {
      koList.innerHTML = '<div style="color: var(--text-muted); font-size: 0.84rem;">No eliminations yet.</div>';
      return;
    }
    koList.innerHTML = kos
      .map((k) => {
        const killer = k.killer_name ? `<strong>${escapeHtml(k.killer_name)}</strong> KO'd ` : '';
        return `<div class="ko-entry">${killer}<strong>${escapeHtml(k.victim_name)}</strong> <span class="mono" style="color:var(--text-muted)">#${k.placement}</span></div>`;
      })
      .join('');
  }

  function renderResults(players, ruleset = 'ppt2') {
    const sorted = [...players].sort((a, b) => (a.placement || 99) - (b.placement || 99));
    const winner = sorted[0];
    winnerHeading.textContent = winner ? `Winner: ${winner.name}` : 'Match Complete';
    const usesBadges = ruleset === 'tetris99';
    resultsBody.innerHTML = sorted
      .map(
        (p) => `
        <tr>
          <td class="mono">#${p.placement || '-'}</td>
          <td>${escapeHtml(p.name)} <span class="badge-tag ${p.is_bot ? '' : 'human'}">${p.is_bot ? 'BOT' : 'PHONE'}</span></td>
          <td class="mono">${p.kos}</td>
          <td class="mono">${usesBadges ? `${p.badges} (+${p.badge_boost_pct}%)` : '—'}</td>
          <td class="mono">${p.lines_cleared}</td>
          <td class="mono">${p.attacks_sent}</td>
        </tr>
      `
      )
      .join('');
  }

  function escapeHtml(s) {
    return String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  }

  function computeGrid(count, w, h) {
    if (count <= 1) return { cols: 1, rows: 1 };
    if (count <= 2) return { cols: 2, rows: 1 };
    if (count <= 4) return { cols: 4, rows: 1 };
    if (count <= 6) return { cols: 3, rows: 2 };
    if (count <= 8) return { cols: 4, rows: 2 };
    if (count <= 12) return { cols: 4, rows: 3 };
    if (count <= 15) return { cols: 5, rows: 3 };
    return { cols: 5, rows: 4 };
  }

  function drawArena(now) {
    requestAnimationFrame(drawArena);
    const parent = arenaCanvas.parentElement;
    const dpr = window.devicePixelRatio || 1;
    const pw = parent.clientWidth;
    const ph = parent.clientHeight;
    if (arenaCanvas.width !== Math.floor(pw * dpr) || arenaCanvas.height !== Math.floor(ph * dpr)) {
      arenaCanvas.width = Math.floor(pw * dpr);
      arenaCanvas.height = Math.floor(ph * dpr);
    }

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = '#0b0e13';
    ctx.fillRect(0, 0, pw, ph);

    if (!latestState || !latestState.players.length) {
      ctx.restore();
      return;
    }

    const players = latestState.players;
    const { cols, rows } = computeGrid(players.length, pw, ph);
    const pad = 12;
    const gap = 10;
    const cellW = (pw - pad * 2 - gap * (cols - 1)) / cols;
    const cellH = (ph - pad * 2 - gap * (rows - 1)) / rows;

    boardRects.clear();

    players.forEach((p, idx) => {
      const col = idx % cols;
      const row = Math.floor(idx / cols);
      const sx = pad + col * (cellW + gap);
      const sy = pad + row * (cellH + gap);

      const headerH = 22;
      const availH = Math.max(40, cellH - headerH - 6);
      const availW = Math.max(40, cellW - 14);
      const blockSize = Math.floor(Math.min(availW / 10, availH / 20));
      const bw = blockSize * 10;
      const bh = blockSize * 20;
      const bx = Math.floor(sx + (cellW - bw) / 2 + 4);
      const by = Math.floor(sy + headerH);

      boardRects.set(p.id, { cx: bx + bw / 2, cy: by + bh / 2, bx, by, bw, bh });

      // Card container
      ctx.fillStyle = p.alive ? '#141922' : '#0f131a';
      ctx.fillRect(sx, sy, cellW, cellH);

      // Border highlights (danger / targeted / normal)
      let stroke = 'rgba(255,255,255,0.09)';
      if (p.alive && p.stack_height >= 15) stroke = '#ef4444';
      else if (p.alive && p.attacker_count >= 2) stroke = '#f59e0b';
      ctx.strokeStyle = stroke;
      ctx.lineWidth = p.alive && (p.stack_height >= 15 || p.attacker_count >= 2) ? 2 : 1;
      ctx.strokeRect(sx + 0.5, sy + 0.5, cellW - 1, cellH - 1);

      // Header text (Name + Badges/KOs)
      ctx.fillStyle = p.alive ? '#f3f5f8' : '#64748b';
      ctx.font = '600 11px "Space Grotesk", sans-serif';
      ctx.textBaseline = 'middle';
      const title = p.is_bot ? `${p.name} [B]` : p.name;
      ctx.fillText(title.slice(0, 14), sx + 6, sy + 11);

      if (p.badges > 0 || p.kos > 0) {
        ctx.fillStyle = '#facc15';
        ctx.font = '700 10px "JetBrains Mono", monospace';
        const badgeText = p.badges > 0 ? `★${p.badges} KO:${p.kos}` : `KO:${p.kos}`;
        const tw = ctx.measureText(badgeText).width;
        ctx.fillText(badgeText, sx + cellW - tw - 6, sy + 11);
      }

      // Playfield background
      ctx.fillStyle = '#090b0f';
      ctx.fillRect(bx, by, bw, bh);

      // Garbage meter on left of mini-board
      const gx = bx - 6;
      ctx.fillStyle = '#181e28';
      ctx.fillRect(gx, by, 4, bh);
      if (p.alive && p.pending_chunks && p.pending_chunks.length) {
        let yCursor = by + bh;
        for (const ch of p.pending_chunks) {
          const chH = ch.lines * blockSize;
          yCursor -= chH;
          let colStr = '#64748b';
          if (ch.stage === 'yellow') colStr = '#facc15';
          else if (ch.stage === 'red') colStr = '#ef4444';
          else if (ch.stage === 'flashing' || ch.stage === 'ready') {
            colStr = Math.floor(now / 90) % 2 === 0 ? '#ffffff' : '#ef4444';
          }
          ctx.fillStyle = colStr;
          ctx.fillRect(gx, Math.max(by, yCursor), 4, Math.min(chH, bh));
        }
      }

      // Cells (200 bytes top-to-bottom)
      if (p.board && p.board.length === 200) {
        for (let r = 0; r < 20; r++) {
          for (let c = 0; c < 10; c++) {
            const v = p.board[r * 10 + c];
            if (v !== 0) {
              ctx.fillStyle = p.alive ? PIECE_COLORS[v] || '#94a3b8' : '#334155';
              ctx.fillRect(bx + c * blockSize, by + r * blockSize, blockSize - 0.5, blockSize - 0.5);
            }
          }
        }
      }

      // KO or Winner badge
      if (!p.alive) {
        ctx.fillStyle = 'rgba(9, 11, 15, 0.68)';
        ctx.fillRect(bx, by, bw, bh);
        ctx.fillStyle = '#ef4444';
        ctx.font = '800 15px "JetBrains Mono", monospace';
        const txt = `#${p.placement || '-'}`;
        const tw = ctx.measureText(txt).width;
        ctx.fillText(txt, bx + (bw - tw) / 2, by + bh / 2);
      } else if (latestState.phase === 'results' && p.placement === 1) {
        ctx.fillStyle = '#facc15';
        ctx.font = '800 16px "JetBrains Mono", monospace';
        const txt = 'WINNER';
        const tw = ctx.measureText(txt).width;
        ctx.fillText(txt, bx + (bw - tw) / 2, by + bh / 2);
      }
    });

    // Subtle targeting lines between living players
    if (latestState.phase === 'playing') {
      ctx.lineWidth = 1;
      for (const p of players) {
        if (!p.alive || !p.resolved_targets) continue;
        const from = boardRects.get(p.id);
        if (!from) continue;
        for (const tid of p.resolved_targets) {
          const to = boardRects.get(tid);
          if (!to) continue;
          ctx.strokeStyle = 'rgba(250, 204, 21, 0.16)';
          ctx.beginPath();
          ctx.moveTo(from.cx, from.cy);
          ctx.lineTo(to.cx, to.cy);
          ctx.stroke();
        }
      }
    }

    // Animated attack beams + flying garbage orbs
    activeAnimations = activeAnimations.filter((a) => now - a.createdAt < a.duration);
    for (const a of activeAnimations) {
      const from = boardRects.get(a.from_id);
      const to = boardRects.get(a.to_id);
      if (!from || !to) continue;
      const t = (now - a.createdAt) / a.duration;
      const alpha = 1 - t;

      ctx.strokeStyle = `rgba(251, 146, 60, ${alpha * 0.85})`;
      ctx.lineWidth = Math.min(5, 1.5 + a.lines * 0.35);
      ctx.beginPath();
      ctx.moveTo(from.cx, from.cy);
      const mx = (from.cx + to.cx) / 2;
      const my = (from.cy + to.cy) / 2 - 28;
      ctx.quadraticCurveTo(mx, my, to.cx, to.cy);
      ctx.stroke();

      // Traveling orb along quadratic curve
      const u = 1 - t;
      const ox = u * u * from.cx + 2 * u * t * mx + t * t * to.cx;
      const oy = u * u * from.cy + 2 * u * t * my + t * t * to.cy;
      ctx.fillStyle = '#facc15';
      ctx.beginPath();
      ctx.arc(ox, oy, 5, 0, Math.PI * 2);
      ctx.fill();
    }

    ctx.restore();
  }

  requestAnimationFrame(drawArena);
  connectWs();
})();
