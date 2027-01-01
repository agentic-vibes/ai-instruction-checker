# Rule catalog

The reference profiles use Codex 0.180.0-alpha.5.1 and Claude Code 2.1.352. Documentation reviewed on 2026-12-26. See the [client comparison](#client-comparison) for the limits of these static profiles.

Sources include [Codex project instructions](https://developers.openai.com/codex/guides/agents-md/), [Codex subagents](https://developers.openai.com/codex/subagents/), [Claude memory](https://code.claude.com/docs/en/memory) and [Claude subagents](https://code.claude.com/docs/en/sub-agents). Resource limits, duplicate detection and role advice are checker policies. Use `rules list` for severity and remediation.

| Rule | Profile | Example |
| --- | --- | --- |
| CONFIG_INPUT | Both | An explicitly configured directory is missing, excluded, empty, unreadable, a file or outside the authorized roots. This makes the scan incomplete. |
| FILTER_EXPECTATION | Claude | A virtual Swift path should match a rule but none of its patterns apply. Also warns when an expected rule has no evaluated filter. |
| ROLE_PAIR | Both | A named counterpart is missing or the Codex role links omit the configured document. |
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

## Client comparison

On 2026-12-26 we compared `codex debug prompt-input` with `ai-instruction-checker explain --profile codex` using an isolated CODEX_HOME, an empty .git directory and distinct fixture markers. Run the client from each startup directory and pass that directory as `--cwd` to the checker from the project root. Use synthetic files only, since the client prints prompt contents.

| Fixture | Observed Codex markers and checker result |
| --- | --- |
| AGENTS.md at root, both AGENTS files under src, start at root | Only the root marker. The checker also lists both excluded paths. |
| Same tree, start in src | Root then src/AGENTS.override.md. The checker reports the regular file as shadowed. |
| A nested AGENTS.md symlink to the root file, start there | Two occurrences. The checker caches one origin and counts both startup positions. |
| Root marker ROOT_FIXTURE with project_doc_max_bytes set to 5 | ROOT_ in the client. The checker reports five included bytes and omits the text. |

Claude Code 2.1.352 exposes memory inspection through interactive session commands. We found no equivalent offline prompt dump in its CLI help. Claude results are tested against documented behavior and offline fixtures only. The checker evaluates the requested target in isolation. It cannot observe prior file opens, trust dialogs, managed settings or plugin state. It requires a nonempty agent prompt as a project quality check even where a client permits an empty one.

## Instruction size diagnostics

Documentation checked 2027-01-01 against [Claude Code memory](https://code.claude.com/docs/en/memory) and [Codex project instructions](https://learn.chatgpt.com/docs/agent-configuration/agents-md). Version commands on the reference host reported Claude Code 2.1.352 and Codex CLI 0.180.0-alpha.5.1. These new fixtures exercise static modeling only. No live session or model behavior is asserted.

| Code | Warning and remedy |
| --- | --- |
| INSTRUCTION_SIZE | Startup file exceeds configured lines or UTF-8 bytes. Move optional procedures into a skill or a scoped rule. |
| CLAUDE_STARTUP | A 200K profile reaches the per-file advisory of 40,000 characters. Startup content is still counted in full. Combined warnings and other startup thresholds are unknown. |
| CLAUDE_LIMIT | On-demand content exceeds the modeled character cap. Only the visible prefix participates in matched imports. |
| CLAUDE_SKIP | CLAUDE.md exceeds 4 MiB. The checker uses metadata and does not read the body. Character and line counts are null. |

These diagnostics require the version 1 hygiene table. SCAN_LIMIT is independent and still reports an incomplete scan for files beyond the scanner limit. The project budget and Claude truncation and skip rules cannot be suppressed.
