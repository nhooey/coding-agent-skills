---
tier: standard
min-era: 2024
---

# Browser workflow worked examples

_Concrete preferences and CLI examples supporting `coding-agent-browser-workflows`._

## Browser selection preferences example

```markdown
- Preferred app: Google Chrome
- Preferred window: Claude in Chrome
- Preferred device id: 6f1c0b2e-…
- Never use:
  - Brave Browser
- Wake: launch
```

## Draft-in-browser preferences example

```markdown
- Browser: Google Chrome
- Draft scope:
  - Always: replies to review comments on my own pull requests
  - Never: messages in the team chat
```

## Review queue command example

```bash
bb --config ~/.agents/skills/coding-agent-browser-workflows/scripts/bb.edn \
  --main review-queue.main \
  --chunk-size 5 \
  --chunk-mode current-only \
  --group Review \
  --announce \
  --announce-sound /System/Library/PrivateFrameworks/ToneLibrary.framework/Versions/A/Resources/AlertTones/EncoreInfinitum/Slide-EncoreInfinitum.caf \
  --notify \
  --sound /System/Library/PrivateFrameworks/ToneLibrary.framework/Versions/A/Resources/AlertTones/EncoreInfinitum/Handoff-EncoreInfinitum.caf <<'EOF'
[{:url "https://github.com/owner/repo/pull/12" :kind :merge :topic "kanban"}]
EOF
```
