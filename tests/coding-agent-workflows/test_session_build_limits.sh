#!/usr/bin/env bash
# Tests for session-build-limits.sh, against a temporary CLAUDE_ENV_FILE.
# Run with `skills-dev test coding-agent-session-build-limits`, or
# `bash test_session_build_limits.sh` from anywhere.

set -u
here=$(cd "$(dirname "$0")" && pwd)
hook="$here/../../skills/coding-agent-workflows/scripts/session-build-limits.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
passed=0
failed=0

check() { # description, then a command that succeeds when the test passes
  local what=$1
  shift
  if "$@"; then
    passed=$((passed + 1))
  else
    failed=$((failed + 1))
    echo "FAIL: $what"
  fi
}

VARS="CARGO_BUILD_JOBS RUST_TEST_THREADS
PYTEST_XDIST_AUTO_NUM_WORKERS JAVA_TOOL_OPTIONS GOMAXPROCS GOFLAGS
npm_config_jobs UV_CONCURRENT_BUILDS CMAKE_BUILD_PARALLEL_LEVEL
DOTNET_PROCESSOR_COUNT SWIFT_BUILD_JOBS GRADLE_OPTS"
NVARS=$(echo $VARS | wc -w | tr -d ' ')

# An empty home and project, so no real preferences file is read.
mkdir -p "$tmp/nohome" "$tmp/noproject"

# run_hook <env file or ""> [NAME=value ...]: the hook in an environment with
# none of the variables it sets except those given.
run_hook() {
  local file=$1
  shift
  local unset_args=() v
  for v in $VARS MAKEFLAGS CARGO_MAKEFLAGS CLAUDE_ENV_FILE RESOURCE_GATE_JOBSERVER_FIFO \
    RESOURCE_GATE_RUNTIME_DIR RESOURCE_GATE_SOCKET RESOURCE_GATE_STATUS_FILE \
    RESOURCE_GATE_BIN RESOURCE_GATE_CLASS RESOURCE_GATE_TASK_EPOCH \
    XDG_RUNTIME_DIR XDG_STATE_HOME; do
    unset_args+=(-u "$v")
  done
  if [ -n "$file" ]; then
    env "${unset_args[@]}" HOME="$tmp/nohome" CLAUDE_PROJECT_DIR="$tmp/noproject" \
      RESOURCE_GATE_BIN=/nonexistent-resource-gate CLAUDE_ENV_FILE="$file" "$@" bash "$hook"
  else
    env "${unset_args[@]}" HOME="$tmp/nohome" CLAUDE_PROJECT_DIR="$tmp/noproject" \
      RESOURCE_GATE_BIN=/nonexistent-resource-gate "$@" bash "$hook"
  fi
}

# Source the file the way a session's Bash does, and print one variable.
loaded() { # file name
  (
    for v in $VARS RESOURCE_GATE_CLASS RESOURCE_GATE_TASK_EPOCH; do unset "$v"; done
    # shellcheck disable=SC1090
    . "$1"
    printf '%s' "${!2-}"
  )
}

has_line() { grep -q "$1" "$2"; }
lacks_line() { ! grep -q "$1" "$2"; }

# expect <file> <name> <value>: the file, sourced, sets the variable to the value.
expect() { check "$2=$3" test "$(loaded "$1" "$2")" = "$3"; }

# 1. Sets every variable to a share of 3.
f="$tmp/all"
: >"$f"
run_hook "$f"
check "exits 0" test $? -eq 0
check "never exports static MAKEFLAGS" lacks_line '^export MAKEFLAGS=' "$f"
check "never exports static CARGO_MAKEFLAGS" lacks_line '^export CARGO_MAKEFLAGS=' "$f"
expect "$f" CARGO_BUILD_JOBS 3
expect "$f" RUST_TEST_THREADS 3
expect "$f" PYTEST_XDIST_AUTO_NUM_WORKERS 3
expect "$f" JAVA_TOOL_OPTIONS "-XX:ActiveProcessorCount=3"
expect "$f" GOMAXPROCS 3
expect "$f" GOFLAGS "-p=3"
expect "$f" npm_config_jobs 3
expect "$f" UV_CONCURRENT_BUILDS 3
expect "$f" CMAKE_BUILD_PARALLEL_LEVEL 3
expect "$f" DOTNET_PROCESSOR_COUNT 3
expect "$f" SWIFT_BUILD_JOBS 3
expect "$f" GRADLE_OPTS "-Dorg.gradle.workers.max=3"
expect "$f" RESOURCE_GATE_CLASS "normal"
check "RESOURCE_GATE_TASK_EPOCH is positive ms integer" test "$(loaded "$f" RESOURCE_GATE_TASK_EPOCH)" -gt 1000000000000
check "one export line each" test "$(grep -c '^export ' "$f")" -eq $((NVARS + 2))

# 2. Appends, keeping what the file held.
f="$tmp/append"
echo "export KEEP=1" >"$f"
run_hook "$f"
check "keeps earlier lines" has_line '^export KEEP=1$' "$f"
check "appends after them" test "$(grep -c '^export ' "$f")" -eq $((NVARS + 3))

