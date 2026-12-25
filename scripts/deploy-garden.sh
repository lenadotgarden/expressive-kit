#!/usr/bin/env bash
# Deploy a kit based app to a host without sudo (runs as the deploy user ON the host). Generic: the app is named by
# KIT_APP (default: the app directory name), every override uses the app's own prefix, e.g. COUNTER_DEPLOY_BASE.
#
#   scripts/deploy-garden.sh                       build everything locally (musl binary + web dist), deploy
#   scripts/deploy-garden.sh --binary B --web D    deploy a prebuilt static binary and web dist
#   scripts/deploy-garden.sh --artifacts DIR       DIR holds CI artifacts: DIR/<app>-server-arm64/<app>-server + DIR/web-dist
#   scripts/deploy-garden.sh --rollback            flip `current` back to the previous release and restart
#
# What it does (docs/DEPLOY.md of the app): copy into $BASE/releases/<UTC timestamp>/, take a pre-deploy backup, atomically
# flip the relative `current` symlink, write $BASE/restart.flag (the host's systemd path unit restarts the service on that
# file), wait for /healthz, roll back automatically if the new release does not become healthy, prune old releases.
#
# Environment (all optional; PFX is the upper case app name):
#   KIT_APP, KIT_ROOT (the app repository, default: git toplevel of the current directory)
#   KIT_WEB_BUILD (default: npm ci --prefer-offline && npm run wasm && npm run build, run in KIT_WEB_DIR, default web)
#   KIT_WEB_DIST (default: web/dist), KIT_CARGO_PACKAGE (default: <app>-server), KIT_TARGET (default aarch64-unknown-linux-musl)
#   PFX_DEPLOY_BASE (/var/lib/hermes/<app>), PFX_HEALTH_URL (http://127.0.0.1:3160/healthz), PFX_DATA_DIR
#   (/mnt/storage2/.garden-data/<app>), PFX_KEEP_RELEASES (5), PFX_HEALTH_TIMEOUT (60 s), PFX_BACKUP_FALLBACK_DIR
#   (/var/lib/hermes/<app>-backups), PFX_RESTART_CMD (extra command run after the flag is written; used by tests)
set -euo pipefail

ROOT="${KIT_ROOT:-$(git rev-parse --show-toplevel 2>/dev/null || pwd)}"
APP="${KIT_APP:-$(basename "$ROOT")}"
PFX="$(tr '[:lower:]-' '[:upper:]_' <<<"$APP")"
ov() { local n="${PFX}_$1"; printf '%s' "${!n:-$2}"; }   # ov NAME default: the app's own override, else the default
BASE="$(ov DEPLOY_BASE "/var/lib/hermes/$APP")"
HEALTH_URL="$(ov HEALTH_URL "http://127.0.0.1:3160/healthz")"
DATA_DIR="$(ov DATA_DIR "/mnt/storage2/.garden-data/$APP")"
KEEP="$(ov KEEP_RELEASES 5)"
TIMEOUT="$(ov HEALTH_TIMEOUT 60)"
BACKUP_FALLBACK_OVERRIDE="$(ov BACKUP_FALLBACK_DIR "")"
RESTART_CMD="$(ov RESTART_CMD "")"
SERVICE="$APP.service"
PKG="${KIT_CARGO_PACKAGE:-$APP-server}"
TARGET="${KIT_TARGET:-aarch64-unknown-linux-musl}"   # garden is aarch64
WEB_DIR="${KIT_WEB_DIR:-web}"
WEB_DIST="${KIT_WEB_DIST:-$WEB_DIR/dist}"
WEB_BUILD="${KIT_WEB_BUILD:-npm ci --prefer-offline && npm run wasm && npm run build}"

BIN="" WEB="" ARTIFACTS="" ROLLBACK=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --binary) BIN="$2"; shift 2 ;;
    --web) WEB="$2"; shift 2 ;;
    --artifacts) ARTIFACTS="$2"; shift 2 ;;
    --rollback) ROLLBACK=1; shift ;;
    -h|--help) sed -n '2,22p' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[deploy] %s\n' "$*"; }
