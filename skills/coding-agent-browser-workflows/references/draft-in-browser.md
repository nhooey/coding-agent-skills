# Draft in the browser

_Any text addressed to people other than the user (issues, PR comments/reviews, upstream reports, emails, chat messages, forum posts) is drafted in the browser form where it will be sent, left unsent for the user to read, edit, and send._

## Scope

- **Cue is the audience:** apply whenever readers include people other than the user, even without the word "draft".
- **Exclusions:** commit messages, repository files, code comments, PRs opened from commit text (`github-pull-requests`), and kinds listed under `Draft scope -> Never` in preferences.

## Never send

- Never click send, submit, post, comment, reply, approve, or request changes, never press Enter where Enter sends (use Shift+Enter in chat boxes), and never schedule a send.
- Never send the same text via `gh issue create`, `gh pr comment`, `gh pr review`, mail CLI, or API.

## Procedure

1. **Load writing skills first:** `writing-hygiene`, `github-pull-requests`, and `markdown-hygiene` (pass these in drafting subagent briefs).
2. **Select the browser:** run [`browser-selection.md`](browser-selection.md), using this topic's `Browser` preference as `Preferred app` when set (`Never use` still applies).
3. **Open the compose surface in a new tab:** for GitHub surfaces, follow `github-pull-requests`.
   If a sign-in page appears, stop and ask the user to sign in; never type credentials.
4. **Fill form fields directly** (never via URL parameters): only user-named or existing thread recipients, title/subject, and body (escaping Markdown per `markdown-hygiene` where rendered, plain text otherwise), then read the field back to verify it stuck.
5. **Strip personal details from public drafts:** omit names, emails, usernames, home paths, machine/network names, and private project names unless the user included them.
6. **Show upstream change requests concretely:** when requesting changes to a format, config, or API someone else owns, include before-and-after fenced code blocks with language tags plus a case table of before/after behaviour.
7. **Leave on rendered view and hand over:** switch to the rendered Preview tab, verify rendering, bring only the preferred browser forward, tell the user what is drafted, where, and to whom, and leave the tab open.
8. **Fallback when no browser can be driven:** output the draft ready to paste in the reply and say where it goes; still never send it.

## Preferences keys

In `coding-agent-draft-in-browser.preferences.md` or `coding-agent-browser-workflows.preferences.md`:

- **Browser:** macOS app name (defaults to `browser-selection` preferences).
- **Draft scope:** nested `Always` and `Never` bullets.
