# Using AI Instruction Checker

All paths resolve against the scan root. A single directory passed to `check` sets the root unless `--root` is explicit. With an explicit root, positional paths narrow discovery. Use the full root for checkout-wide filter matching.

## Configuration

For projects that ship agent sources separately from the installed client directories, save a file like this as `instruction-checker.toml` and run `ai-instruction-checker check . --config instruction-checker.toml`.

```toml
codex_agents = "codex/agents"
claude_agents = "agents"
rules = "rules"
skill_catalog = "skills"
exclude = [".codex", ".claude", ".agents"]
project_doc_fallback_filenames = ["TEAM_GUIDE.md"]
project_doc_max_bytes = 32768
instruction_files = "claude-md-or-agents-md"

[aliases]
".codex/agent-instructions" = "agents"
".claude/rules" = "rules"
".codex/rules" = "rules"
"@skills" = "skills"
"@rules" = "rules"

[[suppress]]
rule = "EMPTY"
path = "fixtures/AGENTS.md"
reason = "The fixture exercises empty instructions."
```

The [configuration schema](../schemas/config.json) describes the decoded TOML. Select settings explicitly from the client configuration. No personal configuration is read automatically. Pass `--user-root` for a directory containing user instructions. Each `--allow-root` authorizes reads inside another directory, including ancestor instructions if the directory contains the project. Exclusions narrow discovery only. An explicit import may still reach an excluded file within an authorized root.

## Checking a distribution

Packages can ship instructions for files that only exist in consuming projects. Add concrete project-relative paths to the top level of the TOML file and list expected client identifiers by agent name.

```toml
filter_examples = ["app/Http/Order.php", ".claude/run/task.md"]

[codex_models]
reviewer = "custom-model"

[claude_tools]
reviewer = ["mcp__server__read"]
```

Examples test whether a rule can match a consumer path. The checker never opens these paths. A rule that matches only an example stays conditional unless the actual target matches. Invalid patterns still fail validation.

The catalogs recognize exact declarations for that agent only. They neither grant permissions nor verify runtime availability. A different unknown model or tool still produces `UNVERIFIED`. The checker checks contradictory tool declarations independently. Omit these settings for a checkout-only scan with the built-in catalogs.

## Reading the result

Use `--format text`, `json`, `agent-json` or `github`. Compact JSON retains findings and omits the inventory except on agent listing. GitHub output contains workflow annotations. The default failure threshold is error. Use `--fail-on warning` or `--fail-on info` to lower it.

- Exit 0 means no unsuppressed finding reached the threshold. This includes agent listing.
- Exit 1 means a finding reached the threshold.
- Exit 2 means invalid input or incomplete scanning. Suppressions cannot hide incomplete scans.

Instruction rows give the logical path, canonical origin, directory, traversal order and included bytes. Only initial and matched rows, plus the included part of truncated rows, contribute content. A conditional row needs another target. A project-defined rule depends on an instruction to open it. Order includes excluded rows. Completeness refers to static coverage within the requested scope.

## Limits

The scanner does not read `.gitignore`. When a scan ends with `SCAN_LIMIT` and the detail `work`, list caches, logs and other generated directories in `exclude`.

Discovery skips .git, target, node_modules, vendor and .code-review-graph. The scanner resolves file symlinks. It follows authorized directory links at explicit inputs, .claude, conventional agent directories and within rule trees, up to seven linked levels. Other directory links are skipped. Use a stable checkout while scanning. It limits discovery depth to 96, imports to five levels, delegation depth to 128, unique reads to 4,096 files, each file to 1 MiB, total unique content to 32 MiB and processed content to 96 MiB. Discovery, reads and matching share a 200,000 step budget. Configuration is limited to 64 KiB and 64 fallback names. Reports allow 8,192 instruction rows and 4,096 findings plus a limit diagnostic.