# 3. A variable already set is left alone; the rest are set.
f="$tmp/preset"
: >"$f"
run_hook "$f" JAVA_TOOL_OPTIONS=-Xmx1g CARGO_BUILD_JOBS=8 \
  GOMAXPROCS=8 npm_config_jobs=8 UV_CONCURRENT_BUILDS=8 \
  CMAKE_BUILD_PARALLEL_LEVEL=8 DOTNET_PROCESSOR_COUNT=8 SWIFT_BUILD_JOBS=8
for v in JAVA_TOOL_OPTIONS CARGO_BUILD_JOBS GOMAXPROCS npm_config_jobs \
  UV_CONCURRENT_BUILDS CMAKE_BUILD_PARALLEL_LEVEL DOTNET_PROCESSOR_COUNT SWIFT_BUILD_JOBS; do
  check "no $v line" lacks_line "^export $v=" "$f"
done
check "no static MAKEFLAGS" lacks_line '^export MAKEFLAGS=' "$f"
check "no static CARGO_MAKEFLAGS" lacks_line '^export CARGO_MAKEFLAGS=' "$f"
expect "$f" RUST_TEST_THREADS 3

# 4. GOFLAGS and GRADLE_OPTS are appended to, keeping their options, and an
# option already in them isn't added twice.
f="$tmp/options"
: >"$f"
run_hook "$f" GOFLAGS="-mod=mod -trimpath" GRADLE_OPTS="-Xmx2g -Dfile.encoding=UTF-8"
expect "$f" GOFLAGS "-mod=mod -trimpath -p=3"
expect "$f" GRADLE_OPTS "-Xmx2g -Dfile.encoding=UTF-8 -Dorg.gradle.workers.max=3"

f="$tmp/options-held"
: >"$f"
run_hook "$f" GOFLAGS="-p=8 -mod=mod" GRADLE_OPTS="-Dorg.gradle.workers.max=2 -Xmx2g"
check "no GOFLAGS line when -p is set" lacks_line '^export GOFLAGS=' "$f"
check "no GRADLE_OPTS line when workers.max is set" lacks_line '^export GRADLE_OPTS=' "$f"

f="$tmp/options-glob"
: >"$f"
(cd "$tmp" && run_hook "$f" GOFLAGS="*")
expect "$f" GOFLAGS "* -p=3"

# 5. The share is read from the preferences files, the project's over the
# user's, and a value that isn't a positive whole number is ignored.
prefs_name=coding-agent-session-build-limits.preferences.md
mkdir -p "$tmp/home5/.agents/skills" "$tmp/project5/.agents/skills"
printf '# Preferences\n\n- Share: 5\n' >"$tmp/home5/.agents/skills/$prefs_name"
f="$tmp/share-user"
: >"$f"
run_hook "$f" HOME="$tmp/home5"
expect "$f" CARGO_BUILD_JOBS 5
expect "$f" GOFLAGS "-p=5"
expect "$f" GRADLE_OPTS "-Dorg.gradle.workers.max=5"
expect "$f" JAVA_TOOL_OPTIONS "-XX:ActiveProcessorCount=5"

printf -- '- Share: `2`\n' >"$tmp/project5/.agents/skills/$prefs_name"
f="$tmp/share-project"
: >"$f"
run_hook "$f" HOME="$tmp/home5" CLAUDE_PROJECT_DIR="$tmp/project5"
expect "$f" SWIFT_BUILD_JOBS 2

for bad in 0 -4 three "3 cores"; do
  printf -- '- Share: %s\n' "$bad" >"$tmp/project5/.agents/skills/$prefs_name"
  f="$tmp/share-bad"
  : >"$f"
  run_hook "$f" CLAUDE_PROJECT_DIR="$tmp/project5"
  check "Share: $bad falls back to 3" test "$(loaded "$f" GOMAXPROCS)" = 3
done

# 6. CLAUDE_ENV_FILE unset or empty: exits 0, prints nothing, and writes no
# file under its working directory, HOME, TMPDIR or XDG directories.
for how in unset empty; do
  box="$tmp/box-$how"
  mkdir -p "$box/cwd" "$box/home" "$box/tmp"
  if [ "$how" = empty ]; then extra=(CLAUDE_ENV_FILE=); else extra=(); fi
  out=$(cd "$box/cwd" && run_hook "" ${extra[@]+"${extra[@]}"} HOME="$box/home" TMPDIR="$box/tmp" \
    XDG_STATE_HOME="$box/home/.local/state" XDG_CONFIG_HOME="$box/home/.config" 2>&1)
  check "$how: exits 0" test $? -eq 0
  check "$how: prints nothing" test -z "$out"
  check "$how: writes nothing" test -z "$(find "$box" -mindepth 2 -print)"
done

