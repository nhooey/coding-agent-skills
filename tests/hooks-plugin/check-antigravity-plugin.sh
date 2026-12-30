# check-antigravity-plugin PLUGIN PLUGIN_DIR: validate the built Antigravity
# plugin manifest, root hooks.json, assembled mkAntigravityPluginDir copy, and
# end-to-end PreToolUse enforcement over native Antigravity protojson payloads.

set -euo pipefail

plugin="$1"
plugin_dir="$2"

fail() {
	echo "check-antigravity-plugin: $1" >&2
	exit 1
}

[ -f "$plugin/plugin.json" ] || fail "missing plugin.json"
[ -f "$plugin/hooks.json" ] || fail "missing root hooks.json"
[ ! -e "$plugin/hooks/hooks.json" ] || fail "unexpected Claude-style hooks/hooks.json"

jq -e '.name == "coding-agent-skills" and .version == "0.1.0"' "$plugin/plugin.json" >/dev/null ||
	fail "unexpected plugin.json name or version"

jq -e 'type == "object" and (has("hooks") | not) and has("coding-agent-skills")' "$plugin/hooks.json" >/dev/null ||
	fail "hooks.json must use a named top-level hook group without a Claude hooks wrapper"

cmd=$(jq -r '.["coding-agent-skills"].PreToolUse[0].hooks[0].command' "$plugin/hooks.json")
[ -x "$cmd" ] || fail "PreToolUse command is not executable: $cmd"
case "$cmd" in
*/bin/command-guard) ;;
*) fail "PreToolUse command does not point to bin/command-guard: $cmd" ;;
esac

[ -d "$plugin_dir/coding-agent-skills" ] || fail "mkAntigravityPluginDir did not include coding-agent-skills"
[ -f "$plugin_dir/coding-agent-skills/plugin.json" ] || fail "assembled plugin lacks plugin.json"
[ -f "$plugin_dir/coding-agent-skills/hooks.json" ] || fail "assembled plugin lacks hooks.json"

home_dir="$TMPDIR/agy-home"
mkdir -p "$home_dir/.gemini/antigravity-cli/skills/shell-hygiene"

run_proto_cmd() {
	local shell_cmd="$1"
	jq -nc --arg c "$shell_cmd" \
		'{hookEventName: "PreToolUse", cwd: "/work", conversationId: "conv-check", toolCall: {id: "t1", name: "run_command", args: {CommandLine: $c}}}' |
		env -i HOME="$home_dir" TMPDIR="$TMPDIR" "$cmd"
}

expect_deny() {
	local shell_cmd="$1"
	local rule_id="$2"
	local out
	out=$(run_proto_cmd "$shell_cmd")
	printf '%s\n' "$out" | jq -e --arg r "$rule_id" '.decision == "deny" and (.reason | contains($r))' >/dev/null ||
		fail "expected deny ($rule_id) for '$shell_cmd', got: $out"
}

expect_allow() {
	local shell_cmd="$1"
	local out
	out=$(run_proto_cmd "$shell_cmd")
	[ -z "$out" ] || fail "expected silent allow for '$shell_cmd', got: $out"
}

expect_deny 'op read op://vault/item/field' 'shell-hygiene.guard.op-read-run-inject'
expect_deny 'op item get abc --format json' 'shell-hygiene.guard.op-item-format'
expect_deny 'nix develop --command gh auth token' 'shell-hygiene.guard.gh-auth-token'
expect_allow 'op item list --format json'
expect_allow 'git status'

dotenv_out=$(
	jq -nc '{hookEventName: "PreToolUse", cwd: "/work", toolCall: {id: "t2", name: "write_file", args: {Path: "/work/.env"}}}' |
		env -i HOME="$home_dir" TMPDIR="$TMPDIR" "$cmd"
)
printf '%s\n' "$dotenv_out" | jq -e '.decision == "deny" and (.reason | contains("secretspec run"))' >/dev/null ||
	fail "expected deny for write_file .env, got: $dotenv_out"

example_out=$(
	jq -nc '{hookEventName: "PreToolUse", cwd: "/work", toolCall: {id: "t3", name: "write_file", args: {Path: "/work/.env.example"}}}' |
		env -i HOME="$home_dir" TMPDIR="$TMPDIR" "$cmd"
)
[ -z "$example_out" ] || fail "expected silent allow for write_file .env.example, got: $example_out"
