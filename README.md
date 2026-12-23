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
HOST_PASSWORD="dev-password" cargo run
```
(If `HOST_PASSWORD` is omitted, the server generates a random one-time password at startup and prints it in the terminal logs.)

Open `http://localhost:8080`:
- **TV Screen:** Enter the host password to unlock **Create TV Room** and the **Open Lobbies** manager, then create a room to show the 4-letter code, QR code, bot controls, and live 20-board arena.
- **Phone Players:** Scan the QR code or open `play.html?code=<CODE>` (no host password required for guests).

## Hosting Frontend on GitHub Pages
1. Push this repo to GitHub on `main`.
2. In GitHub **Settings → Pages → Build and deployment**, set **Source** to **GitHub Actions**.
3. The included [`.github/workflows/pages.yml`](.github/workflows/pages.yml) publishes `frontend/` automatically to `https://<user>.github.io/<repo>/`.
4. The frontend always connects to the configured backend URL in [`frontend/config.js`](frontend/config.js) (`https://tetris-party-omega-1029215148482.us-west1.run.app`).

## Hosting Backend (Cloud Run)
```bash
# Store your chosen host password in Secret Manager once:
printf '%s' 'choose-a-strong-password' | gcloud secrets create tetris-party-omega-host-password --data-file=- --quiet

CLOUDSDK_CORE_INTERACTIVE_UX_STYLE=OFF gcloud run deploy tetris-party-omega \
  --source . \
  --region us-west1 \
  --allow-unauthenticated \
  --session-affinity \
  --max-instances 1 \
  --update-env-vars "ACTIVE_UNTIL=2027-02-01T07:59:59Z" \
  --update-secrets "HOST_PASSWORD=tetris-party-omega-host-password:latest" \
  --labels=managed-by=antigravity \
  --quiet
```
> Keep `--max-instances 1` so all phones and the TV in a lobby share the same in-memory Rust room actors. If you add `--min-instances 1` during your event to avoid cold starts, reset it to `--min-instances 0` (or delete the service) after Jan 31 so Cloud Run doesn't bill for an idle warm instance.

### Security & Resource Environment Variables
| Variable | Default | Purpose |
| --- | --- | --- |
| `HOST_PASSWORD` | Random 12-char password logged at startup | Password required to create, view, control (TV), or clear lobbies. |
| `ACTIVE_UNTIL` | `2027-02-01T07:59:59Z` (Jan 31, 2027 11:59:59 PM PST) | UTC cutoff timestamp (`YYYY-MM-DDTHH:MM:SSZ`, `YYYY-MM-DD`, epoch seconds, or `none` to disable). |
| `MAX_ROOMS` | `10` | Maximum concurrent open lobbies. |
| `ROOM_IDLE_EMPTY_SECS` | `600` (10 min) | Auto-closes lobbies with 0 TVs and 0 connected humans after this duration. |
| `ROOM_MAX_LIFETIME_SECS` | `14400` (4 hours) | Hard maximum lifetime for any lobby. |
| `ALLOWED_ORIGINS` | `https://jeffreyxchan.github.io`, Cloud Run origin, `localhost:8080` | Comma-separated extra CORS origins to allow. |