# 7. When resource-gate is installed and online, skip all static SHARE=3
# exports and never inject sandbox-unreadable jobserver FIFO paths.
fake_rg_online="$tmp/fake-resource-gate-online"
cat >"$fake_rg_online" <<'EOF'
#!/usr/bin/env bash
if [ "$1" = "status" ] && [ "$2" = "--json" ]; then
  printf '{"online": true, "status": {"daemon_pid": 123}}\n'
  exit 0
fi
exit 1
EOF
chmod +x "$fake_rg_online"

f="$tmp/rg-online"
echo "export KEEP=1" >"$f"
run_hook "$f" RESOURCE_GATE_BIN="$fake_rg_online"
check "online: exits 0" test $? -eq 0
check "online: keeps earlier lines" has_line '^export KEEP=1$' "$f"
expect "$f" RESOURCE_GATE_CLASS "normal"
check "online: sets RESOURCE_GATE_TASK_EPOCH" has_line '^export RESOURCE_GATE_TASK_EPOCH=[0-9][0-9]*$' "$f"
check "online: writes only class and epoch exports" test "$(grep -c '^export ' "$f")" -eq 3
check "online: no MAKEFLAGS fifo" lacks_line '^export MAKEFLAGS=' "$f"
check "online: no CARGO_BUILD_JOBS cap" lacks_line '^export CARGO_BUILD_JOBS=' "$f"

# 7b. Preserves inherited RESOURCE_GATE_CLASS and RESOURCE_GATE_TASK_EPOCH.
f="$tmp/rg-online-inherited"
: >"$f"
run_hook "$f" RESOURCE_GATE_BIN="$fake_rg_online" RESOURCE_GATE_CLASS=batch RESOURCE_GATE_TASK_EPOCH=1700000123456
check "inherited: does not overwrite class" lacks_line '^export RESOURCE_GATE_CLASS=' "$f"
check "inherited: does not overwrite epoch" lacks_line '^export RESOURCE_GATE_TASK_EPOCH=' "$f"
check "inherited online: writes no exports" test "$(grep -c '^export ' "$f")" -eq 0

# 8. When resource-gate is installed but offline or permission-denied, apply
# the static SHARE=3 offline fallback without injecting any FIFO path.
fake_rg_offline="$tmp/fake-resource-gate-offline"
cat >"$fake_rg_offline" <<'EOF'
#!/usr/bin/env bash
if [ "$1" = "status" ] && [ "$2" = "--json" ]; then
  printf '{"online": false, "permission_denied": false, "status": null}\n'
  exit 0
fi
exit 1
EOF
chmod +x "$fake_rg_offline"

mkdir -p "$tmp/xdg-state/resource-gate"
mkfifo "$tmp/xdg-state/resource-gate/jobserver.fifo"
f="$tmp/rg-offline"
: >"$f"
run_hook "$f" RESOURCE_GATE_BIN="$fake_rg_offline" XDG_STATE_HOME="$tmp/xdg-state"
check "offline: exits 0" test $? -eq 0
check "offline: no MAKEFLAGS export" lacks_line '^export MAKEFLAGS=' "$f"
check "offline: no CARGO_MAKEFLAGS export" lacks_line '^export CARGO_MAKEFLAGS=' "$f"
expect "$f" CARGO_BUILD_JOBS 3
check "offline: no fifo path in MAKEFLAGS" lacks_line 'jobserver-auth=fifo:' "$f"

fake_rg_eperm="$tmp/fake-resource-gate-eperm"
cat >"$fake_rg_eperm" <<'EOF'
#!/usr/bin/env bash
if [ "$1" = "status" ] && [ "$2" = "--json" ]; then
  printf '{"online": false, "permission_denied": true, "status": null}\n'
  exit 0
fi
exit 1
EOF
chmod +x "$fake_rg_eperm"

f="$tmp/rg-eperm"
: >"$f"
run_hook "$f" RESOURCE_GATE_BIN="$fake_rg_eperm"
check "eperm: no MAKEFLAGS export" lacks_line '^export MAKEFLAGS=' "$f"
expect "$f" CARGO_BUILD_JOBS 3

# 9. RESOURCE_GATE_RUNTIME_DIR is passed through to the resource-gate probe.
fake_rg_rt="$tmp/fake-resource-gate-rt"
cat >"$fake_rg_rt" <<'EOF'
#!/usr/bin/env bash
if [ "$1" = "status" ] && [ "$2" = "--json" ] && [ "${RESOURCE_GATE_RUNTIME_DIR:-}" = "/tmp/rg-test-rt" ]; then
  printf '{"online": true}\n'
  exit 0
fi
printf '{"online": false}\n'
EOF
chmod +x "$fake_rg_rt"

f="$tmp/rg-rt"
: >"$f"
run_hook "$f" RESOURCE_GATE_BIN="$fake_rg_rt" RESOURCE_GATE_RUNTIME_DIR="/tmp/rg-test-rt"
check "runtime_dir online: no MAKEFLAGS cap" lacks_line '^export MAKEFLAGS=' "$f"
check "runtime_dir online: writes only class and epoch" test "$(grep -c '^export ' "$f")" -eq 2

echo "$passed passed, $failed failed"
test "$failed" -eq 0
