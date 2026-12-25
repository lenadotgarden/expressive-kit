#!/usr/bin/env bash
# Real-process smoke test of a kit based server: start the binary on a random port with a temp data dir, create
# tokens with the CLI, drive REST + sync + SSE + MCP (JSON-RPC) with curl, restart it to prove persistence, stop it
# gracefully. Generic: the app is described by environment variables (defaults: the counter example).
#
# Usage: scripts/smoke-server.sh [path/to/<app>-server]
#   KIT_APP              app name, default counter ({APP}-server binary, {APP^^}_* environment, token prefix below)
#   KIT_TOKEN_PREFIX     default cnt_
#   KIT_ROOT             the app repository (to find .target binaries), default the current directory
#   SMOKE_CREATE_CMD     a write command, default counter_create     SMOKE_CREATE_INPUT  default {"name":"Smoke"}
#   SMOKE_LIST_CMD       a read command, default counter_list
#   SMOKE_OP_KIND / SMOKE_OP_PAYLOAD   one valid wire op pushed through /sync/push (id placeholder: __ID__)
#   SMOKE_SKIP_KEEPALIVE=1 skips the 17 s SSE keep-alive check.
# Needs: bash, curl, jq.
set -euo pipefail

APP="${KIT_APP:-counter}"
PFX="$(tr '[:lower:]-' '[:upper:]_' <<<"$APP")"
TOKEN_PREFIX="${KIT_TOKEN_PREFIX:-cnt_}"
ROOT="${KIT_ROOT:-$PWD}"
CREATE_CMD="${SMOKE_CREATE_CMD:-counter_create}"
CREATE_INPUT="${SMOKE_CREATE_INPUT:-{\"name\":\"Smoke\"\}}"
LIST_CMD="${SMOKE_LIST_CMD:-counter_list}"
OP_KIND="${SMOKE_OP_KIND:-counter.create}"
OP_PAYLOAD="${SMOKE_OP_PAYLOAD:-{\"id\":\"__ID__\",\"name\":\"pushed\"\}}"

BIN="${1:-${KIT_BIN:-}}"
if [[ -z "$BIN" ]]; then
  for c in "$ROOT/.target/aarch64-unknown-linux-musl/release/$APP-server" \
           "$ROOT/.target/x86_64-unknown-linux-musl/release/$APP-server" \
           "$ROOT/.target/release/$APP-server" "$ROOT/.target/debug/$APP-server" "$ROOT/dist-bin/$APP-server"; do
    [[ -x "$c" ]] && BIN="$c" && break
  done
fi
if [[ -z "$BIN" ]]; then
  echo "no binary found; building (cargo build --release -p $APP-server)" >&2
  (cd "$ROOT" && cargo build --release -p "$APP-server")
  BIN="$ROOT/.target/release/$APP-server"
fi
[[ -x "$BIN" ]] || { echo "binary not executable: $BIN" >&2; exit 2; }