die() { printf '[deploy] ERROR: %s\n' "$*" >&2; exit 1; }

current_release() { # name of the release `current` points at, empty if none
  local l
  l="$(readlink "$BASE/current" 2>/dev/null || true)"
  [[ -n "$l" ]] && basename "$l" || true
}

releases() { find "$BASE/releases" -mindepth 1 -maxdepth 1 -type d -printf '%f\n' | sort; }

invocation() { systemctl show -p InvocationID --value $SERVICE 2>/dev/null || true; }

flip() { # flip <release name>
  [[ -d "$BASE/releases/$1" ]] || die "release $1 does not exist"
  ln -sfn "releases/$1" "$BASE/current.new"
  mv -T "$BASE/current.new" "$BASE/current"   # rename(2): atomic
}

restart() {
  date +%s%N > "$BASE/restart.flag"   # open+write+close: triggers the host's restart path unit (PathChanged)
  if [[ -n "$RESTART_CMD" ]]; then bash -c "$RESTART_CMD"; fi
}

wait_healthy() { # wait_healthy <old invocation id or empty>
  local old="$1" deadline=$((SECONDS + TIMEOUT)) inv body
  while ((SECONDS < deadline)); do
    body="$(curl -fs --max-time 2 "$HEALTH_URL" 2>/dev/null || true)"
    if [[ "$body" == *'"status":"ok"'* ]]; then
      inv="$(invocation)"
      # When systemd is there, require that the service really restarted after the flag.
      if [[ -z "$old" || -z "$inv" || "$inv" != "$old" ]]; then return 0; fi
    fi
    sleep 1
  done
  return 1
}

[[ -d "$BASE" ]] || die "$BASE does not exist: is the host configuration of the app deployed (tmpfiles creates it)?"
mkdir -p "$BASE/releases"

if ((ROLLBACK)); then
  cur="$(current_release)"
  prev=""
  while read -r r; do
    [[ "$r" == "$cur" ]] && break
    prev="$r"
  done < <(releases)
  [[ -n "$prev" && "$prev" != "$cur" ]] || die "no release older than '$cur' to roll back to"
  log "rollback: $cur -> $prev"
  old="$(invocation)"; flip "$prev"; restart
  wait_healthy "$old" || die "still unhealthy after rollback, check: journalctl -u $APP -n 50"
  log "rolled back to $prev, healthy"
  exit 0
fi

# ---- inputs -------------------------------------------------------------------------------------
if [[ -n "$ARTIFACTS" ]]; then
  BIN="${BIN:-$ARTIFACTS/$APP-server-arm64/$APP-server}"
  WEB="${WEB:-$ARTIFACTS/web-dist}"
fi
if [[ -z "$BIN" ]]; then
  log "building the static musl binary ($TARGET)"
  (cd "$ROOT" && cargo build --release --locked -p "$PKG" --target "$TARGET")
  BIN="$ROOT/.target/$TARGET/release/$APP-server"
fi
if [[ -z "$WEB" ]]; then
  log "building the web app"
  (cd "$ROOT/$WEB_DIR" && bash -c "$WEB_BUILD")
  WEB="$ROOT/$WEB_DIST"
fi
[[ -f "$BIN" ]] || die "binary not found: $BIN"
[[ -f "$WEB/index.html" ]] || die "web dist has no index.html: $WEB"
chmod +x "$BIN" 2>/dev/null || true
VERSION_LINE="$("$BIN" --version)" || die "the binary does not run on this host: $BIN"
if command -v readelf >/dev/null; then
  prog="$(readelf -l "$BIN" 2>/dev/null || true)"
  [[ "$prog" != *INTERP* ]] || die "binary is dynamically linked (needs the musl build): $BIN"
fi

# ---- stage the release -----------------------------------------------------------------------------
TS="$(date -u +%Y%m%d-%H%M%S)"
REL="$BASE/releases/$TS"
[[ ! -e "$REL" ]] || die "release $TS already exists"
log "staging $REL ($VERSION_LINE)"
mkdir -p "$REL"
install -m 0755 "$BIN" "$REL/$APP-server"
cp -R "$WEB" "$REL/web"
{
  echo "$VERSION_LINE"
  echo "deployed_at=$TS"
  echo "git=$(git -C "$ROOT" rev-parse --short HEAD 2>/dev/null || echo unknown)"
  (cd "$REL" && sha256sum "$APP-server")
} > "$REL/RELEASE"

