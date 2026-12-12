# Test fixtures

| Path | Origin | Harness version |
| --- | --- | --- |
| `claude/foreground-subagent/` | **Real** Claude Code session (this project's planning session), sanitized with `scripts/sanitize_claude.py`. One main agent, one foreground `web-fetch` subagent. | Claude Code 2.1.346 |
| `copilot/schema-derived/` | **Hand-written** from the generated `session-events.d.ts` in `@github/copilot-sdk` 1.0.34. Not a recording. Covers sync, background, nested and failed subagents, plus subagent prompts and a result. | Copilot CLI 1.0.125 (schema only) |

Fixtures still wanted (see `docs/formats/*.md` § Open questions):

- Claude Code session with a **background** subagent and **two concurrent** subagents.
- Any **real** Copilot CLI session with subagents, from `~/.copilot/session-state/<id>/`.

To add a Claude Code fixture:

```bash
python3 -I scripts/sanitize_claude.py ~/.claude/projects/<project>/<session>.jsonl tests/fixtures/claude/<name>
```

The sanitizer is allowlist-based: it keeps ids, timestamps, record types, tool
names, subagent type/description, models, token counts and statuses, and
replaces all prose and tool inputs/outputs with `<redacted>`. Still skim the
output before committing: subagent descriptions are kept verbatim.
