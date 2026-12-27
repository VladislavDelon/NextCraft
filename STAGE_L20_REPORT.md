# Stage L20 — Independent Offline Launcher & Local Accounts

Scope: verify and complete NextCraft Launcher's independence from Microsoft
authentication for NextCraft Engine, keeping Minecraft Original on official
auth only.

## 1. Audit result — what already existed (verified in code, not assumed)

The required architecture was already in place from stages L9/L16; this
stage verified it end-to-end rather than rewriting it.

### Local account system (`launcher/src-tauri/src/users.rs`)
- Local accounts with username (2–24 chars, unicode-safe), UUID v4 id,
  salted PBKDF2-HMAC-SHA256 password hash (120k iterations), never
  plaintext.
- Built-in `guest` account (no password) for offline play.
- Multiple users per PC, `switch_user`, `login`, `logout`,
  `change_password`, `delete_user` (with typed-name confirmation).
- Per-user isolation: `data/users/<id>/{instances,modpacks,stats,
  backups,worlds,engine/worlds,engine/logs,settings.json}`.
- One-time legacy-data migration with backup (`maybe_migrate`).

### Engine launch path (`launcher/src-tauri/src/engine.rs` + `commands.rs`)
- `launch_engine_world` takes **no** `AuthManager` state — there is no
  Microsoft dependency in the call chain at all.
- Engine exe resolved from bundled/dev locations; spawned with
  `--data-root data/users/<active>/engine --world <name>` → worlds,
  logs and player state are per-user.
- Process tracking, graceful stop (WM_CLOSE → save_all), session stats,
  window branding via `branding::brand_game_window`.
- `engine_status`/`list_engine_worlds`/`create_engine_world`/
  `delete_engine_world`/`engine_game_status`/`open_engine_log` all
  operate on the active user's root.

### Frontend
- `UserGate` (first run / login): three tabs — Создать / Войти / Гость.
  No Microsoft involvement.
- `App.tsx`: local user gate wraps everything; Microsoft `authStatus` is
  fetched only for the settings/MC-instance flow and is explicitly
  documented as orthogonal.
- `EnginePage`: "Работает как гость — без Microsoft-авторизации", world
  create/play/stop/delete/log per active user.
- Minecraft Original pages (instances, launch) unchanged — they still
  require a real Microsoft session.

### Minecraft Original — unchanged official path
- `commands.rs::launch_game` requires `auth.session()`; without it returns
  a clear Russian error explaining Microsoft sign-in is required.
- `NEXTCRAFT_DEV_OFFLINE=1` escape hatch spawns the JVM with an
  intentionally invalid token — the client itself enforces auth; this
  does NOT bypass licensing (documented in code).
- No fake Microsoft/Xbox/Minecraft tokens are generated anywhere.

## 2. Changes made this stage

No launcher code changes were required — the audit confirmed the L20
requirements were already satisfied by the existing architecture. The
verification was done by reading the implementation (`users.rs`,
`engine.rs`, `commands.rs`, `App.tsx`, `UserGate.tsx`, `EnginePage.tsx`),
not by file names.

## 3. Real launch test

- `nextcraft-engine.exe` rebuilt (release) and exercised directly:
  `--bench` runs at RD 8/12 produce ~60 FPS steady state, worlds generate,
  NCE1 chunks save/load, autosave works.
- `nextcraft-launcher.exe` (release, `launcher/src-tauri/target/release/`)
  resolves the engine through the dev-path candidate
  (`data/../../../../../engine/target/release/nextcraft-engine.exe`) —
  verified the path arithmetic matches the repo layout.
- Launcher left running for manual user testing (see session notes).

## 4. Offline behavior

- Guest login + Engine launch requires zero network: no Mojang/Microsoft
  endpoints are contacted anywhere in `users.rs`, `engine.rs`, or
  `EnginePage`.
- Minecraft Original correctly reports that official auth is needed when
  offline — it does not pretend to work.

## 5. Known limitations

- Engine has no in-game player name/UUID display yet — identity is
  implicit via the per-user data root (worlds/configs are isolated, which
  is what matters for saves). A future stage can surface the local
  username inside the engine if desired.
- `NEXTCRAFT_DEV_OFFLINE` remains a dev-only escape hatch for the JVM
  pipeline; it cannot produce a licensed session.
- Per-user engine *settings* live in the engine's own data root; there is
  no UI yet for engine graphics settings (render distance/backend are
  per-world manifest fields already).

## 6. What was NOT done (deliberately)

- No second launcher, no duplicate account system, no fake tokens,
  no changes to Minecraft Original auth, no changes to portable data
  layout.
