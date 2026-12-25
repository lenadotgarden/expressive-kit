#!/usr/bin/env bash
# Build a kit based app for iOS and install it on a connected iPhone (or an iOS simulator). Run it ON THE MAC. Idempotent: every
# run rebuilds from the current checkout and reinstalls over the previous install (the app's data is kept).
#
#   scripts/ios-install.sh                       build + install + launch on the one paired iPhone
#   scripts/ios-install.sh --device "iPhone Air" pick a device by name or UDID
#   scripts/ios-install.sh --team ABCDE12345     signing team (default: the team Xcode already knows)
#   scripts/ios-install.sh --minimal             no App Group and no widget (use it if signing complains about them)
#   scripts/ios-install.sh --simulator [NAME]    unsigned debug build on a simulator (default "iPhone 17")
#   scripts/ios-install.sh --check               only run the preflight checks
#   scripts/ios-install.sh --no-launch           install but do not start it
#
# What it needs (the preflight tells you which is missing): Xcode with the iOS platform, `brew install xcodegen`, Node 22+,
# rustup targets aarch64-apple-ios (+ aarch64-apple-ios-sim for --simulator), and a built web app in web/dist. The
# web app is built on garden/CI (the wasm toolchain lives there); copy it over with
#   rsync -a garden:<app checkout>/web/dist/ web/dist/
# or build it here (`npm ci && npm run wasm && npm run build` in web/, needs the wasm-bindgen CLI of the app's version).
#
# Configuration (environment): KIT_ROOT (the app checkout, default: git toplevel), KIT_APP (default: its directory name),
# KIT_APP_TITLE (the .app name, default the capitalised app), KIT_BUNDLE_ID (default sh.lena.<app>), KIT_TAURI_DIR
# (default apps/tauri). The `--minimal` flag strips the blocks between `# kit:<name>:begin` and `# kit:<name>:end` markers
# of the app's generated project.yml (App Group, widget).
#
# Over ssh the login keychain is locked ("User interaction is not allowed"), so signing cannot work in that session.
# The script notices and re-runs itself inside the logged-in GUI session (a hidden Terminal launch), then prints the log.
# Free "Personal Team" accounts: the provisioning profile lasts 7 days, re-run this script to renew it.
set -euo pipefail

SELF="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")"
ROOT="${KIT_ROOT:-$(git rev-parse --show-toplevel 2>/dev/null || pwd)}"
APP_ID="${KIT_APP:-$(basename "$ROOT")}"
APP_TITLE="${KIT_APP_TITLE:-$(tr '[:lower:]' '[:upper:]' <<<"${APP_ID:0:1}")${APP_ID:1}}"
TAURI_DIR="${KIT_TAURI_DIR:-apps/tauri}"
TAURI_CLI="@tauri-apps/cli@2.13.1"
BUNDLE_ID="${KIT_BUNDLE_ID:-sh.lena.$APP_ID}"
ARGS=("$@")
DEVICE="" TEAM="${APPLE_DEVELOPMENT_TEAM:-}" MINIMAL=0 SIM=0 SIM_NAME="iPhone 17" CHECK=0 LAUNCH=1 IN_GUI=0

log() { printf '\033[1m[ios-install]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[ios-install] ERROR:\033[0m %s\n' "$*" >&2; exit 1; }

while [[ $# -gt 0 ]]; do
  case "$1" in
    --device) DEVICE="${2:?--device needs a name or UDID}"; shift 2 ;;
    --team) TEAM="${2:?--team needs a 10 character id}"; shift 2 ;;
    --minimal) MINIMAL=1; shift ;;
    --simulator) SIM=1; if [[ "${2:-}" != "" && "${2:-}" != --* ]]; then SIM_NAME="$2"; shift; fi; shift ;;
    --check) CHECK=1; shift ;;
    --no-launch) LAUNCH=0; shift ;;
    --in-gui) IN_GUI=1; shift ;;
    -h|--help) sed -n '2,30p' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) die "unknown argument: $1 (try --help)" ;;
  esac
done

export PATH="/opt/homebrew/bin:/usr/local/bin:$HOME/.cargo/bin:$PATH"
export HOMEBREW_NO_AUTO_UPDATE=1
[[ "$(uname -s)" == Darwin ]] || die "this script runs on macOS (it needs Xcode)"

