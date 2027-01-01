use serde_json::Value;
use std::{fs, path::Path, process::Command};
use tempfile::tempdir;
fn put(root: &Path, p: &str, t: impl AsRef<[u8]>) {
    let path = root.join(p);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, t).unwrap()
}
fn run(root: &Path, args: &[&str], code: i32) -> Value {
    let invoke = || {
        Command::new(env!("CARGO_BIN_EXE_ai-instruction-checker"))
            .args(args)
            .arg("--root")
            .arg(root)
            .args(["--format", "json"])
            .output()
            .unwrap()
    };
    let out = invoke();
    assert_eq!(
        out.status.code(),
        Some(code),
        "{} {}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(out.stdout, invoke().stdout);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(!text.contains("private-body"));
    serde_json::from_str(&text).unwrap()
}
fn has(v: &Value, id: &str) -> bool {
    v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["rule"] == id)
}
fn status(v: &Value, path: &str) -> String {
    v["instructions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["path"] == path)
        .unwrap()["status"]
        .as_str()
        .unwrap()
        .into()
}
#[test]
fn startup_and_budget() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(r, ".git/HEAD", "");
    put(r, "AGENTS.md", "abc");
    put(r, "src/AGENTS.override.md", "private-body");
    put(r, "src/AGENTS.md", "regular");
    put(r, "config.toml", "project_doc_max_bytes=5");
    let v = run(
        r,
        &["explain", "--profile", "codex", "--path", "src/main.rs"],
        0,
    );
    assert_eq!(status(&v, "src/AGENTS.override.md"), "excluded");
    let v = run(
        r,
        &[
            "explain",
            "--profile",
            "codex",
            "--cwd",
            "src",
            "--config",
            "config.toml",
            "--fail-on",
            "warning",
        ],
        1,
    );
    assert_eq!(status(&v, "src/AGENTS.override.md"), "truncated");
    assert_eq!(status(&v, "src/AGENTS.md"), "shadowed");
    assert!(has(&v, "CODEX_SHADOWED") && has(&v, "CODEX_BUDGET"));
    assert_eq!(v["instructions"][1]["included"], 2);
}
#[test]
fn authorized_ancestor() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(r, "AGENTS.md", "parent");
    put(r, "repo/.git/HEAD", "");
    put(r, "repo/AGENTS.md", "child");
    let v = run(&r.join("repo"), &["check"], 0);
    assert_eq!(v["instructions"].as_array().unwrap().len(), 2);
    let v = run(&r.join("repo"), &["check", "--allow-root", ".."], 0);
    assert_eq!(v["instructions"][0]["status"], "excluded");
    assert_eq!(v["instructions"][2]["status"], "initial");
}
#[test]
fn filters_and_aliases() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(
        r,
        "rules/main.md",
        "---\npaths: ['src/**/*.rs']\n---\n@rules/sub.txt",
    );
    put(r, "rules/sub.txt", "private-body");
    put(r, "src/main.rs", "");
    put(
        r,
        "config.toml",
        "rules='rules'\n[aliases]\n'@rules'='rules'",
    );
    for (p, s) in [("src/main.rs", "matched"), ("README.md", "conditional")] {
        let v = run(r, &["explain", "--config", "config.toml", "--path", p], 0);
        assert_eq!(status(&v, "rules/main.md"), s);
        assert_eq!(status(&v, "rules/sub.txt"), s);
        assert!(!has(&v, "UNMATCHED_FILTER"))
    }
    put(r, "rules/main.md", "---\npaths: ['[']\n---\n");
    assert!(has(
        &run(r, &["check", "--config", "config.toml"], 1),
        "PATH_FILTER"
    ));
}
#[test]
fn filters_visit_only_files_below_their_literal_prefix() {
    let d = tempdir().unwrap();
    let r = &d.path().join("root[x]");
    for i in 0..2_000 {
        put(r, &format!("src/{i}.rs"), "");
    }
    // Neighbors that sort around `lib/` but lie outside it.
    put(r, "lib-old/a.rs", "");
    put(r, "lib.rs", "");
    let rule = |paths: &str| format!("---\npaths:\n{paths}---\nx");
    // Scanning every file for each pattern would need 240,000 steps.
    let absent: String = (0..120).map(|i| format!("  - lib{i}/**\n")).collect();
    put(r, ".claude/rules/absent.md", rule(&absent));
    put(r, ".claude/rules/neighbor.md", rule("  - lib/**\n"));
    let args = ["check", "--profile", "claude-code"];
    let v = run(r, &args, 0);
    assert_eq!(v["complete"], true);
    let unmatched = |v: &Value| {
        v["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["rule"] == "UNMATCHED_FILTER")
            .count()
    };
    assert_eq!(unmatched(&v), 2);
    for pattern in [
        "lib.rs",
        "./src/7.rs",
        "sr[c]/**",
        "{src,lib}/1.rs",
        "**/1.rs",
    ] {
        put(
            r,
            ".claude/rules/neighbor.md",
            rule(&format!("  - '{pattern}'\n")),
        );
        assert_eq!(unmatched(&run(r, &args, 0)), 1, "{pattern}");
    }
}
#[test]
fn imports() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(
        r,
        "CLAUDE.md",
        "[link](missing.md)\n`@missing.md`\n```\n@no.md\n```\n@b.md",
    );
    put(r, "b.md", "@CLAUDE.md");
    let v = run(r, &["check"], 1);
    assert!(has(&v, "IMPORT_CYCLE"));
    assert!(!has(&v, "IMPORT_MISSING"));
    assert_eq!(v["findings"][0]["related"].as_array().unwrap().len(), 3);
    put(r, "b.md", "@missing.md");
    assert!(has(&run(r, &["check"], 1), "IMPORT_MISSING"))
}
#[cfg(unix)]
#[test]
fn symlinks() {
    use std::os::unix::fs::symlink;
    let d = tempdir().unwrap();
    let r = d.path();
    put(r, "AGENTS.md", "private-body");
    put(r, "c.toml", "instruction_files='claude-md-and-agents-md'");
    symlink("AGENTS.md", r.join("CLAUDE.md")).unwrap();
    let v = run(
        r,
        &["check", "--profile", "claude-code", "--config", "c.toml"],
        0,
    );
    assert_eq!(status(&v, "AGENTS.md"), "duplicate");
    assert_eq!(v["instructions"][0]["origin"], "AGENTS.md");
    let other = tempdir().unwrap();
    put(other.path(), "x", "private-body");
    symlink(other.path().join("x"), r.join("CLAUDE.local.md")).unwrap();
    assert!(has(&run(r, &["check"], 2), "OUT_OF_SCOPE"));
}
#[test]
fn hostile_files() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(r, "AGENTS.md", [255]);
    assert!(has(&run(r, &["check"], 2), "UNREADABLE"));
    put(r, "AGENTS.md", vec![65; 1024 * 1024 + 1]);
    assert!(has(&run(r, &["check"], 2), "SCAN_LIMIT"));
}
fn agent(name: &str, tools: &str) -> String {
    format!(
        "---\nname: {name}\ndescription: role {name}\ntools: {tools}\n---\nmentions developer in prose only"
    )
}
#[test]
fn olympus() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(
        r,
        "c.toml",
        "codex_agents='codex/agents'\nclaude_agents='agents'\n[aliases]\n'.codex/agent-instructions'='agents'",
    );
    for n in [
        "april",
        "baxter",
        "casey",
        "donatello",
        "krang",
        "leonardo",
        "michelangelo",
        "raphael",
        "splinter",
    ] {
        put(r, &format!("agents/{n}.md"), agent(n, "Read"));
        put(
            r,
            &format!("codex/agents/{n}.toml"),
            format!(
                "name='{n}'\ndescription='role {n}'\ndeveloper_instructions='Read `.codex/agent-instructions/{n}.md`'"
            ),
        );
    }
    let args = ["agents", "check", "--config", "c.toml"];
    let v = run(r, &args, 0);
    assert_eq!(v["agents"].as_array().unwrap().len(), 18);
    assert_eq!(v["agents"][0]["roles"][0], "agents/april.md");
    assert_eq!(v["findings"], serde_json::json!([]));
    fs::remove_file(r.join("agents/april.md")).unwrap();
    assert!(has(&run(r, &args, 1), "REFERENCE_MISSING"));
    put(r, "agents/duplicate.md", agent("casey", "Read"));
    assert!(has(&run(r, &args, 1), "AGENT_DUPLICATE"))
}
#[test]
fn fields() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(r, ".claude/agents/x.md", "---\nname: [\n---\nprivate-body");
    put(
        r,
        ".codex/agents/y.toml",
        "name='y'\ndescription='private-body'",
    );
    let v = run(r, &["agents", "check"], 1);
    assert!(has(&v, "FRONTMATTER") && has(&v, "AGENT_FIELD"));
    assert_eq!(v["findings"][0]["detail"], "developer_instructions");
}
#[test]
fn delegation() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(r, ".claude/agents/a.md", agent("a", "Agent(b, a, missing)"));
    put(r, ".claude/agents/b.md", agent("b", "Agent(a)"));
    let v = run(r, &["check"], 1);
    for id in [
        "DELEGATION_SELF",
        "DELEGATION_UNKNOWN",
        "DELEGATION_CYCLE",
        "HANDOFF",
    ] {
        assert!(has(&v, id))
    }
}
#[test]
fn suppression() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(r, "AGENTS.md", "");
    put(
        r,
        "c.toml",
        "[[suppress]]\nrule='EMPTY'\npath='AGENTS.md'\nreason='placeholder'",
    );
    assert!(has(&run(r, &["check", "--fail-on", "warning"], 1), "EMPTY"));
    assert!(!has(
        &run(
            r,
            &["check", "--config", "c.toml", "--fail-on", "warning"],
            0
        ),
        "EMPTY"
    ));
}
#[test]
fn catalog_and_tools() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(
        r,
        ".claude/agents/a.md",
        "---\nname: a\ndescription: review\ntools: [Read, Something]\ndisallowedTools: Read\nskills: [missing]\npermissionMode: bypassPermissions\n---\nreview",
    );
    put(
        r,
        ".claude/agents/b.md",
        "---\nname: b\ndescription: review\n---\nreview",
    );
    put(r, ".codex/agents/a.toml", "name=[");
    put(r, "config.toml", "skill_catalog='skills'");
    let args = ["check", "--config", "config.toml"];
    let v = run(r, &args, 2);
    assert!(has(&v, "CONFIG_INPUT"));
    for id in [
        "TOOL_CONFLICT",
        "UNVERIFIED",
        "BROAD_ACCESS",
        "ROLE_OVERLAP",
        "AGENT_TOML",
    ] {
        assert!(has(&v, id))
    }
    assert!(!has(&v, "REFERENCE_MISSING"));
    put(r, "skills/other/SKILL.md", "private-body");
    assert!(has(&run(r, &args, 1), "REFERENCE_MISSING"));
}
#[test]
fn conflicts_and_duplicates() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(r, "CLAUDE.md", "Always run tests");
    put(r, "CLAUDE.local.md", "Never run tests");
    put(r, ".claude/rules/a.md", "Always run tests");
    put(
        r,
        ".claude/rules/b.md",
        "---\npaths: ['*.java']\n---\nNever run tests",
    );
    let v = run(r, &["check"], 0);
    for id in ["CONFLICT", "DUPLICATE_CONTENT", "UNMATCHED_FILTER"] {
        assert!(has(&v, id))
    }
    put(r, "CLAUDE.local.md", "Local instructions");
    assert!(!has(&run(r, &["check"], 0), "CONFLICT"));
}
#[test]
fn fallback_and_limit() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(
        r,
        "config.toml",
        "project_doc_fallback_filenames=['guide.md']",
    );
    put(r, "guide.md", "private-body");
    let v = run(r, &["check", "--config", "config.toml"], 0);
    assert_eq!(status(&v, "guide.md"), "initial");
    put(r, "CLAUDE.md", "@0.md");
    for i in 0..7 {
        put(r, &format!("{i}.md"), format!("@{}.md", i + 1))
    }
    let v = run(r, &["check"], 2);
    assert!(has(&v, "SCAN_LIMIT"));
    assert_eq!(v["complete"], false);
}
#[test]
fn invalid_options_and_annotations() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(r, ".claude/agents/bad.md", "private-body");
    put(r, "config.toml", "unknown=true");
    let cmd = || Command::new(env!("CARGO_BIN_EXE_ai-instruction-checker"));
    let out = cmd()
        .current_dir(r)
        .args(["check", ".", "--format", "github"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stdout)
            .starts_with("::error file=.claude/agents/bad.md,line=1::FRONTMATTER")
    );
    assert_eq!(
        cmd()
            .current_dir(r)
            .args(["check", "--config", "config.toml"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
    let out = cmd()
        .current_dir(r)
        .args(["check", "--format", "agent-json"])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(has(&v, "FRONTMATTER"));
}

#[test]
fn project_catalogs_are_exact_and_agent_scoped() {
    let dir = tempdir().unwrap();
    let r = dir.path();
    put(
        r,
        "c.toml",
        "[codex_models]\na='custom-model'\n[claude_tools]\na=['mcp__server__read']",
    );
    put(
        r,
        ".codex/agents/a.toml",
        "name='a'\ndescription='review'\nmodel='custom-model'\ndeveloper_instructions='review'",
    );
    put(
        r,
        ".claude/agents/a.md",
        agent("a", "Read, mcp__server__read"),
    );
    let args = ["agents", "check", "--config", "c.toml", "--fail-on", "info"];
    assert_eq!(run(r, &args, 0)["findings"], serde_json::json!([]));
    assert_eq!(
        run(r, &["agents", "check"], 0)["findings"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    put(r, ".claude/agents/b.md", agent("b", "mcp__server__read"));
    put(
        r,
        ".claude/agents/a.md",
        agent("a", "mcp__server__read, mcp__server__raed"),
    );
    put(
        r,
        ".codex/agents/a.toml",
        "name='a'\ndescription='review'\nmodel='custom-model-typo'\ndeveloper_instructions='review'",
    );
    let v = run(r, &args, 1);
    let findings = v["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 3);
    assert!(findings.iter().all(|f| f["rule"] == "UNVERIFIED"));
}
#[test]
fn consumer_examples_do_not_activate_rules_or_mask_bad_filters() {
    let dir = tempdir().unwrap();
    let r = dir.path();
    put(r, "c.toml", "filter_examples=['app/Http/Order.php']");
    let rule = ".claude/rules/api.md";
    put(r, rule, "---\npaths: ['app/Http/**/*.php']\n---\nreview");
    let args = ["check", "--config", "c.toml", "--fail-on", "info"];
    let v = run(r, &args, 0);
    assert_eq!(status(&v, rule), "conditional");
    assert_eq!(v["instructions"][0]["included"], 0);
    assert!(!r.join("app").exists());
    assert_eq!(
        status(
            &run(
                r,
                &[
                    "explain",
                    "--config",
                    "c.toml",
                    "--path",
                    "app/Http/Order.php"
                ],
                0
            ),
            rule
        ),
        "matched"
    );
    assert!(has(&run(r, &["check"], 0), "UNMATCHED_FILTER"));
    put(r, rule, "---\npaths: ['app/Htpp/**/*.php']\n---\nreview");
    assert!(has(&run(r, &args, 1), "UNMATCHED_FILTER"));
    put(
        r,
        rule,
        "---\npaths: ['app/Http/**/*.php', '[']\n---\nreview",
    );
    assert!(has(&run(r, &args, 1), "PATH_FILTER"));
}

#[test]
fn every_rule_triggers_and_clears_after_repair() {
    const A: &str = ".claude/agents/a.md";
    const B: &str = ".claude/agents/b.md";
    const C: &str = "CLAUDE.md";
    const R: &str = ".claude/rules/check.md";
    for &(id, level, _) in ai_instruction_checker::RULES {
        let d = tempdir().unwrap();
        let r = d.path();
        let valid = agent("a", "Read");
        let mut args = vec!["check", "--fail-on", "info"];
        if matches!(id, "CONFIG_INPUT" | "ROLE_PAIR" | "FILTER_EXPECTATION") {
            args.extend(["--config", "c.toml"])
        }
        let (file, bad, good) = match id {
            "CLAUDE_LIMIT" | "CLAUDE_SKIP" | "CLAUDE_STARTUP" | "INSTRUCTION_SIZE" => {
                put(r, "c.toml", "[hygiene]\nversion=1\nclaude_context='200k'");
                args.extend(["--config", "c.toml"]);
                if id == "CLAUDE_LIMIT" {
                    ("nested/CLAUDE.md", "x".repeat(40001), "ok".into())
                } else {
                    (
                        C,
                        "x".repeat(match id {
                            "CLAUDE_SKIP" => 4194305,
                            "CLAUDE_STARTUP" => 40000,
                            _ => 20481,
                        }),
                        "ok".into(),
                    )
                }
            }
            "CONFIG_INPUT" => {
                put(r, A, &valid);
                (
                    "c.toml",
                    "claude_agents='missing'".into(),
                    "claude_agents='.claude/agents'".into(),
                )
            }
            "FILTER_EXPECTATION" => {
                put(
                    r,
                    "c.toml",
                    format!(
                        "filter_examples=['app/A.php','src/main.rs']\n[[filter_expectations]]\nrule='{R}'\npath='app/A.php'\nmatches=true"
                    ),
                );
                (
                    R,
                    "---\npaths: ['src/*.rs']\n---\nprivate-body".into(),
                    "---\npaths: ['app/*.php']\n---\nprivate-body".into(),
                )
            }
            "ROLE_PAIR" => {
                put(
                    r,
                    "c.toml",
                    "[[role_pairs]]\ncodex='a'\nclaude='a'\nrole='.codex/agent-instructions/a.md'",
                );
                put(r, ".codex/agent-instructions/a.md", "private-body");
                put(
                    r,
                    ".codex/agents/a.toml",
                    "name='a'\ndescription='reviewer'\ndeveloper_instructions='Read .codex/agent-instructions/a.md'",
                );
                (A, agent("b", "Read"), valid)
            }
            "SCAN_LIMIT" => (C, "x".repeat(1024 * 1024 + 1), "ok".into()),
            "UNREADABLE" => {
                put(r, C, [0xff]);
                assert!(has(&run(r, &["check"], 2), id));
                put(r, C, "ok");
                assert!(!has(&run(r, &["check"], 0), id));
                continue;
            }
            "OUT_OF_SCOPE" => (C, "@../outside.md".into(), "No imports".into()),
            "EMPTY" => (C, " ".into(), "ok".into()),
            "DUPLICATE_CONTENT" => {
                put(r, "CLAUDE.local.md", "same");
                (C, "same".into(), "different".into())
            }
            "CODEX_SHADOWED" => {
                put(r, "AGENTS.md", "base");
                ("AGENTS.override.md", "override".into(), String::new())
            }
            "CODEX_BUDGET" => ("AGENTS.md", "x".repeat(32769), "x".repeat(32768)),
            "IMPORT_MISSING" => (C, "@missing.md".into(), "Read missing.md".into()),
            "IMPORT_CYCLE" => (C, "@CLAUDE.md".into(), "ok".into()),
            "FRONTMATTER" => (A, "---\nname: [\n---\nx".into(), valid),
            "PATH_FILTER" => (R, "---\npaths: [\"[\"]\n---\nx".into(), "ok".into()),
            "UNMATCHED_FILTER" => {
                put(r, "src/lib.rs", "");
                (
                    R,
                    "---\npaths: ['src/*.py']\n---\nx".into(),
                    "---\npaths: ['src/*.rs']\n---\nx".into(),
                )
            }
            "CONFLICT" => (
                C,
                "Always run tests\nNever run tests".into(),
                "Always run tests\n```\nNever run tests\n```".into(),
            ),
            "AGENT_TOML" => (
                ".codex/agents/a.toml",
                "name=[".into(),
                "name='a'\ndescription='role a'\ndeveloper_instructions='review'".into(),
            ),
            "AGENT_FIELD" => (
                A,
                valid.replace("tools: Read", "maxTurns: false"),
                valid.replace("tools: Read", "maxTurns: 3"),
            ),
            "AGENT_DUPLICATE" => {
                put(r, B, agent("b", "Read"));
                (A, valid.replace("name: a", "name: b"), valid)
            }
            "TOOL_CONFLICT" => (
                A,
                valid.replace("tools: Read", "tools: Read\ndisallowedTools: Read"),
                valid,
            ),
            "REFERENCE_MISSING" => (A, format!("{valid}\n[role](missing.md)"), valid),
            "DELEGATION_UNKNOWN" => (
                A,
                format!("{} handoff", agent("a", "Agent(missing)")),
                valid,
            ),
            "DELEGATION_SELF" => (A, format!("{} handoff", agent("a", "Agent(a)")), valid),
            "DELEGATION_CYCLE" => {
                put(r, B, format!("{} handoff", agent("b", "Agent(a)")));
                (A, format!("{} handoff", agent("a", "Agent(b)")), valid)
            }
            "UNVERIFIED" => (
                A,
                valid.replace("tools: Read", "disallowedTools: Custom"),
                valid,
            ),
            "BROAD_ACCESS" => (
                A,
                valid.replace("tools: Read", "permissionMode: bypassPermissions"),
                valid,
            ),
            "ROLE_OVERLAP" => {
                put(r, B, agent("b", "Read"));
                (A, valid.replace("role a", "role b"), valid)
            }
            "HANDOFF" => {
                let text = agent("a", "Agent(Plan)");
                (A, text.clone(), format!("{text} handoff"))
            }
            _ => panic!("Missing CLI pair for {id}"),
        };
        put(r, file, bad);
        let report = run(r, &args, if level == "incomplete" { 2 } else { 1 });
        if args.contains(&"--config") {
            let out = Command::new(env!("CARGO_BIN_EXE_ai-instruction-checker"))
                .args(&args)
                .arg("--root")
                .arg(r)
                .args(["--format", "github"])
                .output()
                .unwrap();
            let log = String::from_utf8(out.stdout).unwrap();
            assert!(log.contains(id) && !log.contains("private-body"));
        }
        assert!(has(&report, id), "{id}");
        assert_eq!(report["complete"], level != "incomplete");
        if id == "CODEX_SHADOWED" {
            fs::remove_file(r.join(file)).unwrap()
        } else {
            put(r, file, good)
        }
        assert_eq!(run(r, &args, 0)["findings"], serde_json::json!([]), "{id}");
    }
}

#[test]
fn nested_rules_and_estimates() {
    let d = tempdir().unwrap();
    let r = d.path();
    let rule = "sub/.claude/rules/doc/rust.md";
    let common = "sub/.claude/rules/common.md";
    put(r, rule, "---\npaths: ['*.rs']\n---\nprivate-body");
    put(r, common, "12345");
    put(r, "sub/main.rs", "");
    let v = run(r, &["explain", "--path", "main.rs", "--fail-on", "info"], 0);
    assert_eq!(status(&v, rule), "conditional");
    assert_eq!(status(&v, common), "conditional");
    assert!(v["instructions"][0].get("estimated_tokens").is_none());
    let v = run(
        r,
        &["explain", "--path", "sub/main.rs", "--estimate-tokens"],
        0,
    );
    assert_eq!(status(&v, rule), "matched");
    assert_eq!(status(&v, common), "matched");
    assert_eq!(v["instructions"][0]["estimated_tokens"], 2);
    assert_eq!(
        status(&run(r, &["check", "--cwd", "sub"], 0), common),
        "initial"
    );
}

#[test]
fn explicit_files_and_source_lines() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(r, ".claude/CLAUDE.md", "private-body");
    let v = run(r, &["check", ".claude/CLAUDE.md"], 0);
    assert_eq!(status(&v, ".claude/CLAUDE.md"), "initial");
    put(
        r,
        ".claude/agents/x.md",
        format!("{}\n[doc](gone.md)", agent("x", "Agent(x)")),
    );
    put(
        r,
        ".codex/agents/y.toml",
        "name='y'\ndescription='role'\ndeveloper_instructions='review'\nnickname_candidates=3",
    );
    let v = run(r, &["agents", "list"], 1);
    for (id, line) in [
        ("AGENT_FIELD", 4),
        ("DELEGATION_SELF", 4),
        ("REFERENCE_MISSING", 7),
    ] {
        assert!(
            v["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["rule"] == id && f["line"] == line),
            "{id}"
        );
    }
}

#[cfg(unix)]
#[test]
fn shared_rule_directory_and_cycles() {
    use std::os::unix::fs::symlink;
    let d = tempdir().unwrap();
    let r = d.path();
    put(r, "shared/one.md", "private-body");
    fs::create_dir(r.join(".claude")).unwrap();
    symlink("../shared", r.join(".claude/rules")).unwrap();
    let v = run(r, &["check"], 0);
    assert_eq!(status(&v, ".claude/rules/one.md"), "initial");
    assert_eq!(v["instructions"][0]["origin"], "shared/one.md");
    symlink(".", r.join("shared/again")).unwrap();
    assert!(has(&run(r, &["check"], 2), "SCAN_LIMIT"));
}

#[test]
fn hostile_instructions_stay_data_and_scans_leave_no_files() {
    let d = tempdir().unwrap();
    let r = d.path();
    let text = "private-body\n```sh\ntouch executed\n```\n@missing.md";
    put(r, "CLAUDE.md", text);
    let out = Command::new(env!("CARGO_BIN_EXE_ai-instruction-checker"))
        .current_dir(r)
        .args(["check", ".", "--format", "github"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let log = String::from_utf8(out.stdout).unwrap();
    assert!(log.contains("IMPORT_MISSING"));
    assert!(!log.contains("private-body"));
    assert_eq!(fs::read_dir(r).unwrap().count(), 1);
    assert_eq!(fs::read_to_string(r.join("CLAUDE.md")).unwrap(), text);
}

#[test]
fn codex_user_and_project_budgets_are_separate() {
    let d = tempdir().unwrap();
    let r = d.path().join("repo");
    put(d.path(), "user/AGENTS.md", "private-body");
    put(&r, "AGENTS.md", "ROOT_FIXTURE");
    put(&r, "config.toml", "project_doc_max_bytes=5");
    let v = run(
        &r,
        &[
            "explain",
            "--profile",
            "codex",
            "--config",
            "config.toml",
            "--user-root",
            "../user",
            "--estimate-tokens",
        ],
        0,
    );
    assert_eq!(v["instructions"][0]["included"], 12);
    assert_eq!(v["instructions"][1]["included"], 5);
    assert_eq!(v["instructions"][1]["estimated_tokens"], 2);
    assert_eq!(status(&v, "AGENTS.md"), "truncated");
}
#[test]
fn code_examples_hide_imports_and_directives_only_until_they_close() {
    let args = &["check", "--profile", "claude-code"];
    for (text, code) in [
        // A longer fence quotes a shorter one.
        ("````md\n```\n@missing/one.md\n```\n````\n", 0),
        ("~~~~\n~~~\n@missing/one.md\n~~~\n~~~~\n", 0),
        // Another marker, a shorter run or an info string does not close a fence.
        ("```\n~~~\n@missing/one.md\n```\n", 0),
        ("```\n```sh\n@missing/one.md\n```\n", 0),
        ("```sh\n~~~\n```\n@missing/one.md\n", 1),
        ("````\n```\n````\n@missing/one.md\n", 1),
        ("```\ncode\n`````\n@missing/one.md\n", 1),
        // Inline code that starts a line is not a fence.
        ("```inline```\n@missing/one.md\n", 1),
        // A span ends at a run of the same length.
        ("Write ``@missing/one.md`` here\n", 0),
        ("Write ``a ` @missing/one.md`` here\n", 0),
        ("Write ``a\n@missing/one.md`` here\n", 0),
        ("Write ``a`` then @missing/one.md\n", 1),
        ("Write `a` then @missing/one.md\n", 1),
    ] {
        let d = tempdir().unwrap();
        put(d.path(), "CLAUDE.md", text);
        let v = run(d.path(), args, code);
        assert_eq!(has(&v, "IMPORT_MISSING"), code == 1, "{text}");
    }
    let d = tempdir().unwrap();
    put(
        d.path(),
        "CLAUDE.md",
        "Always run tests\n\n````md\n```\nNever run tests\n```\n````\n",
    );
    assert!(!has(&run(d.path(), args, 0), "CONFLICT"));
}

#[test]
fn closed_output_pipe_does_not_panic() {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let output = Command::new(env!("CARGO_BIN_EXE_ai-instruction-checker"))
        .args(["rules", "list"])
        .stdout(writer)
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    assert!(output.stderr.is_empty());
}

#[test]
fn explicit_inputs_are_scoped_and_unavailable_catalog_is_reported_once() {
    let d = tempdir().unwrap();
    let r = d.path();
    assert_eq!(run(r, &["check"], 0)["complete"], true);
    let args = ["check", "--config", "c.toml"];
    put(r, "c.toml", "rules='wrong'\nskill_catalog='absent'");
    put(r, "wrong", "not a directory");
    for name in ["a", "b"] {
        put(
            r,
            &format!(".claude/agents/{name}.md"),
            format!("---\nname: {name}\ndescription: {name}\nskills: [missing]\n---\nprivate-body"),
        );
    }
    let v = run(r, &args, 2);
    assert_eq!(v["findings"].as_array().unwrap().len(), 2);
    assert_eq!(v["findings"][0]["detail"], "rules: wrong type");
    assert_eq!(v["findings"][1]["detail"], "skill_catalog: missing");
    run(r, &["check", "--config", "c.toml", "--profile", "codex"], 0);
    put(r, "c.toml", "rules='wrong'");
    run(r, &["agents", "check", "--config", "c.toml"], 0);
    fs::create_dir(r.join("rules")).unwrap();
    put(r, "c.toml", "rules='rules'");
    assert_eq!(run(r, &args, 2)["findings"][0]["detail"], "rules: empty");
    put(r, "rules/doc.md", "private-body");
    put(r, "c.toml", "rules='rules'\nexclude=['rules']");
    assert_eq!(run(r, &args, 2)["findings"][0]["detail"], "rules: excluded");
    put(r, "c.toml", "rules='rules'");
    assert_eq!(run(r, &args, 0)["discovery"][1]["instructions"], 1);
    put(r, "c.toml", "rules='missing'");
    let v = run(
        r,
        &["check", ".claude/agents/a.md", "--config", "c.toml"],
        0,
    );
    assert_eq!(v["discovery"][1]["partial"], true);
    assert_eq!(v["discovery"][1]["agents"], 1);
}

#[test]
fn shared_directory_requires_authorization() {
    let d = tempdir().unwrap();
    let r = &d.path().join("project");
    put(r, "c.toml", "claude_agents='../shared'");
    put(d.path(), "shared/a.md", agent("a", "Read"));
    let v = run(r, &["check", "--config", "c.toml"], 2);
    assert_eq!(
        v["findings"][0]["detail"],
        "claude_agents: outside authorized roots"
    );
    let v = run(
        r,
        &["check", "--config", "c.toml", "--allow-root", "../shared"],
        0,
    );
    assert_eq!(v["discovery"][1]["agents"], 1);
}

#[test]
fn consumer_pattern_reports_and_expectations_do_not_activate_rules() {
    let d = tempdir().unwrap();
    let r = d.path();
    let rule = ".claude/rules/mixed.md";
    put(r, "src/lib.rs", "");
    put(
        r,
        "c.toml",
        r#"filter_examples=["src/lib.rs","mobile/App.swift"]
[[filter_expectations]]
rule=".claude/rules/mixed.md"
path="mobile/App.swift"
matches=true
[[filter_expectations]]
rule=".claude/rules/mixed.md"
path="app/Example.php"
matches=true
[[filter_expectations]]
rule=".claude/rules/mixed.md"
path="docs/README.md"
matches=false"#,
    );
    let args = [
        "check",
        "--config",
        "c.toml",
        "--coverage",
        "--fail-on",
        "warning",
    ];
    put(
        r,
        rule,
        "---\npaths: ['src/*.rs', 'mboile/*.swift','app/*.php','docs/**']\n---\nprivate-body",
    );
    let v = run(r, &args, 1);
    assert_eq!(v["findings"].as_array().unwrap().len(), 2);
    assert!(has(&v, "FILTER_EXPECTATION"));
    assert!(!has(&v, "UNMATCHED_FILTER"));
    assert_eq!(v["coverage"][0]["checkout"], true);
    assert_eq!(v["coverage"][1]["examples"], serde_json::json!([]));
    assert_eq!(v["coverage"][1]["checkout"], false);
    assert_eq!(v["coverage"][1]["index"], 1);
    put(
        r,
        rule,
        "---\npaths: ['src/*.rs', 'mobile/*.swift','app/*.php']\n---\nprivate-body",
    );
    let v = run(r, &args, 0);
    assert_eq!(status(&v, rule), "conditional");
    assert_eq!(v["coverage"][1]["examples"][0], "mobile/App.swift");
    let v = run(
        r,
        &["explain", "--coverage", "--path", "mobile/App.swift"],
        0,
    );
    assert_eq!(v["coverage"][1]["target"], true);
    assert!(!r.join("mobile").exists());
    assert!(run(r, &["check"], 0).get("coverage").is_none());
}

#[test]
fn role_pairs_are_opt_in_and_resolve_aliases() {
    let d = tempdir().unwrap();
    let r = d.path();
    let mut config = String::from(
        "codex_agents='codex'\nclaude_agents='agents'\n[aliases]\n'.codex/agent-instructions'='agents'\n",
    );
    let codex = |n: usize, role: usize| {
        format!(
            "name='c{n}'\ndescription='c{n}'\ndeveloper_instructions='Read .codex/agent-instructions/a{role}.md'"
        )
    };
    for n in 0..9 {
        put(r, &format!("codex/c{n}.toml"), codex(n, n));
        put(
            r,
            &format!("agents/a{n}.md"),
            agent(&format!("a{n}"), "Read"),
        );
        config.push_str(&format!(
            "[[role_pairs]]\ncodex='c{n}'\nclaude='a{n}'\nrole='agents/a{n}.md'\n"
        ));
    }
    put(r, "c.toml", &config);
    let args = ["check", "--config", "c.toml"];
    assert_eq!(run(r, &args, 0)["agents"].as_array().unwrap().len(), 18);
    put(r, "codex/c0.toml", codex(0, 1));
    let v = run(r, &args, 1);
    assert!(has(&v, "ROLE_PAIR"));
    assert_eq!(v["findings"][0]["related"][0], "agents/a0.md");
    assert!(
        v["findings"][0]["detail"]
            .as_str()
            .unwrap()
            .contains("agents/a1.md")
    );
    put(r, "c.toml", config.split("[[role_pairs]]").next().unwrap());
    run(r, &args, 0);
    put(
        r,
        "c.toml",
        config.replace("role='agents/a0.md'", "role='agents/a1.md'"),
    );
    run(r, &args, 0);
    put(r, "agents/duplicate.md", agent("a2", "Read"));
    assert!(has(&run(r, &args, 1), "AGENT_DUPLICATE"));
}

#[test]
fn declaration_audit_requires_complete_scope() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(
        r,
        ".codex/agents/a.toml",
        "name='a'\ndescription='agent'\nmodel='declared'\ndeveloper_instructions='private-body'",
    );
    put(r, ".claude/agents/a.md", agent("a", "Read, Custom"));
    put(
        r,
        "c.toml",
        "[codex_models]\na='declared'\nb='absent'\n[claude_tools]\na=['Custom','Unused']\n[[suppress]]\nrule='EMPTY'\npath='AGENTS.md'\nreason='test'",
    );
    let v = run(r, &["check", "--coverage", "--config", "c.toml"], 0);
    assert_eq!(v["declarations"][0]["used"], true);
    assert_eq!(v["declarations"][1]["used"], false);
    assert_eq!(v["declarations"][2]["identifier"], "Custom");
    assert_eq!(v["declarations"][3]["used"], false);
    assert_eq!(v["unused_suppressions"], serde_json::json!([0]));
    let v = run(
        r,
        &["check", ".codex", "--coverage", "--config", "c.toml"],
        0,
    );
    assert_eq!(v["declarations"].as_array().unwrap().len(), 1);
    assert!(v.get("unused_suppressions").is_none());
}

#[cfg(unix)]
#[test]
fn unreadable_configured_input_is_incomplete_until_repaired() {
    let dir = tempdir().unwrap();
    let r = dir.path();
    put(
        r,
        "c.toml",
        "codex_agents='custom'\n[[suppress]]\nrule='EMPTY'\npath='custom'\nreason='placeholder'",
    );
    std::os::unix::fs::symlink("custom", r.join("custom")).unwrap();
    let args = ["check", "--config", "c.toml"];
    let result = run(r, &args, 2);
    assert_eq!(result["findings"][0]["detail"], "codex_agents: unreadable");
    assert_eq!(result["complete"], false);
    fs::remove_file(r.join("custom")).unwrap();
    put(
        r,
        "custom/a.toml",
        "name='a'\ndescription='review'\ndeveloper_instructions='private-body'",
    );
    assert_eq!(run(r, &args, 0)["discovery"][0]["agents"], 1);
}

#[test]
fn coverage_stops_at_the_row_limit() {
    let d = tempdir().unwrap();
    let r = d.path();
    put(
        r,
        ".claude/rules/many.md",
        format!(
            "---\npaths:\n{}---\nprivate-body",
            "  - 'missing/*.rs'\n".repeat(8193)
        ),
    );
    let result = run(r, &["check", "--coverage"], 2);
    assert!(has(&result, "SCAN_LIMIT"));
    assert_eq!(result["coverage"].as_array().unwrap().len(), 8192);
}

#[test]
fn hygiene_preserves_client_budgets_and_counts_unicode() {
    let d = tempdir().unwrap();
    let root = d.path();
    put(root, ".git/HEAD", "x");
    put(root, "AGENTS.md", "č\r\n");
    put(root, "src/AGENTS.md", "abcdef");
    let base = "project_doc_max_bytes=5\n[hygiene]\nversion=1\ntarget_bytes=4\nwarn_bytes=4\n";
    put(root, "config.toml", base);
    let args = [
        "check",
        "--profile",
        "codex",
        "--config",
        "config.toml",
        "--cwd",
        "src",
        "--estimate-tokens",
    ];
    let v = run(root, &args, 0);
    let first = &v["instructions"][0];
    assert_eq!(first["characters"], 3);
    assert_eq!(first["lines"], 1);
    assert_eq!(first["bytes"], 4);
    assert_eq!(first["estimated_tokens"], 1);
    assert_eq!(first["hygiene"], "target");
    assert_eq!(v["instructions"][1]["included"], 1);
    assert_eq!(v["instructions"][1]["omitted"], 5);
    assert!(has(&v, "CODEX_BUDGET") && has(&v, "INSTRUCTION_SIZE"));
    put(
        root,
        "config.toml",
        format!(
            "{base}\n[[suppress]]\nrule='INSTRUCTION_SIZE'\npath='src/AGENTS.md'\nreason='generated'"
        ),
    );
    let v = run(root, &args, 0);
    assert!(has(&v, "CODEX_BUDGET") && !has(&v, "INSTRUCTION_SIZE"));
    put(root, "config.toml", base.replace("bytes=5", "bytes=98304"));
    put(root, "src/AGENTS.md", "x".repeat(98300));
    let v = run(root, &args, 0);
    assert!(!has(&v, "CODEX_BUDGET"));
    assert_eq!(v["instructions"][1]["included"], 98300);
}

#[test]
fn claude_startup_and_nested_limits_are_independent() {
    let d = tempdir().unwrap();
    let root = d.path();
    put(
        root,
        "CLAUDE.md",
        format!("@AGENTS.md\n{}", "a".repeat(40001)),
    );
    put(root, "AGENTS.md", "shared");
    put(root, "src/CLAUDE.md", "č".repeat(40001));
    put(root, "src/f.php", "");
    let config = "instruction_files='claude-md-and-agents-md'\n[hygiene]\nclaude_context='200k'";
    put(root, "config.toml", config);
    let args = [
        "explain",
        "--profile",
        "claude-code",
        "--config",
        "config.toml",
        "--path",
        "src/f.php",
    ];
    let v = run(root, &args, 0);
    assert!(has(&v, "CLAUDE_STARTUP") && has(&v, "CLAUDE_LIMIT"));
    let list = v["instructions"].as_array().unwrap();
    assert_eq!(
        list.iter()
            .filter(|x| x["path"] == "AGENTS.md" && x["included"] == 6)
            .count(),
        1
    );
    assert!(
        list.iter()
            .any(|x| x["path"] == "CLAUDE.md" && x["omitted"] == 0)
    );
    assert!(
        list.iter()
            .any(|x| x["path"] == "src/CLAUDE.md" && x["omitted"] == 2)
    );
    put(root, "config.toml", config.replace("200k", "1m-later"));
    assert!(!has(&run(root, &args, 0), "CLAUDE_LIMIT"));
    fs::remove_file(root.join("CLAUDE.md")).unwrap();
    for (version, expected) in [
        ("2.1.276", "excluded"),
        ("2.1.277", "initial"),
        ("unknown", "unknown"),
    ] {
        put(
            root,
            "config.toml",
            format!("{config}\nclaude_version='{version}'"),
        );
        assert_eq!(run(root, &args, 0)["instructions"][0]["status"], expected);
    }
}
