# Skill references, preferences, and layout

_Name other skills by bare name, list them in a closing Related skills section, keep personal choices in preferences files outside the skill folder, and keep scripts and tests separated._

## Bare-name references and Related skills

Refer to other skills only by bare name in backticks (`` `coding-agent-workflows` ``), never URLs, owners, repos, or paths, so forks resolve locally.
List every skill named in a `SKILL.md` body in a closing `## Related skills` section using this exact intro:

```markdown
## Related skills

When one of these applies and it's in your skill listing, load it
without asking. If it isn't in your listing, tell the user which skill is
missing and ask whether to install it from the same collection this skill
came from; don't apply it from memory.

- `<name>`: <what it covers, one line>
```

Keep relationships in the body (models only see `name` and `description` from frontmatter).
When loading a skill that lists related skills: load installed applicable skills without asking, ask before installing missing ones, and never apply a missing skill from memory.

## Preferences files

Installed skill folders are read-only Nix store paths; personal choices live beside them in `.agents/skills/`:

| Scope   | Path                                                   | Managed by                                                            |
| ------- | ------------------------------------------------------ | --------------------------------------------------------------------- |
| User    | `~/.agents/skills/<skill-name>.preferences.md`         | Machine configuration (for example Home Manager); never edit directly |
| Project | `<project>/.agents/skills/<skill-name>.preferences.md` | Committed in the project repository                                   |

Project overrides user, and user overrides skill defaults.
For Claude Code's `!cat` auto-preload template, see [`preferences-section.md`](preferences-section.md) and [`../harness/claude-code.md`](../harness/claude-code.md#your-preferences) (note `dirname` rather than `/..` because installed skill folders are symlinks into `/nix/store`).

## Timeless snapshots

A `SKILL.md` states current rules only — no dated rulings, quotes of who asked, or "used to say X".
Put history and rationale in the commit message.

## Scripts and tests

- **Python skill scripts (`skills/<skill>/scripts/`):** standard library only; shell or Babashka scripts keep their own language.
- **Tests (`tests/<skill>/`):** outside the installed skill directory; may use Nix-provided test libraries (`pytest`, `bats`, `clojure.test` via `bb test`).
- **Execution:** Nix runs tests directly (`nix flake check`), with no custom discovery runner to maintain.
