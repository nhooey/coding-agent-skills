# Antigravity CLI (`agy`) harness guide

## Structured questions

Use `ask_question` for multi-choice clarifications and decisions (placing the recommended option first with `(Recommended)`).
Use plain text only for trivial yes/no confirmations when `ask_question` is unnecessary.

## Sandbox execution

Run terminal commands sandboxed (`BypassSandbox: false`) first.
Use `BypassSandbox: true` only for the individual command that genuinely needs network, host auth, or external access (splitting mixed chains so build/test steps stay sandboxed), keeping `toolSummary` identical on retry.

## Headless invocation

```bash
(cd <workdir> && agy --print \
  --mode auto \
  --output-format json \
  --print-timeout 30m \
  "$(cat prompt.md)")
```

- `--mode` accepts `accept-edits`, `auto`, or `plan`; use `--dangerously-skip-permissions` only when all tool calls must auto-approve, and `--sandbox` to keep terminal restrictions on.
- `--output-format` accepts `text`, `json`, or `stream-json`; pair with `--json-schema <schema-or-file>` for structured final output.
- Configure `--model`, `--effort`, `--add-dir`, `--continue`, or `--resume <id>`, and leave `--disable-slash-commands` unset so project skills load.

## Interactive sessions

Pre-create a named conversation before spawning the multiplexer tab, then launch `agy --resume` inside the target checkout:

```bash
conversation_id=$(curl --silent --show-error --request POST \
  "http://${ANTIGRAVITY_LS_ADDRESS}/product.v1.ConversationService/CreateConversation" \
  --header "Content-Type: application/json" \
  --header "Connect-Protocol-Version: 1" \
  --header "x-antigravity-csrf-token: ${ANTIGRAVITY_CSRF_TOKEN}" \
  --data '{"title": "billing-api: schema"}' \
  | jq --raw-output '.conversationId')

agy --resume "${conversation_id}" -i "<initial prompt>"
```

Load the `conversations` skill to rename, list, tag, archive, or delete existing conversations.
For peer coordination, instruct the initial prompt to load `agentelegraph`, register under the exact conversation title, and use Antigravity's waiting mode.
