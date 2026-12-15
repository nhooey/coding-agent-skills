#!/usr/bin/env bash
# SessionStart hook: apply a static per-session build-worker cap as an offline
# fallback when `resource-gate` is not installed or not running.
#
# When `resource-gate` is installed and reports online, this hook exits 0
# without writing static worker caps or sandbox-unreadable jobserver FIFO paths
# into $CLAUDE_ENV_FILE, letting `resource-gate` budget full machine cores
# dynamically.
#
# When `resource-gate` is absent or unreachable, appends `export` lines to the
# file named in $CLAUDE_ENV_FILE, which Claude Code loads into every Bash
# command of the session. A variable that is already set is left alone, except
# GOFLAGS and GRADLE_OPTS, which hold options: the limit's option is appended
# to them unless they already hold it. Does nothing, and exits 0, when
# CLAUDE_ENV_FILE is unset.
#
# The offline fallback share is the `Share` line in
# `.agents/skills/coding-agent-session-build-limits.preferences.md`, the
# project's (under $CLAUDE_PROJECT_DIR) over the user's (under ~), and 3
# when neither holds a positive whole number.

set -u

[ -n "${CLAUDE_ENV_FILE:-}" ] || exit 0

emit() { # name value
  [ -n "${!1:-}" ] && return 0
  printf 'export %s=%q\n' "$1" "$2" >>"$CLAUDE_ENV_FILE"
}

current_epoch_ms() {
  if command -v python3 >/dev/null 2>&1; then
    python3 -c 'import time; print(int(time.time() * 1000))' 2>/dev/null && return 0
  fi
  if command -v perl >/dev/null 2>&1; then
    perl -MTime::HiRes=time -e 'printf "%d\n", time() * 1000' 2>/dev/null && return 0
  fi
  printf '%s000\n' "$(date +%s)"
}

emit RESOURCE_GATE_CLASS "normal"
if [ -z "${RESOURCE_GATE_TASK_EPOCH:-}" ]; then
  emit RESOURCE_GATE_TASK_EPOCH "$(current_epoch_ms)"
fi

resource_gate_online() {
  local bin="${RESOURCE_GATE_BIN:-resource-gate}"
  command -v "$bin" >/dev/null 2>&1 || return 1
  local out
  out=$("$bin" status --json 2>/dev/null) || return 1
  [[ $out == *'"online": true'* || $out == *'"online":true'* ]]
}

if resource_gate_online; then
  exit 0
fi

# Offline fallback share: how many cores, test threads and workers one session
# may use when `resource-gate` is unavailable.
SHARE=3
name=coding-agent-session-build-limits.preferences.md
for prefs in "${HOME:-}/.agents/skills/$name" "${CLAUDE_PROJECT_DIR:-}/.agents/skills/$name"; do
  [ -f "$prefs" ] || continue
  while IFS= read -r line || [ -n "$line" ]; do
    if [[ $line =~ ^[-*[:space:]]*[Ss]hare:[[:space:]]*\`?([0-9]+)\`?[[:space:]]*$ ]] &&
      [ "$((10#${BASH_REMATCH[1]}))" -gt 0 ]; then
      SHARE=$((10#${BASH_REMATCH[1]}))
    fi
  done <"$prefs"
done

# append name option-prefix value: add the option to a variable of
# space-separated options, unless an option with that prefix is already in it.
append() {
  local current=${!1:-} word words
  read -ra words <<<"$current"
  for word in ${words[@]+"${words[@]}"}; do
    [[ $word == "$2"* ]] && return 0
  done
  printf 'export %s=%q\n' "$1" "${current:+$current }$3" >>"$CLAUDE_ENV_FILE"
}

emit MAKEFLAGS "-j${SHARE}"
emit CARGO_MAKEFLAGS "-j${SHARE}"
emit CARGO_BUILD_JOBS "${SHARE}"
emit RUST_TEST_THREADS "${SHARE}"
emit PYTEST_XDIST_AUTO_NUM_WORKERS "${SHARE}"
emit JAVA_TOOL_OPTIONS "-XX:ActiveProcessorCount=${SHARE}"
emit GOMAXPROCS "${SHARE}"
append GOFLAGS "-p=" "-p=${SHARE}"
emit npm_config_jobs "${SHARE}"
emit UV_CONCURRENT_BUILDS "${SHARE}"
emit CMAKE_BUILD_PARALLEL_LEVEL "${SHARE}"
emit DOTNET_PROCESSOR_COUNT "${SHARE}"
emit SWIFT_BUILD_JOBS "${SHARE}"
append GRADLE_OPTS "-Dorg.gradle.workers.max=" "-Dorg.gradle.workers.max=${SHARE}"
exit 0
