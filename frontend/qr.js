// Lightweight zero-dependency QR Code generator (Byte mode, EC Level L, Versions 1..6)
// Renders directly onto an HTML5 <canvas> element so party QR codes work offline.
(function (global) {
  const EC_CODEWORDS_L = [0, 7, 10, 15, 20, 26, 18];
  const DATA_CODEWORDS_L = [0, 19, 34, 55, 80, 108, 136]; // Version 6 uses 2 blocks of 68 data + 18 EC (total 136 data? Wait: V6 L = 2*(68+18)=172)
  // Exact V1..V6 Level-L total codewords & single/double block split:
  // V1: 26 total = 19 data + 7 ec
  // V2: 44 total = 34 data + 10 ec
  // V3: 70 total = 55 data + 15 ec
  // V4: 100 total = 80 data + 20 ec
  // V5: 134 total = 108 data + 26 ec
  // V6: 172 total = 2 blocks of (68 data + 18 ec)
  const ALIGNMENT_CENTERS = [
    [],
    [],
    [6, 18],
    [6, 22],
    [6, 26],
    [6, 30],
    [6, 34],
  ];

  // GF(256) with primitive polynomial 0x11D
  const GF_EXP = new Uint8Array(512);
  const GF_LOG = new Uint8Array(256);
  {
    let x = 1;
    for (let i = 0; i < 255; i++) {
      GF_EXP[i] = x;
      GF_LOG[x] = i;
      x <<= 1;
      if (x & 0x100) x ^= 0x11d;
    }
    for (let i = 255; i < 512; i++) GF_EXP[i] = GF_EXP[i - 255];
  }

  function gfMul(a, b) {
    if (a === 0 || b === 0) return 0;
    return GF_EXP[GF_LOG[a] + GF_LOG[b]];
  }

  function rsGenerator(ecCount) {
    let poly = [1];
    for (let i = 0; i < ecCount; i++) {
      const next = new Array(poly.length + 1).fill(0);
      const factor = GF_EXP[i];
      for (let j = 0; j < poly.length; j++) {
        next[j] ^= poly[j];
        next[j + 1] ^= gfMul(poly[j], factor);
      }
      poly = next;
    }
    return poly;
  }

  function rsEncode(data, ecCount) {
    const gen = rsGenerator(ecCount);
    const res = new Uint8Array(data.length + ecCount);
    res.set(data);
    for (let i = 0; i < data.length; i++) {
      const coef = res[i];
      if (coef !== 0) {
        for (let j = 0; j < gen.length; j++) {
          res[i + j] ^= gfMul(gen[j], coef);
        }
      }
    }
    return res.slice(data.length);
  }

  function encodeDataBits(text, version) {
    const bytes = new TextEncoder().encode(text);
    const capacity = DATA_CODEWORDS_L[version];
    const bits = [];
    const pushBits = (val, len) => {
      for (let i = len - 1; i >= 0; i--) bits.push((val >> i) & 1);
    };
    pushBits(0b0100, 4); // Byte mode
    pushBits(bytes.length, 8); // Char count (8 bits for V1..V9)
    for (const b of bytes) pushBits(b, 8);
    const maxBits = capacity * 8;
    for (let i = 0; i < 4 && bits.length < maxBits; i++) bits.push(0);
    while (bits.length % 8 !== 0) bits.push(0);
    const out = [];
    for (let i = 0; i < bits.length; i += 8) {
      let byte = 0;
      for (let j = 0; j < 8; j++) byte = (byte << 1) | bits[i + j];
      out.push(byte);
    }
    let padIdx = 0;
    while (out.length < capacity) {
      out.push(padIdx % 2 === 0 ? 0xec : 0x11);
      padIdx++;
    }
    return new Uint8Array(out);
  }

  function buildFinalCodewords(text) {
    const byteLen = new TextEncoder().encode(text).length;
    let version = 1;
    while (version <= 6 && byteLen + 2 > DATA_CODEWORDS_L[version]) {
      version++;
    }
    if (version > 6) {
      throw new Error('URL too long for compact QR encoder');
    }
    const data = encodeDataBits(text, version);
    const ecCount = EC_CODEWORDS_L[version];
    let finalBytes;
    if (version === 6) {
      const b1 = data.slice(0, 68);
      const b2 = data.slice(68, 136);
      const ec1 = rsEncode(b1, ecCount);
      const ec2 = rsEncode(b2, ecCount);
      finalBytes = [];
      for (let i = 0; i < 68; i++) {
        finalBytes.push(b1[i], b2[i]);
      }
      for (let i = 0; i < ecCount; i++) {
        finalBytes.push(ec1[i], ec2[i]);
      }
    } else {
      const ec = rsEncode(data, ecCount);
      finalBytes = [...data, ...ec];
    }
    return { version, codewords: finalBytes };
  }

  function createMatrix(version) {
    const size = version * 4 + 17;
    const mod = Array.from({ length: size }, () => new Int8Array(size)); // 0=empty, 1=dark, -1=light
    const reserved = Array.from({ length: size }, () => new Uint8Array(size));

    function setMod(r, c, dark, isReserved = true) {
      if (r < 0 || r >= size || c < 0 || c >= size) return;
      mod[r][c] = dark ? 1 : -1;
      if (isReserved) reserved[r][c] = 1;
    }

    function placeFinder(r0, c0) {
      for (let r = -1; r <= 7; r++) {
        for (let c = -1; c <= 7; c++) {
          const rr = r0 + r;
          const cc = c0 + c;
          if (rr < 0 || rr >= size || cc < 0 || cc >= size) continue;
          const onBorder = r === -1 || r === 7 || c === -1 || c === 7;
          const dark =
            !onBorder &&
            (r === 0 || r === 6 || c === 0 || c === 6 || (r >= 2 && r <= 4 && c >= 2 && c <= 4));
          setMod(rr, cc, dark, true);
        }
      }
    }

    placeFinder(0, 0);
    placeFinder(0, size - 7);
    placeFinder(size - 7, 0);

    // Alignment patterns
    const centers = ALIGNMENT_CENTERS[version];
    for (const r of centers) {
      for (const c of centers) {
        if (reserved[r][c]) continue;
        for (let dr = -2; dr <= 2; dr++) {
          for (let dc = -2; dc <= 2; dc++) {
            const dark = Math.max(Math.abs(dr), Math.abs(dc)) !== 1;
            setMod(r + dr, c + dc, dark, true);
          }
        }
      }
    }

    // Timing patterns
    for (let i = 8; i < size - 8; i++) {
      const dark = i % 2 === 0;
      if (!reserved[6][i]) setMod(6, i, dark, true);
      if (!reserved[i][6]) setMod(i, 6, dark, true);
    }

    // Dark module + format placeholders
    setMod(4 * version + 9, 8, true, true);
    for (let i = 0; i < 9; i++) {
      if (i !== 6) {
        reserved[8][i] = 1;
        reserved[i][8] = 1;
      }
    }
    for (let i = 0; i < 8; i++) {
      reserved[8][size - 1 - i] = 1;
      reserved[size - 1 - i][8] = 1;
    }

    return { size, mod, reserved };
  }

  function formatBits(maskId) {
    // EC Level L = 01
    const data = (0b01 << 3) | maskId;
    let rem = data << 10;
    const poly = 0b10100110111;
    for (let i = 14; i >= 10; i--) {
      if ((rem >> i) & 1) rem ^= poly << (i - 10);
    }
    return ((data << 10) | rem) ^ 0b101010000010010;
  }

  function drawQrToCanvas(canvas, text) {
    const { version, codewords } = buildFinalCodewords(text);
    const { size, mod, reserved } = createMatrix(version);

    const bits = [];
    for (const byte of codewords) {
      for (let i = 7; i >= 0; i--) bits.push((byte >> i) & 1);
    }

    // Zig-zag bit placement
    let bitIdx = 0;
    let up = true;
    for (let col = size - 1; col > 0; col -= 2) {
      if (col === 6) col--;
      for (let i = 0; i < size; i++) {
        const row = up ? size - 1 - i : i;
        for (let dx = 0; dx < 2; dx++) {
          const c = col - dx;
          if (!reserved[row][c]) {
            const b = bitIdx < bits.length ? bits[bitIdx++] : 0;
            // Apply mask 0 ((row + col) % 2 === 0)
            const masked = (row + c) % 2 === 0 ? b ^ 1 : b;
            mod[row][c] = masked ? 1 : -1;
          }
        }
      }
      up = !up;
    }

    // Write format info for mask 0
    const fmt = formatBits(0);
    for (let i = 0; i < 6; i++) {
      const dark = ((fmt >> (14 - i)) & 1) === 1;
      mod[8][i] = dark ? 1 : -1;
      mod[size - 1 - i][8] = dark ? 1 : -1;
    }
    mod[8][7] = ((fmt >> 8) & 1) === 1 ? 1 : -1;
    mod[8][8] = ((fmt >> 7) & 1) === 1 ? 1 : -1;
    mod[7][8] = ((fmt >> 6) & 1) === 1 ? 1 : -1;
    for (let i = 0; i < 6; i++) {
      const dark = ((fmt >> (5 - i)) & 1) === 1;
      mod[5 - i][8] = dark ? 1 : -1;
    }
    for (let i = 0; i < 8; i++) {
      const dark = ((fmt >> (7 - i)) & 1) === 1;
      mod[8][size - 8 + i] = dark ? 1 : -1;
    }
    mod[size - 7][8] = ((fmt >> 8) & 1) === 1 ? 1 : -1;

    const ctx = canvas.getContext('2d');
    const quiet = 4;
    const scale = Math.max(2, Math.floor(canvas.width / (size + quiet * 2)));
    const totalPx = (size + quiet * 2) * scale;
    const offset = Math.floor((canvas.width - totalPx) / 2);

    ctx.fillStyle = '#ffffff';
    ctx.fillRect(0, 0, canvas.width, canvas.height);
    ctx.fillStyle = '#0f1217';
    for (let r = 0; r < size; r++) {
      for (let c = 0; c < size; c++) {
        if (mod[r][c] === 1) {
          ctx.fillRect(offset + (c + quiet) * scale, offset + (r + quiet) * scale, scale, scale);
        }
      }
    }
  }

  global.PartyQR = { drawQrToCanvas };
})(window);
