# Tetris Party Omega

A Jackbox-style multiplayer Tetris battle game in a **single repository**:
- **`src/`** — High-throughput **Rust (`axum` + `tokio`)** WebSocket room server with official *Tetris 99* battle rules and AI bots.
- **`frontend/`** — Zero-build static HTML/CSS/Canvas client designed for **GitHub Pages** hosting (works cross-origin against your Rust backend or directly from the Rust server).
- **`.github/workflows/pages.yml`** — Automatic GitHub Pages deployment for `frontend/`.
- **`Dockerfile`** — Multi-stage container build for Cloud Run, Fly.io, Railway, or any Docker host.

## Implemented *Tetris 99* Rules
- **SRS & T-Spin Detection:** 10×20 visible board (+20 buffer rows), 7-bag RNG, official SRS wall kicks, 3-corner T-Spin & Mini T-Spin detection, Hold, and 6 Next previews.
- **Line & Combo Tables:** Single (`0`), Double (`1`), Triple (`2`), Tetris (`4`), T-Spin Single/Double/Triple (`2`/`4`/`6`), Mini T-Spin Double (`1`), Back-to-Back (`+1`), Perfect Clear (`+4`), exact combo bonus (`+1` to `+5`), and `20`-line attack cap.
- **Multiple Attackers Bonus:** `+1`, `+3`, `+5`, `+7`, `+9` lines when targeted by `2`, `3`, `4`, `5`, or `6+` opponents.
- **Badges & KO Inheritance:** Earning KOs transfers `1 + victim_badges` badge bits (`+25%` at 2, `+50%` at 6, `+75%` at 14, `+100%` at 30).
- **3-Stage Garbage Meter:** `12`-line queue cap, Yellow → Red → Flashing fuses (`2.5s` / `1.5s` / `0.5s`), combo garbage blocking, and 1-chunk insertion per non-clearing lock.
- **5 Targeting Modes:** `Random`, `Attackers`, `KOs`, `Badges`, plus tapping any rival chip for `Manual` targeting.

## Local Development
```bash
cargo run
```
Open `http://localhost:8080`:
- **TV Screen:** Click **Create TV Room** to show the room code, QR code, bot controls, and live 20-board arena.
- **Phone Players:** Scan the QR code or open `play.html?code=<CODE>`.
- **Quick Solo Test:** Click **Launch Solo vs 19 Bots** to test player controls, TV spectator, and bots together.

## Hosting Frontend on GitHub Pages
1. Push this repo to GitHub on `main`.
2. In GitHub **Settings → Pages → Build and deployment**, set **Source** to **GitHub Actions**.
3. The included [`.github/workflows/pages.yml`](.github/workflows/pages.yml) publishes `frontend/` automatically to `https://<user>.github.io/<repo>/`.
4. Once your Rust backend is deployed on an `https://` URL:
   - Either set `DEFAULT_REMOTE_BACKEND` in [`frontend/config.js`](frontend/config.js) and push, **or**
   - Enter the backend URL in the **Game Server** bar on the home page—the TV's QR code automatically embeds `?server=...` so phones connect seamlessly.

## Hosting Backend (Cloud Run)
```bash
gcloud auth login
gcloud config set project YOUR_PROJECT_ID
gcloud run deploy tetris-party-omega \
  --source . \
  --region us-west1 \
  --allow-unauthenticated \
  --session-affinity \
  --min-instances 1 \
  --max-instances 1
```
> Keep `--max-instances 1` so all phones and the TV in a lobby share the same in-memory Rust room actors.
