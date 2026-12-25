// Shared Web Audio API arcade SFX, vocal-formant garbage grunts, and Web Speech announcer
(function (global) {
  function safeStorageGet(key) {
    if (!key) return null;
    try {
      return global.localStorage.getItem(key);
    } catch {
      return null;
    }
  }

  function safeStorageSet(key, val) {
    if (!key) return;
    try {
      global.localStorage.setItem(key, String(val));
    } catch {}
  }

  function pickPreferredVoice(voices) {
    if (!voices || !voices.length) return null;
    const enVoices = voices.filter((v) => v.lang && v.lang.toLowerCase().startsWith('en'));
    const pool = enVoices.length ? enVoices : voices;
    const score = (v) => {
      const name = (v.name || '').toLowerCase();
      const lang = (v.lang || '').toLowerCase();
      let s = 0;
      if (lang === 'en-us') s += 30;
      else if (lang.startsWith('en')) s += 15;
      if (v.localService) s += 12; // Lower latency for game callouts
      if (name.includes('enhanced') || name.includes('premium') || name.includes('natural')) s += 20;
      if (name.includes('samantha') || name.includes('alex') || name.includes('daniel') || name.includes('google us english')) s += 18;
      if (name.includes('compact') || name.includes('novelty') || name.includes('whisper') || name.includes('bubbles')) s -= 30;
      return s;
    };
    return [...pool].sort((a, b) => score(b) - score(a))[0] || null;
  }

  function createAudioEngine(options = {}) {
    const storageKey = options.storageKey || null;
    const voiceStorageKey = options.voiceStorageKey || null;
    const defaultEnabled = options.defaultEnabled !== undefined ? Boolean(options.defaultEnabled) : true;
    const defaultVoiceEnabled = options.defaultVoiceEnabled !== undefined ? Boolean(options.defaultVoiceEnabled) : true;

    const savedEnabled = safeStorageGet(storageKey);
    const savedVoice = safeStorageGet(voiceStorageKey);

    let enabled = savedEnabled === null ? defaultEnabled : savedEnabled === '1';
    let voiceEnabled = savedVoice === null ? defaultVoiceEnabled : savedVoice === '1';
    let ctx = null;
    let masterGain = null;
    let noiseBuffer = null;
    let preferredVoice = null;
    let speechPrimed = false;

    const lastPlayed = {
      move: 0,
      softDrop: 0,
      garbageWarning: 0,
      beam: 0,
    };

    const synth = typeof global.speechSynthesis !== 'undefined' ? global.speechSynthesis : null;

    function refreshVoices() {
      if (!synth) return;
      try {
        preferredVoice = pickPreferredVoice(synth.getVoices());
      } catch {}
    }

    if (synth) {
      refreshVoices();
      if (typeof synth.addEventListener === 'function') {
        synth.addEventListener('voiceschanged', refreshVoices);
      } else if ('onvoiceschanged' in synth) {
        synth.onvoiceschanged = refreshVoices;
      }
    }

    function ensureContext() {
      const AudioCtx = global.AudioContext || global.webkitAudioContext;
      if (!AudioCtx) return null;
      if (!ctx) {
        ctx = new AudioCtx();
        const compressor = ctx.createDynamicsCompressor();
        compressor.threshold.setValueAtTime(-16, ctx.currentTime);
        compressor.knee.setValueAtTime(20, ctx.currentTime);
        compressor.ratio.setValueAtTime(8, ctx.currentTime);
        compressor.attack.setValueAtTime(0.003, ctx.currentTime);
        compressor.release.setValueAtTime(0.12, ctx.currentTime);

        masterGain = ctx.createGain();
        masterGain.gain.setValueAtTime(0.85, ctx.currentTime);
        masterGain.connect(compressor);
        compressor.connect(ctx.destination);
      }
      if (ctx.state === 'suspended') {
        ctx.resume().catch(() => {});
      }
      return ctx;
    }

    function getNoiseBuffer(audioCtx) {
      if (noiseBuffer && noiseBuffer.sampleRate === audioCtx.sampleRate) {
        return noiseBuffer;
      }
      const len = Math.floor(audioCtx.sampleRate * 0.5);
      const buf = audioCtx.createBuffer(1, len, audioCtx.sampleRate);
      const data = buf.getChannelData(0);
      for (let i = 0; i < len; i++) {
        data[i] = Math.random() * 2 - 1;
      }
      noiseBuffer = buf;
      return buf;
    }

    function unlock() {
      const audioCtx = ensureContext();
      if (audioCtx) {
        try {
          if (audioCtx.state === 'suspended') {
            audioCtx.resume().catch(() => {});
          }
          // 1-sample silent buffer reliably unlocks Web Audio on iOS Safari
          const buf = audioCtx.createBuffer(1, 1, audioCtx.sampleRate);
          const src = audioCtx.createBufferSource();
          src.buffer = buf;
          src.connect(masterGain);
          src.start(0);
        } catch {}
      }
      if (synth && !speechPrimed) {
        speechPrimed = true;
        refreshVoices();
      }
    }

    function canPlaySfx() {
      if (!enabled) return false;
      const audioCtx = ensureContext();
      return Boolean(audioCtx && masterGain);
    }

    function canSpeak() {
      return Boolean(enabled && voiceEnabled && synth && typeof global.SpeechSynthesisUtterance !== 'undefined');
    }

    function playTone({
      freq = 440,
      endFreq = null,
      duration = 0.08,
      type = 'triangle',
      gain = 0.08,
      delay = 0,
      filterFreq = null,
    }) {
      if (!canPlaySfx()) return;
      const now = ctx.currentTime + delay;
      const osc = ctx.createOscillator();
      const g = ctx.createGain();
      osc.type = type;
      osc.frequency.setValueAtTime(Math.max(20, freq), now);
      if (endFreq !== null && endFreq !== freq) {
        osc.frequency.exponentialRampToValueAtTime(Math.max(20, endFreq), now + duration);
      }

      g.gain.setValueAtTime(0.0001, now);
      g.gain.linearRampToValueAtTime(gain, now + Math.min(0.008, duration * 0.25));
      g.gain.exponentialRampToValueAtTime(0.0001, now + duration);

      if (filterFreq) {
        const filter = ctx.createBiquadFilter();
        filter.type = 'lowpass';
        filter.frequency.setValueAtTime(filterFreq, now);
        osc.connect(filter);
        filter.connect(g);
      } else {
        osc.connect(g);
      }
      g.connect(masterGain);
      osc.start(now);
      osc.stop(now + duration + 0.015);
    }

    function playNoise({ duration = 0.05, gain = 0.08, filterType = 'bandpass', freq = 900, q = 1.4, delay = 0 }) {
      if (!canPlaySfx()) return;
      const now = ctx.currentTime + delay;
      const src = ctx.createBufferSource();
      src.buffer = getNoiseBuffer(ctx);

      const filter = ctx.createBiquadFilter();
      filter.type = filterType;
      filter.frequency.setValueAtTime(freq, now);
      filter.Q.setValueAtTime(q, now);

      const g = ctx.createGain();
      g.gain.setValueAtTime(gain, now);
      g.gain.exponentialRampToValueAtTime(0.0001, now + duration);

      src.connect(filter);
      filter.connect(g);
      g.connect(masterGain);
      src.start(now);
      src.stop(now + duration + 0.01);
    }

    // Classic arcade Tetris SFX
    function sfxMove() {
      const nowMs = performance.now();
      if (nowMs - lastPlayed.move < 28) return;
      lastPlayed.move = nowMs;
      playTone({ freq: 255, endFreq: 310, duration: 0.028, type: 'triangle', gain: 0.065, filterFreq: 1800 });
    }

    function sfxSoftDrop() {
      const nowMs = performance.now();
      if (nowMs - lastPlayed.softDrop < 42) return;
      lastPlayed.softDrop = nowMs;
      playTone({ freq: 185, endFreq: 145, duration: 0.024, type: 'sine', gain: 0.055 });
    }

    function sfxRotate(cw = true) {
      if (cw) {
        playTone({ freq: 370, endFreq: 560, duration: 0.048, type: 'triangle', gain: 0.095, filterFreq: 2400 });
      } else {
        playTone({ freq: 340, endFreq: 490, duration: 0.048, type: 'triangle', gain: 0.095, filterFreq: 2400 });
      }
    }

    function sfxHold() {
      playTone({ freq: 330, endFreq: 440, duration: 0.045, type: 'sine', gain: 0.075 });
      playTone({ freq: 494, endFreq: 659, duration: 0.055, type: 'triangle', gain: 0.07, delay: 0.035 });
    }

    function sfxHardDrop() {
      playTone({ freq: 175, endFreq: 46, duration: 0.095, type: 'sine', gain: 0.22 });
      playTone({ freq: 115, endFreq: 55, duration: 0.06, type: 'triangle', gain: 0.11 });
      playNoise({ duration: 0.04, gain: 0.1, filterType: 'lowpass', freq: 850, q: 0.9 });
    }

    function sfxLock() {
      playTone({ freq: 135, endFreq: 82, duration: 0.042, type: 'triangle', gain: 0.075 });
    }

    function sfxLineClear(clearKind, combo = 0, b2b = false, perfectClear = false) {
      if (!canPlaySfx() || !clearKind || clearKind === 'none') return;
      const comboBoost = Math.pow(1.059463, Math.min(combo, 10)); // +1 semitone per combo step
      const isTspin = clearKind.startsWith('t_spin');

      if (clearKind === 'tetris') {
        const notes = [523.25, 659.25, 783.99, 1046.5];
        notes.forEach((n, i) => {
          playTone({
            freq: n * comboBoost,
            duration: i === 3 ? 0.24 : 0.11,
            type: 'triangle',
            gain: 0.13,
            delay: i * 0.052,
          });
          playTone({
            freq: n * 0.5 * comboBoost,
            duration: i === 3 ? 0.22 : 0.09,
            type: 'sawtooth',
            gain: 0.04,
            delay: i * 0.052,
            filterFreq: 1400,
          });
        });
      } else if (isTspin) {
        const notes = [440, 587.33, 880, 1174.66];
        notes.forEach((n, i) => {
          playTone({
            freq: n * comboBoost,
            endFreq: n * comboBoost * 1.03,
            duration: i === 3 ? 0.22 : 0.095,
            type: 'square',
            gain: 0.07,
            delay: i * 0.045,
            filterFreq: 2200,
          });
        });
      } else {
        const count = clearKind === 'triple' ? 3 : clearKind === 'double' ? 2 : 1;
        const notes = [440, 554.37, 659.25];
        for (let i = 0; i < count; i++) {
          playTone({
            freq: notes[i] * comboBoost,
            duration: 0.11,
            type: 'triangle',
            gain: 0.11,
            delay: i * 0.048,
          });
        }
      }

      if (b2b && (clearKind === 'tetris' || isTspin)) {
        playTone({ freq: 1318.5, duration: 0.16, type: 'sine', gain: 0.07, delay: 0.2 });
      }

      if (perfectClear) {
        const pcNotes = [783.99, 987.77, 1174.66, 1567.98];
        pcNotes.forEach((n, i) => {
          playTone({ freq: n, duration: 0.22, type: 'sine', gain: 0.11, delay: 0.14 + i * 0.055 });
        });
      }
    }

    // Formant-filtered synthesized vocal grunt ("uh!" / "oof!" / "uuggh!") scaled by garbage lines
    function sfxGarbageGrunt(lines = 1) {
      if (!canPlaySfx()) return;
      const intensity = Math.max(1, Math.min(10, Number(lines) || 1));
      const now = ctx.currentTime;
      const dur = Math.min(0.36, 0.145 + intensity * 0.024);
      const jitter = 0.92 + Math.random() * 0.16;

      // Glottal pitch contour: heavier garbage = deeper, longer strained grunt
      const baseF0 = (intensity >= 5 ? 112 : intensity >= 3 ? 132 : 154) * jitter;
      const peakF0 = baseF0 * 1.12;
      const endF0 = baseF0 * (intensity >= 5 ? 0.54 : 0.64);

      const osc = ctx.createOscillator();
      osc.type = 'sawtooth';
      osc.frequency.setValueAtTime(baseF0, now);
      osc.frequency.linearRampToValueAtTime(peakF0, now + dur * 0.16);
      osc.frequency.exponentialRampToValueAtTime(Math.max(45, endF0), now + dur);

      // Subtle vocal roughness vibrato
      const lfo = ctx.createOscillator();
      const lfoGain = ctx.createGain();
      lfo.frequency.setValueAtTime(28 + Math.random() * 10, now);
      lfoGain.gain.setValueAtTime(4.5, now);
      lfo.connect(lfoGain);
      lfoGain.connect(osc.frequency);

      // Two parallel formant bandpass filters ("uh / oof" vowel tract)
      const f1 = ctx.createBiquadFilter();
      f1.type = 'bandpass';
      f1.frequency.setValueAtTime(540 * jitter, now);
      f1.frequency.exponentialRampToValueAtTime(340, now + dur);
      f1.Q.setValueAtTime(4.2, now);

      const f2 = ctx.createBiquadFilter();
      f2.type = 'bandpass';
      f2.frequency.setValueAtTime(1180 * jitter, now);
      f2.frequency.exponentialRampToValueAtTime(760, now + dur);
      f2.Q.setValueAtTime(5.0, now);

      const vocalGain = ctx.createGain();
      const peakGain = Math.min(0.46, 0.24 + intensity * 0.028);
      vocalGain.gain.setValueAtTime(0.0001, now);
      vocalGain.gain.linearRampToValueAtTime(peakGain, now + 0.022);
      vocalGain.gain.setValueAtTime(peakGain * 0.85, now + dur * 0.45);
      vocalGain.gain.exponentialRampToValueAtTime(0.0001, now + dur);

      osc.connect(f1);
      osc.connect(f2);
      f1.connect(vocalGain);
      f2.connect(vocalGain);
      vocalGain.connect(masterGain);

      osc.start(now);
      lfo.start(now);
      osc.stop(now + dur + 0.02);
      lfo.stop(now + dur + 0.02);

      // Breath/strain burst + low slam thud as garbage rows shove up
      playNoise({
        duration: dur * 0.72,
        gain: Math.min(0.11, 0.045 + intensity * 0.008),
        filterType: 'bandpass',
        freq: 780,
        q: 2.2,
      });
      playTone({
        freq: 105,
        endFreq: 42,
        duration: Math.min(0.18, 0.09 + intensity * 0.012),
        type: 'sine',
        gain: Math.min(0.24, 0.13 + intensity * 0.014),
      });
    }

    // Subtle warning groan when incoming garbage piles up heavily or turns critical
    function sfxGarbageWarning(lines = 4) {
      const nowMs = performance.now();
      if (nowMs - lastPlayed.garbageWarning < 1600) return;
      lastPlayed.garbageWarning = nowMs;
      if (!canPlaySfx()) return;
      const freq = lines >= 8 ? 115 : 138;
      playTone({ freq, endFreq: freq * 0.76, duration: 0.12, type: 'sawtooth', gain: 0.075, filterFreq: 520 });
      playTone({ freq: freq * 0.72, endFreq: freq * 0.58, duration: 0.13, type: 'triangle', gain: 0.08, delay: 0.04 });
    }

    function sfxCountdownTick(seconds) {
      const freq = seconds === 1 ? 523.25 : 440;
      playTone({ freq, duration: 0.13, type: 'triangle', gain: 0.11 });
    }

    function sfxMatchStart() {
      playTone({ freq: 523.25, duration: 0.12, type: 'triangle', gain: 0.1 });
      playTone({ freq: 659.25, duration: 0.14, type: 'triangle', gain: 0.1, delay: 0.04 });
      playTone({ freq: 1046.5, duration: 0.26, type: 'triangle', gain: 0.13, delay: 0.08 });
    }

    function sfxTopOut() {
      const notes = [440, 392, 329.63, 246.94, 185];
      notes.forEach((n, i) => {
        playTone({ freq: n, duration: i === 4 ? 0.34 : 0.12, type: 'sawtooth', gain: 0.085, delay: i * 0.09, filterFreq: 1200 });
      });
    }

    function sfxVictory() {
      const notes = [523.25, 659.25, 783.99, 1046.5];
      notes.forEach((n, i) => {
        playTone({ freq: n, duration: i === 3 ? 0.42 : 0.13, type: 'triangle', gain: 0.13, delay: i * 0.1 });
      });
      playTone({ freq: 523.25, duration: 0.42, type: 'sine', gain: 0.08, delay: 0.3 });
      playTone({ freq: 783.99, duration: 0.42, type: 'sine', gain: 0.08, delay: 0.3 });
    }

    function sfxAttackBeam(lines = 4) {
      const nowMs = performance.now();
      if (nowMs - lastPlayed.beam < 180) return;
      lastPlayed.beam = nowMs;
      const start = lines >= 6 ? 520 : 420;
      playTone({ freq: start, endFreq: start * 1.9, duration: 0.11, type: 'sawtooth', gain: 0.055, filterFreq: 2000 });
    }

    function sfxKoBoom() {
      playTone({ freq: 210, endFreq: 48, duration: 0.26, type: 'sawtooth', gain: 0.14, filterFreq: 950 });
      playTone({ freq: 120, endFreq: 38, duration: 0.28, type: 'sine', gain: 0.2 });
      playNoise({ duration: 0.16, gain: 0.11, filterType: 'bandpass', freq: 620, q: 1.0 });
    }

    function sfxDangerAlert() {
      playTone({ freq: 740, endFreq: 660, duration: 0.08, type: 'triangle', gain: 0.075 });
      playTone({ freq: 740, endFreq: 660, duration: 0.08, type: 'triangle', gain: 0.075, delay: 0.11 });
    }

    function sfxUiConfirm() {
      playTone({ freq: 523.25, endFreq: 659.25, duration: 0.1, type: 'triangle', gain: 0.09 });
    }

    // Immediate speech helper (used by phone for snappy clear callouts)
    function speakImmediate(text, opts = {}) {
      if (!canSpeak() || !text) return;
      try {
        if (opts.interrupt !== false) {
          synth.cancel();
        }
        const utter = new global.SpeechSynthesisUtterance(text);
        if (!preferredVoice) refreshVoices();
        if (preferredVoice) utter.voice = preferredVoice;
        utter.lang = (preferredVoice && preferredVoice.lang) || 'en-US';
        utter.rate = opts.rate !== undefined ? opts.rate : 1.2;
        utter.pitch = opts.pitch !== undefined ? opts.pitch : 1.08;
        utter.volume = opts.volume !== undefined ? opts.volume : 1.0;
        synth.speak(utter);
      } catch {}
    }

    function formatClearSpeech(clearKind, { b2b = false, perfectClear = false } = {}) {
      if (perfectClear) return 'Perfect Clear!';
      const map = {
        single: 'Single',
        double: 'Double',
        triple: 'Triple',
        tetris: 'Tetris!',
        t_spin_mini_single: 'Mini T-Spin',
        t_spin_mini_double: 'Mini T-Spin Double',
        t_spin_single: 'T-Spin Single!',
        t_spin_double: 'T-Spin Double!',
        t_spin_triple: 'T-Spin Triple!',
      };
      const base = map[clearKind];
      if (!base) return '';
      const isDifficult = clearKind === 'tetris' || clearKind.startsWith('t_spin');
      if (b2b && isDifficult) {
        return `Back to back ${base}`;
      }
      return base;
    }

    function speakClear(clearKind, meta = {}) {
      const phrase = formatClearSpeech(clearKind, meta);
      if (!phrase) return;
      const big = clearKind === 'tetris' || clearKind.startsWith('t_spin') || meta.perfectClear;
      speakImmediate(phrase, {
        rate: big ? 1.15 : 1.26,
        pitch: big ? 1.16 : 1.04,
        interrupt: true,
      });
    }

    // Priority announcer queue for TV spectator commentary (Winner > KO > Danger)
    function createAnnouncer() {
      let queue = [];
      let speaking = false;
      let watchdog = null;

      function clearWatchdog() {
        if (watchdog) {
          clearTimeout(watchdog);
          watchdog = null;
        }
      }

      function reset() {
        clearWatchdog();
        queue = [];
        speaking = false;
        if (synth) {
          try {
            synth.cancel();
          } catch {}
        }
      }

      function pump() {
        if (speaking || !queue.length) return;
        if (!canSpeak()) {
          queue = [];
          return;
        }

        const item = queue.shift();
        if (!item || !item.text) {
          pump();
          return;
        }

        // Drop stale low-priority lines that sat too long
        if (item.priority <= 1 && performance.now() - item.createdAt > 3000) {
          pump();
          return;
        }

        speaking = true;
        clearWatchdog();

        const finish = () => {
          if (!speaking) return;
          clearWatchdog();
          speaking = false;
          setTimeout(pump, 110);
        };

        try {
          const utter = new global.SpeechSynthesisUtterance(item.text);
          if (!preferredVoice) refreshVoices();
          if (preferredVoice) utter.voice = preferredVoice;
          utter.lang = (preferredVoice && preferredVoice.lang) || 'en-US';
          utter.rate = item.rate !== undefined ? item.rate : 1.12;
          utter.pitch = item.pitch !== undefined ? item.pitch : 1.04;
          utter.volume = 1.0;
          utter.onend = finish;
          utter.onerror = finish;
          // Watchdog prevents stalled queues if a browser drops onend
          watchdog = setTimeout(finish, 4800);
          synth.speak(utter);
        } catch {
          finish();
        }
      }

      function enqueue(text, { priority = 1, rate = 1.12, pitch = 1.04 } = {}) {
        if (!text || !canSpeak()) return;
        const entry = { text, priority, rate, pitch, createdAt: performance.now() };

        if (priority >= 3) {
          // Winner / major event overrides everything immediately
          reset();
          queue.push(entry);
          pump();
          return;
        }

        if (priority === 2) {
          // KOs clear any queued danger warnings and cap backlog at 2 fresh KOs
          queue = queue.filter((q) => q.priority >= 2);
          if (queue.length >= 2) {
            queue.shift();
          }
          queue.push(entry);
          pump();
          return;
        }

        // Priority 1 (danger warnings): skip if announcer is already busy with anything
        if (speaking || queue.length > 0) return;
        queue.push(entry);
        pump();
      }

      return { enqueue, reset };
    }

    function setEnabled(next) {
      enabled = Boolean(next);
      safeStorageSet(storageKey, enabled ? '1' : '0');
      if (enabled) {
        unlock();
      } else if (synth) {
        try {
          synth.cancel();
        } catch {}
      }
      return enabled;
    }

    function setVoiceEnabled(next) {
      voiceEnabled = Boolean(next);
      safeStorageSet(voiceStorageKey, voiceEnabled ? '1' : '0');
      if (!voiceEnabled && synth) {
        try {
          synth.cancel();
        } catch {}
      }
      return voiceEnabled;
    }

    return {
      isEnabled: () => enabled,
      isVoiceEnabled: () => voiceEnabled,
      setEnabled,
      setVoiceEnabled,
      toggleEnabled: () => setEnabled(!enabled),
      toggleVoice: () => setVoiceEnabled(!voiceEnabled),
      unlock,
      sfx: {
        move: sfxMove,
        softDrop: sfxSoftDrop,
        rotate: sfxRotate,
        hold: sfxHold,
        hardDrop: sfxHardDrop,
        lock: sfxLock,
        lineClear: sfxLineClear,
        garbageGrunt: sfxGarbageGrunt,
        garbageWarning: sfxGarbageWarning,
        countdownTick: sfxCountdownTick,
        matchStart: sfxMatchStart,
        topOut: sfxTopOut,
        victory: sfxVictory,
        attackBeam: sfxAttackBeam,
        koBoom: sfxKoBoom,
        dangerAlert: sfxDangerAlert,
        uiConfirm: sfxUiConfirm,
      },
      speakImmediate,
      speakClear,
      createAnnouncer,
    };
  }

  global.T99Audio = {
    createAudioEngine,
  };
})(window);
