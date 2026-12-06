# Antigravity CLI (`agy`) browser harness guide

## Script paths

Run bundled scripts from `~/.agents/skills/coding-agent-browser-workflows/scripts/`:

- Browser inspection and waking on macOS: `python3 ~/.agents/skills/coding-agent-browser-workflows/scripts/which_browser.py ...`
- Review queue reconciliation: `bb --config ~/.agents/skills/coding-agent-browser-workflows/scripts/bb.edn --main review-queue.main ...`

## Browser drafting and fallback

When Antigravity's browser tools are active, follow [`../references/draft-in-browser.md`](../references/draft-in-browser.md) and never click send, submit, or post.
When no browser tool is connected, output the draft in the reply ready to paste and state where it goes.