WORK="$(mktemp -d "${TMPDIR:-/tmp}/$APP-smoke.XXXXXX")"
PORT=""
for _ in $(seq 1 50); do
  p=$((20000 + RANDOM % 40000))
  if ! (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; then PORT=$p; break; fi
done
[[ -n "$PORT" ]] || { echo "no free port" >&2; exit 2; }
BASE="http://127.0.0.1:$PORT"
export "${PFX}_DATA_DIR=$WORK/data" "${PFX}_LISTEN=127.0.0.1:$PORT" "${PFX}_NO_BACKUP=1" "${PFX}_TIMEZONE=Europe/Paris"
mkdir -p "$WORK/web/assets"
echo "<!doctype html><title>$APP smoke</title><div id=app></div>" > "$WORK/web/index.html"
echo 'console.log(1)' > "$WORK/web/assets/app-abc123.js"
export "${PFX}_WEB_DIR=$WORK/web"

PID=""
PASS=0
cleanup() {
  [[ -n "$PID" ]] && kill "$PID" 2>/dev/null || true
  [[ -n "$PID" ]] && wait "$PID" 2>/dev/null || true
  [[ -n "${SSE_PID:-}" ]] && kill "$SSE_PID" 2>/dev/null || true
  rm -rf "$WORK"
}
trap cleanup EXIT

ok()   { PASS=$((PASS + 1)); printf '  ok   %s\n' "$1"; }
fail() { printf '  FAIL %s\n' "$1" >&2; [[ -f "$WORK/server.log" ]] && tail -20 "$WORK/server.log" >&2; exit 1; }
expect_eq() {
  local shown=${3:0:50}
  shown=${shown//$'\n'/ }
  if [[ "$2" == "$3" ]]; then ok "$1 (= $shown)"; else fail "$1: expected '${3:0:300}', got '${2:0:300}'"; fi
}

start_server() {
  "$BIN" serve >"$WORK/server.log" 2>&1 &
  PID=$!
  for _ in $(seq 1 100); do
    curl -fs "$BASE/healthz" >/dev/null 2>&1 && return 0
    kill -0 "$PID" 2>/dev/null || fail "server exited early"
    sleep 0.1
  done
  fail "server did not become healthy"
}
stop_server() {
  kill -TERM "$PID"
  local rc=0
  wait "$PID" || rc=$?
  PID=""
  expect_eq "graceful shutdown exit code" "$rc" "0"
}

api() { # method path token [json] [extra curl args...]
  local m=$1 p=$2 t=$3 b=${4:-}
  shift 4 2>/dev/null || shift $#
  if [[ -n "$b" ]]; then
    curl -s -X "$m" "$BASE$p" -H "Authorization: Bearer $t" -H 'content-type: application/json' -d "$b" "$@"
  else
    curl -s -X "$m" "$BASE$p" -H "Authorization: Bearer $t" "$@"
  fi
}
code() { # method path token [json] -> http status
  local m=$1 p=$2 t=$3 b=${4:-}
  if [[ -n "$b" ]]; then
    curl -s -o /dev/null -w '%{http_code}' -X "$m" "$BASE$p" -H "Authorization: Bearer $t" -H 'content-type: application/json' -d "$b"
  else
    curl -s -o /dev/null -w '%{http_code}' -X "$m" "$BASE$p" -H "Authorization: Bearer $t"
  fi
}
mcp() { # token method params-json
  curl -s -X POST "$BASE/mcp" -H "Authorization: Bearer $1" -H 'content-type: application/json' \
    -H 'accept: application/json, text/event-stream' -H 'mcp-protocol-version: 2025-11-25' \
    -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$2\",\"params\":$3}"
}
cmd() { api POST "/api/v1/commands/$1" "$2" "${3:-{\}}" "${@:4}"; }

echo "binary: $BIN"
echo "version: $("$BIN" --version)"
echo "== tokens (CLI)"
ADMIN=$("$BIN" token create --name smoke-admin --scope admin 2>/dev/null)
WRITE=$("$BIN" token create --name smoke-write --scope write 2>/dev/null)
READ=$("$BIN" token create --name smoke-read --scope read 2>/dev/null)
[[ "$ADMIN" == ${TOKEN_PREFIX}* && ${#ADMIN} -eq $((${#TOKEN_PREFIX} + 52)) ]] && ok "token shape ${TOKEN_PREFIX} + 52 chars" || fail "token shape: $ADMIN"
"$BIN" token list >"$WORK/tokens.txt" 2>/dev/null
grep -q smoke-write "$WORK/tokens.txt" && ok "token list shows the token" || fail "token list"

echo "== server"
start_server
expect_eq "GET /healthz" "$(curl -s "$BASE/healthz")" '{"status":"ok"}'
expect_eq "no token -> 401" "$(curl -s -o /dev/null -w '%{http_code}' "$BASE/api/v1/meta")" "401"
expect_eq "problem+json content type" "$(curl -s -D- -o /dev/null "$BASE/api/v1/meta" | tr -d '\r' | awk -F': ' 'tolower($1)=="content-type"{print $2}')" "application/problem+json"
expect_eq "problem type carries the app" "$(curl -s "$BASE/api/v1/meta" | jq -r .type)" "urn:$APP:problem:unauthorized"
expect_eq "meta app" "$(api GET /api/v1/meta "$READ" | jq -r .app)" "$APP"
expect_eq "meta version" "$(api GET /api/v1/meta "$READ" | jq -r .version)" "$("$BIN" --version | awk '{print $2}')"

echo "== docs, OpenAPI, static web"
expect_eq "openapi version" "$(curl -s "$BASE/api/v1/openapi.json" | jq -r .openapi)" "3.1.0"
expect_eq "openapi has command paths" "$(curl -s "$BASE/api/v1/openapi.json" | jq '[.paths|keys[]|select(startswith("/api/v1/commands/"))]|length > 0')" "true"
expect_eq "/docs" "$(curl -s -o /dev/null -w '%{http_code}' "$BASE/docs")" "200"
expect_eq "SPA fallback" "$(curl -s "$BASE/some/deep/link" | grep -c 'id=app')" "1"
expect_eq "immutable asset" "$(curl -s -D- -o /dev/null "$BASE/assets/app-abc123.js" | tr -d '\r' | awk -F': ' 'tolower($1)=="cache-control"{print $2}')" "public, max-age=31536000, immutable"
expect_eq "/api never falls back" "$(curl -s -o /dev/null -w '%{http_code}' "$BASE/api/v1/zzz")" "404"

echo "== REST: write, read, scopes, validation, idempotency"
CREATED=$(cmd "$CREATE_CMD" "$WRITE" "$CREATE_INPUT" -H 'Idempotency-Key: smoke-1')
[[ "$(jq -r '.output|type' <<<"$CREATED")" == object ]] && ok "$CREATE_CMD through the command endpoint" || { echo "$CREATED"; fail "$CREATE_CMD"; }
AGAIN=$(cmd "$CREATE_CMD" "$WRITE" "$CREATE_INPUT" -H 'Idempotency-Key: smoke-1')
expect_eq "same Idempotency-Key replays the first answer" "$(jq -S . <<<"$AGAIN")" "$(jq -S . <<<"$CREATED")"
expect_eq "read token cannot write" "$(code POST "/api/v1/commands/$CREATE_CMD" "$READ" "$CREATE_INPUT")" "403"
expect_eq "bad input -> 422/400 with a code" "$(cmd "$CREATE_CMD" "$WRITE" '{"name":3}' | jq -r .code)" "bad_input"
expect_eq "unknown command -> 404" "$(code POST /api/v1/commands/nope "$WRITE" '{}')" "404"
LISTED=$(cmd "$LIST_CMD" "$READ" '{}')
[[ "$(jq -r '.output|type' <<<"$LISTED")" == object ]] && ok "$LIST_CMD through the command endpoint" || fail "$LIST_CMD"

echo "== sync: push, pull, SSE"
DEV=00000000-0000-7000-8000-0000000000e1
NOWMS=$(( $(date +%s) * 1000 ))
OPID=0190ffff-0000-7000-8000-000000000001
PAYLOAD="${OP_PAYLOAD//__ID__/$OPID}"
OP=$(jq -nc --arg id "$OPID" --arg dev "$DEV" --arg kind "$OP_KIND" --argjson payload "$PAYLOAD" --argjson now "$NOWMS" '{id:$id,device:$dev,hlc:(("000000000000000"+($now|tostring))[-15:]+"-00000-"+$dev),recorded_at:$now,occurred_at:$now,tz_offset_min:60,local_date:"2026-12-19",kind:$kind,payload:$payload,v:1}')
PUSH=$(api POST /api/v1/sync/push "$WRITE" "$(jq -nc --arg d "$DEV" --argjson op "$OP" '{device_id:$d,ops:[$op]}')")
expect_eq "push accepted" "$(jq -r '.accepted[0]' <<<"$PUSH")" "$OPID"
PUSH2=$(api POST /api/v1/sync/push "$WRITE" "$(jq -nc --arg d "$DEV" --argjson op "$OP" '{device_id:$d,ops:[$op]}')")
expect_eq "push retry is a duplicate" "$(jq -r '.duplicates[0]' <<<"$PUSH2")" "$OPID"
FUTURE=$(jq -c --argjson f "$((NOWMS + 90000000))" '.id="0190ffff-0000-7000-8000-000000000002"|.hlc=(("000000000000000"+($f|tostring))[-15:]+"-00000-"+.device)' <<<"$OP")
BAD=$(jq -nc --arg d "$DEV" --argjson op "$FUTURE" '{device_id:$d,ops:[$op]}')
expect_eq "HLC 25h ahead is rejected" "$(api POST /api/v1/sync/push "$WRITE" "$BAD" | jq -r '.rejected[0].code')" "hlc_in_future"
FORGED=$(jq -c '.id="0190ffff-0000-7000-8000-000000000003"|.seal={seq:1,prev_hash:("0"*64),hash:("f"*64)}' <<<"$OP")
expect_eq "a forged seal is refused" "$(api POST /api/v1/sync/push "$WRITE" "$(jq -nc --arg d "$DEV" --argjson op "$FORGED" '{device_id:$d,ops:[$op]}')" | jq -r '.rejected[0].code')" "sealed_forbidden"
PULL=$(api GET "/api/v1/sync/pull?after=0&limit=1" "$READ")
expect_eq "pull page size" "$(jq '.ops|length' <<<"$PULL")" "1"
expect_eq "pull has_more" "$(jq -r .has_more <<<"$PULL")" "true"
expect_eq "pull everything" "$(api GET "/api/v1/sync/pull?after=0&limit=2000" "$READ" | jq '.ops|length')" "$(api GET /api/v1/meta "$READ" | jq -r .op_count)"
( curl -sN --max-time 4 "$BASE/api/v1/sync/events" -H "Authorization: Bearer $READ" > "$WORK/sse.txt" 2>/dev/null || true ) &
SSE_PID=$!
sleep 0.8
cmd "$CREATE_CMD" "$WRITE" "$CREATE_INPUT" >/dev/null
wait "$SSE_PID" 2>/dev/null || true
SSE_PID=""
grep -q '^event: ops-available' "$WORK/sse.txt" && ok "SSE delivered ops-available" || { cat "$WORK/sse.txt"; fail "SSE"; }
expect_eq "SSE carries the new cursor" "$(grep '^data:' "$WORK/sse.txt" | tail -1 | sed 's/^data: *//' | jq .cursor)" "$(api GET /api/v1/meta "$READ" | jq -r .cursor)"
if [[ -z "${SMOKE_SKIP_KEEPALIVE:-}" ]]; then
  curl -sN --max-time 17 "$BASE/api/v1/sync/events" -H "Authorization: Bearer $READ" > "$WORK/sse2.txt" 2>/dev/null || true
  grep -q '^: keep-alive' "$WORK/sse2.txt" && ok "SSE keep-alive comment after 15 s" || { cat "$WORK/sse2.txt"; fail "SSE keep-alive"; }
fi

echo "== MCP (JSON-RPC over streamable HTTP, stateless)"
expect_eq "mcp without token" "$(curl -s -o /dev/null -w '%{http_code}' -X POST "$BASE/mcp" -d '{}')" "401"
expect_eq "mcp with a foreign Origin" "$(curl -s -o /dev/null -w '%{http_code}' -X POST "$BASE/mcp" -H "Authorization: Bearer $WRITE" -H 'Origin: https://evil.example' -d '{}')" "403"
INIT=$(mcp "$WRITE" initialize '{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"smoke","version":"0"}}')
expect_eq "initialize capabilities" "$(jq -r '.result.capabilities|keys|join(",")' <<<"$INIT")" "prompts,resources,tools"
TOOLS=$(mcp "$ADMIN" tools/list '{}')
expect_eq "tools/list (admin) = the command table" "$(jq '.result.tools|length' <<<"$TOOLS")" "$(curl -s "$BASE/api/v1/openapi.json" | jq '[.paths|keys[]|select(startswith("/api/v1/commands/"))]|length')"
expect_eq "tool $CREATE_CMD present" "$(jq -r --arg n "$CREATE_CMD" '[.result.tools[].name]|index($n)!=null' <<<"$TOOLS")" "true"
CALL=$(mcp "$WRITE" tools/call "{\"name\":\"$CREATE_CMD\",\"arguments\":$CREATE_INPUT}")
expect_eq "tools/call $CREATE_CMD isError" "$(jq -r '.result.isError // false' <<<"$CALL")" "false"
DENY=$(mcp "$READ" tools/call "{\"name\":\"$CREATE_CMD\",\"arguments\":$CREATE_INPUT}")
expect_eq "read token denied write tool" "$(jq -r '.result.content[0].text|fromjson|.code' <<<"$DENY")" "forbidden"
expect_eq "MCP == REST for $LIST_CMD" "$(mcp "$READ" tools/call "{\"name\":\"$LIST_CMD\",\"arguments\":{}}" | jq -S '.result.structuredContent')" "$(cmd "$LIST_CMD" "$READ" | jq -S .output)"

echo "== admin: tokens, backup, export/import, chain"
NEWTOK=$(api POST /api/v1/tokens "$ADMIN" '{"name":"via-api","scope":"read"}')
SECRET=$(jq -r .token <<<"$NEWTOK")
expect_eq "created token works" "$(code GET /api/v1/meta "$SECRET")" "200"
api DELETE "/api/v1/tokens/$(jq -r .id <<<"$NEWTOK")" "$ADMIN" >/dev/null
expect_eq "revoked token rejected" "$(code GET /api/v1/meta "$SECRET")" "401"
mkdir -p "$WORK/bk"
BK=$(env "${PFX}_BACKUP_DIR=$WORK/bk" bash -c "$(declare -f api); BASE='$BASE'; api POST /api/v1/admin/backup '$ADMIN'")
expect_eq "backup endpoint writes a file" "$(test -s "$(jq -r .path <<<"$BK")" && echo yes)" "yes"
"$BIN" backup --out "$WORK/cli-backup.db" >/dev/null && ok "CLI backup (VACUUM INTO + integrity check) while the server runs" || fail "CLI backup"
"$BIN" verify >/dev/null 2>&1 && ok "CLI verify (integrity + sealed chain)" || fail "CLI verify"
expect_eq "chain endpoint" "$(api GET /api/v1/chain "$READ" | jq -r .ok)" "true"
api GET /api/v1/export "$ADMIN" > "$WORK/export.json"
expect_eq "export op_count matches meta" "$(jq .op_count "$WORK/export.json")" "$(api GET /api/v1/meta "$READ" | jq -r .op_count)"
LIST_BEFORE=$(cmd "$LIST_CMD" "$READ" | jq -S .output)

echo "== restart: state is rebuilt from SQLite"
stop_server
start_server
expect_eq "state identical after restart" "$(cmd "$LIST_CMD" "$READ" | jq -S .output)" "$LIST_BEFORE"
expect_eq "tokens survive restart" "$(code GET /api/v1/meta "$READ")" "200"

echo "== restore the CLI backup into a fresh data dir and read it"
stop_server
RESTORED="$WORK/restored"
env "${PFX}_DATA_DIR=$RESTORED" "$BIN" restore "$WORK/cli-backup.db" >/dev/null && ok "restore verified backup" || fail "restore"
env "${PFX}_DATA_DIR=$RESTORED" "$BIN" export --out "$WORK/restored-export.json" && ok "export from the restored database" || fail "export"
expect_eq "restored op count" "$(jq .op_count "$WORK/restored-export.json")" "$(jq .op_count "$WORK/export.json")"

printf '\nSMOKE OK: %d checks passed\n' "$PASS"
