# Rule catalog for 0.1.0-beta.5

The reference profiles use installed version identifiers Codex 0.180.0-alpha.5.1 and Claude Code 2.1.352. Documentation reviewed on 2026-12-26. These are static approximations. Live client loading traces have not been compared.

Sources include [Codex project instructions](https://developers.openai.com/codex/guides/agents-md/), [Codex subagents](https://developers.openai.com/codex/subagents/), [Claude memory](https://code.claude.com/docs/en/memory) and [Claude subagents](https://code.claude.com/docs/en/sub-agents). Resource limits, duplicate detection and role advice are checker policies. Use `rules list` for severity and remediation.

| Rule | Profile | Example |
| --- | --- | --- |
| SCAN_LIMIT | Both | An instruction exceeds 1 MiB |
| UNREADABLE | Both | Invalid UTF-8 or dangling file symlink |
| OUT_OF_SCOPE | Both | A file symlink escapes the authorized roots |
| EMPTY | Both | An instruction contains only spaces |
| DUPLICATE_CONTENT | Both | Two active instruction files have identical text |
| CODEX_SHADOWED | Codex | AGENTS.override.md wins over AGENTS.md |
| CODEX_BUDGET | Codex | Combined instructions exceed the configured budget |
| IMPORT_MISSING | Claude | @missing.md has no local target |
| IMPORT_CYCLE | Claude | A imports B and B imports A |
| FRONTMATTER | Claude | Unquoted YAML description contains a colon followed by a space |
| PATH_FILTER | Claude | A paths entry has an unclosed character class |
| UNMATCHED_FILTER | Claude | No glob in a valid rule matches a scanned file or configured consumer example |
| CONFLICT | Both | Always and Never precede identical text in one directory. The later location points to the earlier one. Nested directories are separate. |
| AGENT_TOML | Codex | Unclosed string |
| AGENT_FIELD | Both | Missing description or invalid effort |
| AGENT_DUPLICATE | Both | Two agents share a name within a profile |
| TOOL_CONFLICT | Claude | Read appears in both lists |
| REFERENCE_MISSING | Both | Missing role document or known catalog entry |
| DELEGATION_UNKNOWN | Claude | Agent(missing) |
| DELEGATION_SELF | Claude | A declares Agent(A) |
| DELEGATION_CYCLE | Claude | A and B delegate to each other |
| UNVERIFIED | Both | A model or tool is unknown to the built-in profile and the configured agent catalog |
| BROAD_ACCESS | Both | Unrestricted sandbox or bypassed permissions |
| ROLE_OVERLAP | Both | Two descriptions match exactly |
| HANDOFF | Claude | Explicit delegation without the word handoff |
