# AI Olympus integration trial for 0.2.0

The [baseline checkout](https://github.com/pekral/ai-olympus/tree/9de16977d81cd82e8a380f1d63578993aaba94f7) used its [original configuration](https://github.com/pekral/ai-olympus/blob/9de16977/instruction-checker.toml) with checker [0.1.0](https://github.com/agentic-vibes/ai-instruction-checker/tree/183a403) and [0.2.0-rc.1](https://github.com/agentic-vibes/ai-instruction-checker/tree/d4a059e957eabad546471f77db1a4130ef8fcc97). All six [candidate builds](https://github.com/agentic-vibes/ai-instruction-checker/actions/runs/52078117641) passed. The trial pinned the SHA-256 digest of each corresponding [release binary](https://github.com/agentic-vibes/ai-instruction-checker/releases/tag/0.2.0-rc.1) in the Olympus installer.

On [trial revision 588630e9](https://github.com/pekral/ai-olympus/commit/588630e9fcabe091587cf10e6a1a08cb18f6d65b), the [standalone Linux job](https://github.com/pekral/ai-olympus/actions/runs/52079265469) passed the installer rejection tests, installation, version check, GitHub annotations at the warning threshold, Composer check and strict scan. The same installer and Composer check passed locally on macOS. The trial only changed installer pins, the Composer version assertion and a temporary workflow. It left the Olympus default branch unchanged.

Reproduce the local scan after installing each version in an isolated checkout.

```sh
sh install-instruction-checker.sh --replace
composer instruction-check
.tools/ai-instruction-checker check . --config instruction-checker.toml --fail-on info --format json
```

| Version | Rows | Distinct paths | Agents | Resolved roles | Findings | Exit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 0.1.0 | 47 | 42 | 18 | 9 | 0 | 0 |
| 0.2.0-rc.1 | 46 | 42 | 18 | 9 | 0 | 0 |

The maintainer accepted 46 rows for [issue #2](https://github.com/agentic-vibes/ai-instruction-checker/issues/2) after reviewing the sole difference in the profile, path and reason columns.

```diff
 claude-code  rules/compound-engineering/memory.md  path filter
-claude-code  rules/compound-engineering/memory.md  native import
```

The [orchestration rule](https://github.com/pekral/ai-olympus/blob/9de16977/rules/compound-engineering/orchestration.md) mentions this import inside inline code at lines 83, 195 and 507. [PR #5](https://github.com/agentic-vibes/ai-instruction-checker/pull/5) fixed code span parsing. The actual path filter still selects the document.

## Lost coverage

Repeat the local scan with a separate copy of the configuration for each change. The old release returned exit 0 and `complete: true` in all three cases. The candidate returned exit 2 and `complete: false` for each case. Each scan emitted one `CONFIG_INPUT` finding naming the affected key. Repeating with `--fail-on warning --format github` produced an error annotation and exit 2 each time.

| Changed value | Rows | Agents | Resolved roles |
| --- | ---: | ---: | ---: |
| `codex_agents = "codex/agnts"` | 46 | 9 | 0 |
| `rules = "rulse"` | 3 | 18 | 9 |
| `skill_catalog = "missing-skills"` | 46 | 18 | 9 |

Restoring the original configuration restores the full scan without suppressions for the missing inputs.

The local 0.2.0 release build reproduced the candidate results for all four configurations. The complete scan differed only in its JSON version field.
