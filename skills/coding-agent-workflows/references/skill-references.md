# Skill references, preferences, and layout

_Search before authoring a new skill, keep skills DRY through cross-references, name other skills by bare name in Related skills, keep personal choices in preferences files, and keep scripts and tests separated._

## Search before authoring a skill

Before creating a new skill, search in order:

1. **Installed skills and your own skill collections:** search locally first, and prefer extending an existing skill (for example, adding a `references/<topic>.md` file) over creating an overlapping skill.
2. **Public skill registries and repositories:** search the Internet (such as `skills.sh` or `npx skills find`, upstream vendor skill repositories, and GitHub `SKILL.md` collections) for existing skills or proven patterns, then decide **Take** (install), **Borrow** (adapt patterns), or **Build** (author new).

## Keep skills DRY

- **Cross-reference instead of duplicating:** reference existing skills by bare name (and local `references/` files by relative link) rather than copying rules, templates, or workflows.
- **Delegate volatile CLI surfaces:** point readers to `<tool> --help` instead of copying CLI flags and option lists into `SKILL.md`.
- **Name lower-layer enforcement:** name hooks, checks, and commands rather than restating their logic (matching [`feedback-routing.md`](feedback-routing.md)).
- **Outcome-focused skill briefs in the target repo:** state the behavioral rule to add instead of enumerating target files (`SKILL.md`, `references/`, `harness/`), and edit skill repositories inside their own checkout context so `skill-authoring` is active (keeping simple rules to `1–3` lines in one canonical file and leaving `harness/` untouched for general policies).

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
