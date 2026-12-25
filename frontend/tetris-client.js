// 60 FPS Client SRS Tetris Engine matching Rust server rules (10x20 visible + 20 buffer)
(function (global) {
  const COLS = 10;
  const VISIBLE_ROWS = 20;
  const TOTAL_ROWS = 40;

  const PIECE_IDS = { I: 1, O: 2, T: 3, S: 4, Z: 5, J: 6, L: 7 };
  const ID_TO_KIND = [null, 'I', 'O', 'T', 'S', 'Z', 'J', 'L'];
  const COLORS = {
    0: null,
    1: '#22d3ee',
    2: '#facc15',
    3: '#e879f9',
    4: '#4ade80',
    5: '#f87171',
    6: '#60a5fa',
    7: '#fb923c',
    8: '#64748b',
  };

  function mulberry32(a) {
    let t = a >>> 0;
    return function () {
      t += 0x6d2b79f5;
      let r = Math.imul(t ^ (t >>> 15), 1 | t);
      r ^= r + Math.imul(r ^ (r >>> 7), 61 | r);
      return ((r ^ (r >>> 14)) >>> 0) / 4294967296;
    };
  }

  class BagRng {
    constructor(seed) {
      this.rng = mulberry32(seed || 1);
      this.queue = [];
      this.refill();
      this.refill();
    }
    refill() {
      const bag = ['I', 'O', 'T', 'S', 'Z', 'J', 'L'];
      for (let i = bag.length - 1; i > 0; i--) {
        const j = Math.floor(this.rng() * (i + 1));
        [bag[i], bag[j]] = [bag[j], bag[i]];
      }
      this.queue.push(...bag);
    }
    pop() {
      if (this.queue.length <= 7) this.refill();
      return this.queue.shift();
    }
    peek(n) {
      return this.queue.slice(0, n);
    }
  }

  function pieceCells(kind, rot) {
    const r = ((rot % 4) + 4) % 4;
    if (kind === 'O') return [[0, 0], [1, 0], [0, 1], [1, 1]];
    if (kind === 'I') {
      if (r === 0) return [[0, 2], [1, 2], [2, 2], [3, 2]];
      if (r === 1) return [[2, 0], [2, 1], [2, 2], [2, 3]];
      if (r === 2) return [[0, 1], [1, 1], [2, 1], [3, 1]];
      return [[1, 0], [1, 1], [1, 2], [1, 3]];
    }
    const base = {
      T: [[-1, 0], [0, 0], [1, 0], [0, 1]],
      J: [[-1, 1], [-1, 0], [0, 0], [1, 0]],
      L: [[1, 1], [-1, 0], [0, 0], [1, 0]],
      S: [[-1, 0], [0, 0], [0, 1], [1, 1]],
      Z: [[-1, 1], [0, 1], [0, 0], [1, 0]],
    }[kind];
    return base.map(([x, y]) => {
      if (r === 0) return [x, y];
      if (r === 1) return [y, -x];
      if (r === 2) return [-x, -y];
      return [-y, x];
    });
  }

  function wallKicks(kind, from, to) {
    if (kind === 'O') return [[0, 0]];
    const key = `${from % 4}->${to % 4}`;
    if (kind === 'I') {
      return {
        '0->1': [[0, 0], [-2, 0], [1, 0], [-2, -1], [1, 2]],
        '1->0': [[0, 0], [2, 0], [-1, 0], [2, 1], [-1, -2]],
        '1->2': [[0, 0], [-1, 0], [2, 0], [-1, 2], [2, -1]],
        '2->1': [[0, 0], [1, 0], [-2, 0], [1, -2], [-2, 1]],
        '2->3': [[0, 0], [2, 0], [-1, 0], [2, 1], [-1, -2]],
        '3->2': [[0, 0], [-2, 0], [1, 0], [-2, -1], [1, 2]],
        '3->0': [[0, 0], [1, 0], [-2, 0], [1, -2], [-2, 1]],
        '0->3': [[0, 0], [-1, 0], [2, 0], [-1, 2], [2, -1]],
      }[key] || [[0, 0]];
    }
    return {
      '0->1': [[0, 0], [-1, 0], [-1, 1], [0, -2], [-1, -2]],
      '1->0': [[0, 0], [1, 0], [1, -1], [0, 2], [1, 2]],
      '1->2': [[0, 0], [1, 0], [1, -1], [0, 2], [1, 2]],
      '2->1': [[0, 0], [-1, 0], [-1, 1], [0, -2], [-1, -2]],
      '2->3': [[0, 0], [1, 0], [1, 1], [0, -2], [1, -2]],
      '3->2': [[0, 0], [-1, 0], [-1, -1], [0, 2], [-1, 2]],
      '3->0': [[0, 0], [-1, 0], [-1, -1], [0, 2], [-1, 2]],
      '0->3': [[0, 0], [1, 0], [1, 1], [0, -2], [1, -2]],
    }[key] || [[0, 0]];
  }

  function spawnPiece(kind) {
    if (kind === 'I') return { kind, x: 3, y: 17, rot: 0 };
    return { kind, x: 4, y: 19, rot: 0 };
  }

  class TetrisClientGame {
    constructor(seed, callbacks) {
      this.callbacks = callbacks;
      this.reset(seed);
    }

    reset(seed) {
      this.cells = Array.from({ length: TOTAL_ROWS }, () => new Uint8Array(COLS));
      this.bag = new BagRng(seed);
      this.hold = null;
      this.holdUsed = false;
      this.b2b = false;
      this.combo = null;
      this.linesClearedTotal = 0;
      this.alive = true;
      this.lastRotate = false;
      this.lastKickIdx = 0;
      this.gravityFrames = 60;
      this.gravityFrameAccum = 0;
      this.softDropping = false;
      this.lockDelayMs = 0;
      this.lockResets = 0;
      this.active = spawnPiece(this.bag.pop());
    }

    setGravity(level, framesPerRow) {
      this.gravityLevel = level;
      this.gravityFrames = Math.max(1, framesPerRow);
    }

    fits(piece) {
      for (const [dx, dy] of pieceCells(piece.kind, piece.rot)) {
        const x = piece.x + dx;
        const y = piece.y + dy;
        if (x < 0 || x >= COLS || y < 0 || y >= TOTAL_ROWS) return false;
        if (this.cells[y][x] !== 0) return false;
      }
      return true;
    }

    isGrounded() {
      return !this.fits({ ...this.active, y: this.active.y - 1 });
    }

    resetLockIfMoved() {
      if (this.lockDelayMs > 0 && this.lockResets < 15) {
        this.lockDelayMs = 0;
        this.lockResets++;
      }
    }

    move(dx, dy, meta = {}) {
      if (!this.alive) return false;
      const cand = { ...this.active, x: this.active.x + dx, y: this.active.y + dy };
      if (this.fits(cand)) {
        this.active = cand;
        this.lastRotate = false;
        this.lastKickIdx = 0;
        if (dy === 0) this.resetLockIfMoved();
        if (!meta.silent) {
          if (dx !== 0 && this.callbacks.onMove) this.callbacks.onMove(dx);
          else if (dy < 0 && meta.isSoftDrop && this.callbacks.onSoftDrop) this.callbacks.onSoftDrop();
        }
        return true;
      }
      return false;
    }

    rotate(cw) {
      if (!this.alive) return false;
      const from = this.active.rot;
      const to = cw ? (from + 1) % 4 : (from + 3) % 4;
      const kicks = wallKicks(this.active.kind, from, to);
      for (let i = 0; i < kicks.length; i++) {
        const [kx, ky] = kicks[i];
        const cand = { kind: this.active.kind, x: this.active.x + kx, y: this.active.y + ky, rot: to };
        if (this.fits(cand)) {
          this.active = cand;
          this.lastRotate = true;
          this.lastKickIdx = i;
          this.resetLockIfMoved();
          if (this.callbacks.onRotate) this.callbacks.onRotate(cw);
          return true;
        }
      }
      return false;
    }

    holdPiece() {
      if (!this.alive || this.holdUsed) return false;
      const curr = this.active.kind;
      const nextKind = this.hold ? this.hold : this.bag.pop();
      this.hold = curr;
      this.holdUsed = true;
      this.lastRotate = false;
      this.lastKickIdx = 0;
      this.lockDelayMs = 0;
      this.lockResets = 0;
      const spawned = spawnPiece(nextKind);
      if (!this.fits(spawned)) {
        this.alive = false;
        this.callbacks.onTopOut();
        return false;
      }
      this.active = spawned;
      if (this.callbacks.onHold) this.callbacks.onHold();
      return true;
    }

    hardDrop() {
      if (!this.alive) return;
      while (this.move(0, -1, { silent: true })) {}
      if (this.callbacks.onHardDrop) this.callbacks.onHardDrop();
      this.lockActive({ fromHardDrop: true });
    }

    ghostY() {
      let y = this.active.y;
      while (this.fits({ ...this.active, y: y - 1 })) y--;
      return y;
    }

    detectTSpin() {
      if (this.active.kind !== 'T' || !this.lastRotate) return [false, false];
      const isFilled = (dx, dy) => {
        const x = this.active.x + dx;
        const y = this.active.y + dy;
        if (x < 0 || x >= COLS || y < 0 || y >= TOTAL_ROWS) return true;
        return this.cells[y][x] !== 0;
      };
      const corners = [[-1, 1], [1, 1], [-1, -1], [1, -1]];
      const filled = corners.filter(([dx, dy]) => isFilled(dx, dy)).length;
      if (filled < 3) return [false, false];
      const front = [
        [[-1, 1], [1, 1]],
        [[1, 1], [1, -1]],
        [[-1, -1], [1, -1]],
        [[-1, 1], [-1, -1]],
      ][this.active.rot % 4];
      const frontFilled = isFilled(...front[0]) && isFilled(...front[1]);
      const isMini = !frontFilled && this.lastKickIdx !== 4;
      return [true, isMini];
    }

    lockActive(opts = {}) {
      if (!this.alive) return;
      const color = PIECE_IDS[this.active.kind];
      const [isTspin, isMini] = this.detectTSpin();
      let allAboveVisible = true;

      for (const [dx, dy] of pieceCells(this.active.kind, this.active.rot)) {
        const x = this.active.x + dx;
        const y = this.active.y + dy;
        if (y < VISIBLE_ROWS) allAboveVisible = false;
        if (y >= 0 && y < TOTAL_ROWS && x >= 0 && x < COLS) {
          this.cells[y][x] = color;
        }
      }

      let cleared = 0;
      let writeRow = 0;
      for (let r = 0; r < TOTAL_ROWS; r++) {
        let full = true;
        for (let c = 0; c < COLS; c++) {
          if (this.cells[r][c] === 0) { full = false; break; }
        }
        if (full) {
          cleared++;
        } else {
          if (writeRow !== r) this.cells[writeRow] = this.cells[r];
          writeRow++;
        }
      }
      for (let r = writeRow; r < TOTAL_ROWS; r++) {
        this.cells[r] = new Uint8Array(COLS);
      }

      this.linesClearedTotal += cleared;

      let clearKind = 'none';
      if (isTspin && isMini && cleared === 1) clearKind = 't_spin_mini_single';
      else if (isTspin && isMini && cleared === 2) clearKind = 't_spin_mini_double';
      else if (isTspin && !isMini && cleared === 1) clearKind = 't_spin_single';
      else if (isTspin && !isMini && cleared === 2) clearKind = 't_spin_double';
      else if (isTspin && !isMini && cleared === 3) clearKind = 't_spin_triple';
      else if (cleared === 1) clearKind = 'single';
      else if (cleared === 2) clearKind = 'double';
      else if (cleared === 3) clearKind = 'triple';
      else if (cleared === 4) clearKind = 'tetris';

      const isDifficult =
        clearKind === 'tetris' ||
        clearKind.startsWith('t_spin');
      const wasB2bBefore = this.b2b;
      let comboAtClear = 0;
      if (cleared > 0) {
        this.combo = this.combo === null ? 0 : this.combo + 1;
        comboAtClear = this.combo;
        this.b2b = isDifficult;
      } else {
        this.combo = null;
      }

      let perfectClear = false;
      if (cleared > 0) {
        perfectClear = true;
        outer: for (let r = 0; r < TOTAL_ROWS; r++) {
          for (let c = 0; c < COLS; c++) {
            if (this.cells[r][c] !== 0) { perfectClear = false; break outer; }
          }
        }
      }

      if (!opts.fromHardDrop && cleared === 0 && this.callbacks.onLock) {
        this.callbacks.onLock();
      }

      this.callbacks.onPieceLocked({
        clear_kind: clearKind,
        perfect_clear: perfectClear,
        was_b2b: wasB2bBefore,
        combo: comboAtClear,
        lines_cleared_total: this.linesClearedTotal,
      });

      if (allAboveVisible) {
        this.alive = false;
        this.callbacks.onTopOut();
        return;
      }

      const nextPiece = spawnPiece(this.bag.pop());
      this.holdUsed = false;
      this.lastRotate = false;
      this.lastKickIdx = 0;
      this.lockDelayMs = 0;
      this.lockResets = 0;
      this.gravityFrameAccum = 0;

      if (!this.fits(nextPiece)) {
        this.alive = false;
        this.callbacks.onTopOut();
        return;
      }
      this.active = nextPiece;
    }

    insertGarbage(lines, holeCol, holeCols) {
      const count = Array.isArray(holeCols) && holeCols.length > 0 ? holeCols.length : lines;
      if (!this.alive || count <= 0) return;
      for (let r = TOTAL_ROWS - count; r < TOTAL_ROWS; r++) {
        for (let c = 0; c < COLS; c++) {
          if (this.cells[r][c] !== 0) {
            this.alive = false;
            this.callbacks.onTopOut();
            return;
          }
        }
      }
      for (let r = TOTAL_ROWS - 1; r >= count; r--) {
        this.cells[r] = this.cells[r - count];
      }
      for (let r = 0; r < count; r++) {
        const row = new Uint8Array(COLS).fill(8);
        const hc = Array.isArray(holeCols) && holeCols.length > r ? holeCols[r] : holeCol;
        row[((hc % COLS) + COLS) % COLS] = 0;
        this.cells[r] = row;
      }
      while (!this.fits(this.active)) {
        this.active.y += 1;
        if (this.active.y >= VISIBLE_ROWS + 6) {
          this.alive = false;
          this.callbacks.onTopOut();
          return;
        }
      }
    }

    step(dtMs) {
      if (!this.alive) return;
      const framesDelta = (dtMs / 1000) * 60;
      this.gravityFrameAccum += framesDelta;
      const effectiveFrames = this.softDropping
        ? Math.min(this.gravityFrames, this.gravityLevel <= 2 ? 3 : this.gravityLevel <= 4 ? 2 : 1)
        : this.gravityFrames;

      while (this.gravityFrameAccum >= effectiveFrames) {
        this.gravityFrameAccum -= effectiveFrames;
        if (this.move(0, -1, { isSoftDrop: this.softDropping })) {
          this.lockDelayMs = 0;
        } else {
          break;
        }
      }

      if (this.isGrounded()) {
        this.lockDelayMs += dtMs;
        if (this.lockDelayMs >= 500) {
          this.lockActive();
        }
      } else {
        this.lockDelayMs = 0;
      }
    }

    stackHeight() {
      for (let r = TOTAL_ROWS - 1; r >= 0; r--) {
        for (let c = 0; c < COLS; c++) {
          if (this.cells[r][c] !== 0) return Math.min(20, r + 1);
        }
      }
      return 0;
    }

    snapshot200() {
      const out = new Array(200);
      const activeCoords = this.alive
        ? pieceCells(this.active.kind, this.active.rot).map(([dx, dy]) => [this.active.x + dx, this.active.y + dy])
        : [];
      const activeColor = PIECE_IDS[this.active.kind];
      let idx = 0;
      for (let r = VISIBLE_ROWS - 1; r >= 0; r--) {
        for (let c = 0; c < COLS; c++) {
          let v = this.cells[r][c];
          if (v === 0) {
            for (const [ax, ay] of activeCoords) {
              if (ax === c && ay === r) { v = activeColor; break; }
            }
          }
          out[idx++] = v;
        }
      }
      return out;
    }

    drawBoard(canvas) {
      const ctx = canvas.getContext('2d');
      const w = canvas.width;
      const h = canvas.height;
      const cw = w / COLS;
      const ch = h / VISIBLE_ROWS;

      ctx.fillStyle = '#090b0f';
      ctx.fillRect(0, 0, w, h);

      // Grid lines
      ctx.strokeStyle = 'rgba(255,255,255,0.075)';
      ctx.lineWidth = 1;
      for (let c = 1; c < COLS; c++) {
        ctx.beginPath();
        ctx.moveTo(c * cw, 0);
        ctx.lineTo(c * cw, h);
        ctx.stroke();
      }
      for (let r = 1; r < VISIBLE_ROWS; r++) {
        ctx.beginPath();
        ctx.moveTo(0, r * ch);
        ctx.lineTo(w, r * ch);
        ctx.stroke();
      }

      // Locked cells
      for (let r = 0; r < VISIBLE_ROWS; r++) {
        const screenRow = VISIBLE_ROWS - 1 - r;
        for (let c = 0; c < COLS; c++) {
          const v = this.cells[r][c];
          if (v !== 0) {
            drawCell(ctx, c * cw, screenRow * ch, cw, ch, COLORS[v], 1);
          }
        }
      }

      if (this.alive) {
        // Ghost piece
        const gy = this.ghostY();
        const gColor = COLORS[PIECE_IDS[this.active.kind]];
        for (const [dx, dy] of pieceCells(this.active.kind, this.active.rot)) {
          const x = this.active.x + dx;
          const y = gy + dy;
          if (y >= 0 && y < VISIBLE_ROWS) {
            const sr = VISIBLE_ROWS - 1 - y;
            ctx.strokeStyle = gColor;
            ctx.globalAlpha = 0.35;
            ctx.lineWidth = 1.5;
            ctx.strokeRect(x * cw + 2, sr * ch + 2, cw - 4, ch - 4);
            ctx.globalAlpha = 1;
          }
        }

        // Active piece
        for (const [dx, dy] of pieceCells(this.active.kind, this.active.rot)) {
          const x = this.active.x + dx;
          const y = this.active.y + dy;
          if (y >= 0 && y < VISIBLE_ROWS) {
            const sr = VISIBLE_ROWS - 1 - y;
            drawCell(ctx, x * cw, sr * ch, cw, ch, gColor, 1);
          }
        }
      }
    }

    drawMiniPiece(ctx, kind, cx, cy, size) {
      if (!kind) return;
      const color = COLORS[PIECE_IDS[kind]];
      const cells = pieceCells(kind, 0);
      let minX = 99, maxX = -99, minY = 99, maxY = -99;
      for (const [x, y] of cells) {
        if (x < minX) minX = x;
        if (x > maxX) maxX = x;
        if (y < minY) minY = y;
        if (y > maxY) maxY = y;
      }
      const pw = (maxX - minX + 1) * size;
      const ph = (maxY - minY + 1) * size;
      const ox = cx - pw / 2 - minX * size;
      const oy = cy - ph / 2 + maxY * size;
      for (const [x, y] of cells) {
        drawCell(ctx, ox + x * size, oy - y * size, size, size, color, 1);
      }
    }
  }

  function drawCell(ctx, x, y, w, h, color, alpha) {
    ctx.globalAlpha = alpha;
    ctx.fillStyle = color;
    ctx.fillRect(x + 1, y + 1, w - 2, h - 2);
    ctx.fillStyle = 'rgba(255,255,255,0.22)';
    ctx.fillRect(x + 1, y + 1, w - 2, Math.max(2, h * 0.16));
    ctx.globalAlpha = 1;
  }

  global.TetrisClientGame = TetrisClientGame;
  global.TETRIS_COLORS = COLORS;
  global.TETRIS_PIECE_IDS = PIECE_IDS;
  global.TETRIS_ID_TO_KIND = ID_TO_KIND;
})(window);