PREV="$(current_release)"
OLD_INV="$(invocation)"

# ---- pre-deploy backup (online, consistent) -----------------------------------------------------------
# 1. the server binary writes into $DATA_DIR/backups (needs a writable data dir: true for the service and for a login
#    shell, FALSE inside the agent sandbox where /mnt/storage2 is mounted read-only: "Read-only file system");
# 2. otherwise a read-only `VACUUM INTO` (sqlite3 CLI, works on a WAL database that cannot be written) lands in
#    $BACKUP_FALLBACK (default: next to the releases, on the writable root disk), verified with integrity_check.
# The reason of a failure is printed (it used to go to /dev/null, which hid the read-only mount).
BACKUP_FALLBACK="${BACKUP_FALLBACK_OVERRIDE:-$(dirname "$BASE")/$APP-backups}"
backup_note=""
if [[ -n "$PREV" && -x "$BASE/current/$APP-server" && -d "$DATA_DIR" ]]; then
  err="$(mktemp)"; ok=0
  mkdir -p "$DATA_DIR/backups" 2>>"$err" || true
  if env "${PFX}_DATA_DIR=$DATA_DIR" "$BASE/current/$APP-server" backup --out "$DATA_DIR/backups/pre-deploy-$TS.db" >/dev/null 2>>"$err"; then
    log "pre-deploy backup: $DATA_DIR/backups/pre-deploy-$TS.db"; ok=1
  elif command -v sqlite3 >/dev/null && [[ -f "$DATA_DIR/$APP.db" ]]; then
    log "backup into the data dir failed ($(tr '\n' ' ' <"$err" | cut -c1-160)): read-only snapshot instead"
    mkdir -p "$BACKUP_FALLBACK"
    out="$BACKUP_FALLBACK/pre-deploy-$TS.db"
    if sqlite3 "file:$DATA_DIR/$APP.db?mode=ro" "VACUUM INTO '$out'" 2>>"$err" \
      && [[ "$(sqlite3 "$out" 'PRAGMA integrity_check' 2>>"$err")" == ok ]]; then
      log "pre-deploy backup: $out ($(stat -c %s "$out") bytes, integrity ok)"; ok=1
      ls -1t "$BACKUP_FALLBACK"/pre-deploy-*.db 2>/dev/null | tail -n +11 | xargs -r rm -f   # keep the last 10
    else
      rm -f "$out"
    fi
  fi
  if ((!ok)); then
    log "WARNING: pre-deploy backup failed: $(tr '\n' ' ' <"$err" | cut -c1-300) (continuing: the nightly backup still exists)"
  fi
  rm -f "$err"
fi

# ---- flip, restart, verify -----------------------------------------------------------------------------
log "flip current -> $TS (previous: ${PREV:-none})"
flip "$TS"
restart
if wait_healthy "$OLD_INV"; then
  log "healthy: $HEALTH_URL"
else
  log "NOT healthy within ${TIMEOUT}s"
  if [[ -n "$PREV" ]]; then
    log "rolling back to $PREV"
    OLD_INV="$(invocation)"; flip "$PREV"; restart
    if wait_healthy "$OLD_INV"; then log "rolled back to $PREV, healthy"; else log "STILL unhealthy after rollback: journalctl -u $APP -n 50"; fi
  else
    log "no previous release to fall back to: journalctl -u $APP -n 50"
  fi
  exit 1
fi

# ---- prune: keep the newest $KEEP releases, never the current or the previous one --------------------------
mapfile -t all < <(releases)
if ((${#all[@]} > KEEP)); then
  for r in "${all[@]:0:${#all[@]}-KEEP}"; do
    [[ "$r" == "$TS" || "$r" == "$PREV" ]] && continue
    rm -rf "${BASE:?}/releases/$r" && log "pruned release $r"
  done
fi
log "done: $TS is live ($VERSION_LINE)"