# --- 0. signing needs the GUI session's unlocked keychain: hop into it when started over ssh -----------------------
if [[ "$SIM" == 0 && "$CHECK" == 0 && "$IN_GUI" == 0 && "$(launchctl managername 2>/dev/null || true)" != Aqua ]]; then
  log "not in the GUI session (ssh?): re-running inside it so codesign can reach the keychain"
  d="$(mktemp -d /tmp/$APP_ID-ios-install.XXXXXX)"
  argstr=""; if (( ${#ARGS[@]} )); then argstr="$(printf '%q ' "${ARGS[@]}")"; fi
  printf '#!/bin/zsh\nexport PATH="%s"\n/bin/bash %q --in-gui %s > %q/log 2>&1\necho $? > %q/done\nexit\n' \
    "$PATH" "$SELF" "$argstr" "$d" "$d" > "$d/run.command"
  chmod +x "$d/run.command"
  open -g -j -a Terminal "$d/run.command"
  while [[ ! -f "$d/done" ]]; do sleep 2; if [[ -f "$d/log" ]]; then tail -n +"${shown:-1}" "$d/log" | sed 's/^/  | /'; shown=$(($(wc -l < "$d/log") + 1)); fi; done
  tail -n +"${shown:-1}" "$d/log" | sed 's/^/  | /' || true
  rc="$(cat "$d/done")"; [[ "$rc" == 0 ]] || die "the GUI-session run failed (exit $rc), log: $d/log"
  exit 0
fi

# --- 1. preflight ------------------------------------------------------------------------------------------------
problems=()
need() { command -v "$1" >/dev/null 2>&1 || problems+=("$1 not found: $2"); }
need xcodebuild "install Xcode and run \`sudo xcode-select -s /Applications/Xcode.app/Contents/Developer\`"
need xcrun "install Xcode"
need xcodegen "brew install xcodegen"
need node "brew install node (Node 22+)"
need cargo "install rustup from https://rustup.rs"
need rustup "install rustup from https://rustup.rs"
if command -v node >/dev/null 2>&1 && (( $(node -p 'process.versions.node.split(".")[0]') < 22 )); then problems+=("Node $(node -v) is too old: need 22+"); fi
if command -v rustup >/dev/null 2>&1; then
  targets="$(rustup target list --installed 2>/dev/null || true)"
  want=aarch64-apple-ios; [[ "$SIM" == 1 ]] && want=aarch64-apple-ios-sim
  grep -qx "$want" <<<"$targets" || problems+=("rust target missing: rustup target add $want")
fi
[[ -f "$ROOT/web/dist/index.html" ]] || problems+=("web/dist is missing: see the header of this script (rsync it from garden, or build it)")
[[ -f "$ROOT/$TAURI_DIR/ios/project.yml.hbs" ]] || problems+=("run this script from the app checkout ($TAURI_DIR/ios not found)")
if (( ${#problems[@]} )); then printf '\033[1;31m[ios-install] preflight failed:\033[0m\n' >&2; printf '  - %s\n' "${problems[@]}" >&2; exit 1; fi
log "preflight ok ($(xcodebuild -version | head -1), $(rustc --version | cut -d' ' -f1-2), node $(node -v))"
[[ "$CHECK" == 1 ]] && exit 0

# --- 2. destination ----------------------------------------------------------------------------------------------
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
if [[ "$SIM" == 1 ]]; then
  UDID="$(xcrun simctl list devices available -j | node -e 'const j=JSON.parse(require("fs").readFileSync(0,"utf8"));const n=process.argv[1];for(const [rt,ds] of Object.entries(j.devices))for(const d of ds)if(d.name===n&&d.isAvailable){console.log(d.udid);process.exit(0)}' "$SIM_NAME" || true)"
  [[ -n "$UDID" ]] || die "no available simulator named \"$SIM_NAME\" (see: xcrun simctl list devices available)"
  log "simulator $SIM_NAME ($UDID)"
else
  xcrun devicectl list devices --json-output "$tmp/devices.json" >/dev/null 2>&1 || die "xcrun devicectl failed: is Xcode 15+ selected (xcode-select -p)?"
  UDID="$(node -e '
    const j = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"));
    const want = (process.argv[2] || "").toLowerCase();
    const ds = (j.result?.devices || []).filter((d) => d.hardwareProperties?.reality === "physical" && d.hardwareProperties?.platform === "iOS");
    const hit = ds.filter((d) => !want || [d.identifier, d.hardwareProperties?.udid, d.deviceProperties?.name].some((x) => String(x || "").toLowerCase() === want));
    const paired = hit.filter((d) => d.connectionProperties?.pairingState === "paired");
    if (!hit.length) { console.error("NONE:" + ds.map((d) => d.deviceProperties?.name).join(", ")); process.exit(3); }
    if (!paired.length) { console.error("UNPAIRED"); process.exit(4); }
    if (paired.length > 1 && !want) { console.error("MANY:" + paired.map((d) => d.deviceProperties?.name).join(", ")); process.exit(5); }
    console.log(paired[0].identifier);' "$tmp/devices.json" "$DEVICE" 2>"$tmp/err")" || {
    e="$(cat "$tmp/err")"
    case "$e" in
      NONE:*) die "no iPhone found${DEVICE:+ named \"$DEVICE\"}. Plug it in with a cable (known: ${e#NONE:}), unlock it and tap \"Trust This Computer\"." ;;
      UNPAIRED) die "the iPhone is connected but not paired: unlock it and tap \"Trust This Computer\", then enter the passcode." ;;
      MANY:*) die "several iPhones are paired (${e#MANY:}): pick one with --device" ;;
      *) die "cannot read the device list: $e" ;;
    esac
  }
  log "device $UDID"
  state="$(xcrun devicectl list devices 2>/dev/null | grep -F "$UDID" || true)"
  [[ "$state" == *unavailable* ]] && die "the iPhone is listed but unavailable: unlock it, keep it awake and connected (or on the same Wi-Fi with \"Connect via network\")."
fi

# --- 3. signing team (device builds) -----------------------------------------------------------------------------
if [[ "$SIM" == 0 ]]; then
  if [[ -z "$TEAM" ]]; then
    TEAM="$(defaults read com.apple.dt.Xcode IDEProvisioningTeamByIdentifier 2>/dev/null | sed -n 's/.*teamID = \([A-Z0-9]*\);.*/\1/p' | head -1 || true)"
  fi
  if [[ -z "$TEAM" ]]; then
    TEAM="$(security find-certificate -c 'Apple Development' -p 2>/dev/null | openssl x509 -noout -subject 2>/dev/null | sed -n 's/.*OU=\([A-Z0-9]\{10\}\).*/\1/p' | head -1 || true)"
  fi
  [[ -n "$TEAM" ]] || die "no signing team found. Open Xcode > Settings > Accounts, sign in with your Apple ID, then re-run (or pass --team ABCDE12345)."
  free="$(defaults read com.apple.dt.Xcode IDEProvisioningTeamByIdentifier 2>/dev/null | grep -B1 -A3 "$TEAM" | grep -c 'isFreeProvisioningTeam = 1' || true)"
  log "team $TEAM$([[ "$free" -gt 0 ]] && echo ' (free Personal Team: the install expires after 7 days; re-run to renew)')"
  export APPLE_DEVELOPMENT_TEAM="$TEAM"
fi

# --- 4. build ----------------------------------------------------------------------------------------------------
cd "$ROOT/$TAURI_DIR"
GEN="$ROOT/$TAURI_DIR/src-tauri/gen/apple"
log "generating the Xcode project (tauri ios init)"
rm -rf "$GEN"
npx --yes "$TAURI_CLI" ios init --ci >"$tmp/init.log" 2>&1 || { tail -n 25 "$tmp/init.log" >&2; die "tauri ios init failed (log above)"; }
# The init writes the stock Tauri icon: replace it with the app's set (src-tauri/icons/ios, from web/icons).
"$ROOT/apps/tauri/scripts/ios-apply-icons.sh" "$GEN" | sed 's/^/  /'
if [[ "$MINIMAL" == 1 ]]; then
  log "--minimal: stripping the App Group and the widget"
  awk '/# kit:[a-z-]+:begin/{skip=1} !skip{print} /# kit:[a-z-]+:end/{skip=0}' "$GEN/project.yml" > "$GEN/project.yml.min" && mv "$GEN/project.yml.min" "$GEN/project.yml"
  (cd "$GEN" && xcodegen generate --spec project.yml >"$tmp/xcodegen.log" 2>&1) || { cat "$tmp/xcodegen.log" >&2; die "xcodegen failed after --minimal"; }
fi
if [[ "$SIM" == 1 ]]; then
  log "building (simulator, debug)"
  npx --yes "$TAURI_CLI" ios build --ci --debug --target aarch64-sim >"$tmp/build.log" 2>&1 || { grep -E 'error|Error' "$tmp/build.log" | head -n 20 >&2; die "build failed, full log: $tmp/build.log (kept)"; }
  APP="$GEN/build/arm64-sim/$APP_TITLE.app"
else
  log "building and signing (release, ~1-3 min; the first Rust build is longer)"
  npx --yes "$TAURI_CLI" ios build --ci --export-method debugging >"$tmp/build.log" 2>&1 || {
    grep -E 'error:|Error|requires a development team|No profiles|provisioning' "$tmp/build.log" | head -n 20 >&2
    cp "$tmp/build.log" /tmp/$APP_ID-ios-build.log
    die "build failed, full log: /tmp/$APP_ID-ios-build.log. If it complains about App Groups or the widget, retry with --minimal."
  }
  IPA="$GEN/build/arm64/$APP_TITLE.ipa"; [[ -f "$IPA" ]] || die "the build produced no IPA ($IPA)"
  rm -rf "$tmp/ipa" && mkdir "$tmp/ipa" && unzip -q "$IPA" -d "$tmp/ipa"
  APP="$tmp/ipa/Payload/$APP_TITLE.app"
fi
[[ -d "$APP" ]] || die "no .app at $APP"
# The icon the phone will show: the compiled AppIcon must exist in the bundle (loose PNGs for iOS < 11 style lookups plus Assets.car).
ls "$APP"/AppIcon60x60@2x*.png >/dev/null 2>&1 || die "the built app has no AppIcon60x60@2x.png: the asset catalogue icon is not wired"
log "built $(du -sh "$APP" | cut -f1) $APP"

# --- 5. install + launch -----------------------------------------------------------------------------------------
if [[ "$SIM" == 1 ]]; then
  xcrun simctl boot "$UDID" 2>/dev/null || true
  xcrun simctl bootstatus "$UDID" -b >/dev/null
  xcrun simctl install "$UDID" "$APP"
  [[ "$LAUNCH" == 1 ]] && xcrun simctl launch "$UDID" "$BUNDLE_ID"
  log "installed on the simulator. Logs: xcrun simctl spawn $UDID log stream --level debug --predicate 'subsystem == \"$BUNDLE_ID\"'"
  exit 0
fi
log "installing on the iPhone"
if ! xcrun devicectl device install app --device "$UDID" "$APP" >"$tmp/install.log" 2>&1; then
  cat "$tmp/install.log" >&2
  if grep -q "locked" "$tmp/install.log"; then die "the iPhone is locked: unlock it (keep the screen on) and run the script again."; fi
  if grep -qi "developer mode" "$tmp/install.log"; then die "Developer Mode is off: iPhone Settings > Privacy & Security > Developer Mode > on, restart, confirm, then re-run."; fi
  if grep -qi "disk image" "$tmp/install.log"; then die "the developer disk image is not mounted: unlock the iPhone and re-run (Xcode mounts it the first time; plug the cable in, not Wi-Fi)."; fi
  die "install failed (log above)"
fi
log "installed $BUNDLE_ID"
if [[ "$LAUNCH" == 1 ]]; then
  if xcrun devicectl device process launch --device "$UDID" --terminate-existing "$BUNDLE_ID" >"$tmp/launch.log" 2>&1; then
    log "launched"
  else
    cat "$tmp/launch.log" >&2
    if grep -qiE "invalid code signature|profile has not been explicitly trusted|not been verified|untrusted" "$tmp/launch.log"; then
      die "iOS does not trust the developer yet: iPhone Settings > General > VPN & Device Management > your Apple ID > Trust, then open $APP_TITLE."
    fi
    die "installed, but launching failed (log above). Open the app by hand."
  fi
fi
log "done. Crash and web logs: Console.app > the iPhone > subsystem $BUNDLE_ID (os_log)."