The checker models conventional project layouts. It does not evaluate plugins, trust decisions, hooks, remote sources, arbitrary Markdown syntax or shell expressions. Claude filters use relative globset patterns. Import recognition covers simple whitespace-delimited @paths outside common code spans and fences. Role links use the Codex agent-instructions convention. Tool delegation checks use explicit Claude Agent or Task lists. Model and tool availability can vary. The scanner cannot establish runtime permissions, actual compliance, or semantic consistency. Skill content and scripts belong to [Skill Checker](https://github.com/agentic-vibes/skill-checker).

## Interpreting scope

Use `--estimate-tokens` in text or full JSON output to estimate each row from included UTF-8 bytes divided by four, rounded up. Excluded rows contribute zero. This heuristic does not run a model tokenizer. See the [client comparison](rules.md#client-comparison) for observed differences.

Codex starts at the nearest Git root within the scan or at the working directory if it finds none. The default project budget is 32,768 bytes. A separate user directory does not consume that budget. Claude Code uses `claude-md-or-agents-md` by default. Choose `claude-md`, `claude-md-and-agents-md` or `managed-only` to model a different setting. Nested Claude rules use paths relative to the directory containing their .claude folder. Configuring a custom rules directory replaces the conventional tree and uses the scan root as its base.

Conflict warnings compare literal Always and Never directives in the same directory outside common fenced examples. The later occurrence points to the earlier one. Nested directories have separate scopes. The checker cannot determine how a model would resolve a contradiction.

## Migrating from 0.1.0

A missing conventional directory is still optional. Explicit `codex_agents`, `claude_agents`, `rules` and `skill_catalog` paths now require readable nonempty directories in scope. Agent directories need a matching top-level file and rules need a Markdown file in the tree. Fix spelling, remove an unnecessary setting, adjust exclusions or authorize a trusted shared directory with `--allow-root`. A failed input produces `CONFIG_INPUT`, `complete: false` and exit 2. A missing catalog does not generate a missing reference for every skill.

The `discovery` array counts instruction rows and parsed agents by selected profile. With an explicit root, positional paths narrow discovery and set `partial` unless they include the root itself. An input outside this selection is skipped. Agent commands skip rule configuration. Codex-only scans skip Claude agent, catalog and rule settings.

## Auditing coverage

Run `ai-instruction-checker check . --config instruction-checker.toml --coverage --format json` or use `scan_with_coverage(options, true)` in Rust. Each coverage row includes the rule path, zero-based pattern index, literal pattern, checkout match, matching examples and match against `--path`. A missed pattern can coexist with another matching pattern. Only a miss across the entire rule produces `UNMATCHED_FILTER`. The report allows 8,192 patterns and charges example matches to the processed byte limit. Work exhaustion returns exit 2.

The declarations array identifies the exact configured agent and model or tool that accounted for a match. Runtime availability remains unverified. Only a complete, full scan without exclusions can report unused entries in the selected profiles. Unused suppression indexes are zero-based and require both profiles and instruction scanning. Empty coverage and declaration arrays are omitted.

Add optional contracts to the TOML file. The examples below assume the project contains the named rule, role document and agents.

```toml
[[filter_expectations]]
rule = "rules/mobile.md"
path = "mobile/App.swift"
matches = true

[[filter_expectations]]
rule = "rules/mobile.md"
path = "docs/README.md"
matches = false

[[role_pairs]]
codex = "reviewer"
claude = "reviewer"
role = "agents/reviewer.md"
```

On a full Claude instruction scan a failed expectation produces a warning. Use `--fail-on warning` in CI. Expectations use literal project-relative virtual paths and never activate instructions or create files. Full scans of both agent profiles check only listed pairs. Each requires both names and a resolved Codex role link to the expected document after aliases. Multiple pairs can share a document. Omit unpaired agents. These checks do not compare prompts, permissions or skill contents.

## Instruction hygiene

Use [the versioned policy](../examples/hygiene.toml) with either command.

```sh
ai-instruction-checker check . --profile claude-code --config examples/hygiene.toml --format github
ai-instruction-checker check . --profile all --config examples/hygiene.toml --estimate-tokens --format json
```

The optional hygiene table targets 10 KiB and 150 lines. Values above 20 KiB or 200 lines warn. Equality is allowed. Use --fail-on warning to enforce warnings. UTF-8 bytes, Unicode scalar values and physical lines are separate. A CRLF is one line break. Included and omitted are byte counts. Estimate tokens from included bytes only. For a generated file, append a documented waiver.

```toml
[[suppress]]
rule = "INSTRUCTION_SIZE"
path = "CLAUDE.md"
reason = "Generated API guide reviewed with the SDK release"
```

Set claude_context to unknown, 200k, 1m-opus-sonnet-4.6 or 1m-later.
The latter three use 40,000, 200,000 and 150,000 characters respectively
for nested or path-scoped loads and their imports. Startup imports share
the startup mode. Direct AGENTS.md requires claude_version 2.1.277 or newer.
Use unknown if the version cannot be established. An explicit @AGENTS.md
import still works on older profiles. Startup totals never assume that the
client accepted a larger budget. Use --user-root only for an explicitly
authorized user directory. The scanner neither reads implicit personal
settings nor changes the client configuration. To model 96 KiB set
project_doc_max_bytes = 98304 before the hygiene table.
