use super::*;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;
type Graph = BTreeMap<String, (PathBuf, usize, Vec<String>)>;

fn list(v: &Value) -> Option<Vec<String>> {
    match v {
        Value::Null => Some(vec![]),
        Value::String(s) => {
            let mut depth = 0;
            let mut valid = true;
            let parts = s
                .split(|c| match c {
                    '(' => {
                        depth += 1;
                        false
                    }
                    ')' => {
                        depth -= 1;
                        valid &= depth >= 0;
                        false
                    }
                    ',' => depth == 0,
                    _ => false,
                })
                .map(|s| s.trim().to_owned())
                .collect();
            (valid && depth == 0).then_some(parts)
        }
        Value::Array(a) => a.iter().map(|x| x.as_str().map(String::from)).collect(),
        _ => None,
    }
    .filter(|l| l.iter().all(|s| !s.trim().is_empty()))
}
fn line(text: &str, k: &str) -> usize {
    text.lines()
        .position(|l| {
            l.trim_start()
                .strip_prefix(k)
                .is_some_and(|rest| rest.trim_start().starts_with([':', '=']))
        })
        .map_or(1, |i| i + 1)
}
impl Scan {
    pub(super) fn agents(&mut self, profile: &'static str) {
        let codex = profile == "codex";
        let (dir, ext) = if codex {
            (
                self.config
                    .codex_agents
                    .as_deref()
                    .unwrap_or(".codex/agents"),
                "toml",
            )
        } else {
            (
                self.config
                    .claude_agents
                    .as_deref()
                    .unwrap_or(".claude/agents"),
                "md",
            )
        };
        let base = self.root.join(dir);
        let mut graph = Graph::new();
        let mut descriptions = BTreeMap::new();
        for p in self
            .files
            .iter()
            .filter(|p| p.parent() == Some(&base) && p.extension().is_some_and(|x| x == ext))
            .cloned()
            .collect::<Vec<_>>()
        {
            let Some(t) = self.load(&p) else { continue };
            let (v, prompt) = if codex {
                let v = match toml::from_str::<Value>(&t) {
                    Ok(v) => v,
                    Err(e) => {
                        let l = e.span().map_or(1, |r| {
                            t.as_bytes()[..r.start.min(t.len())]
                                .iter()
                                .filter(|c| **c == b'\n')
                                .count()
                                + 1
                        });
                        self.finding("AGENT_TOML", &p, l, "", vec![]);
                        continue;
                    }
                };
                let s = v["developer_instructions"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                (v, s)
            } else {
                match resolve::header(&t) {
                    Ok((v, s)) => (v, s.to_owned()),
                    Err(i) => {
                        self.finding("FRONTMATTER", &p, i, "", vec![]);
                        continue;
                    }
                }
            };
            for field in ["name", "description"] {
                if v[field].as_str().is_none_or(|x| x.trim().is_empty()) {
                    self.finding("AGENT_FIELD", &p, line(&t, field), field, vec![])
                }
            }
            if prompt.trim().is_empty() {
                let key = if codex {
                    "developer_instructions"
                } else {
                    "prompt"
                };
                self.finding("AGENT_FIELD", &p, line(&t, key), key, vec![])
            }
            let fields = if codex {
                &[
                    ("model_verbosity", "low medium high"),
                    (
                        "sandbox_mode",
                        "read-only workspace-write danger-full-access",
                    ),
                    (
                        "model_reasoning_effort",
                        "none minimal low medium high xhigh",
                    ),
                ][..]
            } else {
                &[
                    ("memory", "user project local"),
                    ("isolation", "worktree"),
                    ("effort", "low medium high xhigh max"),
                    (
                        "permissionMode",
                        "default manual acceptEdits dontAsk bypassPermissions plan auto",
                    ),
                ][..]
            };
            for &(key, values) in fields {
                if let Some(val) = v.get(key)
                    && val
                        .as_str()
                        .is_none_or(|s| !values.split_whitespace().any(|a| a == s))
                {
                    self.finding("AGENT_FIELD", &p, line(&t, key), key, vec![])
                }
            }
            for (key, value) in v.as_object().unwrap() {
                let valid = match (codex, key.as_str()) {
                    (true, "nickname_candidates") => value.as_array().is_some_and(|a| {
                        a.iter()
                            .all(|n| n.as_str().is_some_and(|s| !s.trim().is_empty()))
                    }),
                    (true, "sandbox_workspace_write") | (false, "hooks") => value.is_object(),
                    (false, "maxTurns") => value.as_u64().is_some_and(|n| n > 0),
                    (false, "background" | "omitClaudeMd") => value.is_boolean(),
                    (false, "initialPrompt") => value.is_string(),
                    (false, "mcpServers") => value
                        .as_array()
                        .is_some_and(|a| a.iter().all(|n| n.is_string() || n.is_object())),
                    _ => true,
                };
                if !valid {
                    self.finding("AGENT_FIELD", &p, line(&t, key), key, vec![])
                }
            }
            if let Some(model) = v.get("model") {
                let rule = match model.as_str() {
                    Some("sonnet" | "opus" | "haiku" | "inherit") if !codex => None,
                    None => Some("AGENT_FIELD"),
                    Some(id) if id.trim().is_empty() => Some("AGENT_FIELD"),
                    Some(id)
                        if codex
                            && v["name"]
                                .as_str()
                                .and_then(|name| self.config.codex_models.get(name))
                                .is_some_and(|expected| expected == id) =>
                    {
                        self.record_declaration("codex_models", v["name"].as_str().unwrap(), id);
                        None
                    }
                    _ => Some("UNVERIFIED"),
                };
                if let Some(id) = rule {
                    self.finding(id, &p, line(&t, "model"), "model", vec![])
                }
            }
            if v["permissionMode"] == "bypassPermissions"
                || v["sandbox_mode"] == "danger-full-access"
            {
                self.finding(
                    "BROAD_ACCESS",
                    &p,
                    line(
                        &t,
                        if codex {
                            "sandbox_mode"
                        } else {
                            "permissionMode"
                        },
                    ),
                    "permissions",
                    vec![],
                )
            }
            let edges = if codex {
                vec![]
            } else {
                self.tools(&p, &v, &t)
            };
            let tools_line = line(&t, "tools");
            if !edges.is_empty() && !prompt.to_lowercase().contains("handoff") {
                self.finding("HANDOFF", &p, tools_line, "", vec![])
            }
            let start = if codex {
                line(&t, "developer_instructions")
            } else {
                t[..t.len() - prompt.len()].lines().count() + 1
            };
            let roles = self.references(&p, &prompt, start);
            let Some(name) = v["name"].as_str().filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            if let Some((first, ..)) = graph.get(name) {
                self.finding(
                    "AGENT_DUPLICATE",
                    &p,
                    line(&t, "name"),
                    "name",
                    vec![self.label(first)],
                )
            } else {
                graph.insert(name.into(), (p.clone(), tools_line, edges));
            }
            if let Some(desc) = v["description"].as_str()
                && let Some(first) = descriptions.insert(desc.to_owned(), self.label(&p))
            {
                self.finding(
                    "ROLE_OVERLAP",
                    &p,
                    line(&t, "description"),
                    "description",
                    vec![first],
                )
            }
            self.report.agents.push(Agent {
                profile,
                name: name.into(),
                origin: self.label(&p),
                scope: "project",
                roles,
            });
        }
        let mut done = BTreeSet::new();
        for name in graph.keys() {
            self.edges(name, &graph, &mut vec![], &mut done)
        }
    }
    fn tools(&mut self, p: &Path, v: &Value, t: &str) -> Vec<String> {
        let mut edges = vec![];
        for key in ["tools", "disallowedTools", "skills"] {
            if list(&v[key]).is_none() || v.get(key).is_some_and(Value::is_null) {
                self.finding("AGENT_FIELD", p, line(t, key), key, vec![])
            }
        }
        let deny: BTreeSet<_> = list(&v["disallowedTools"])
            .unwrap_or_default()
            .into_iter()
            .collect();
        const KNOWN: &str = "Read Glob Grep Bash Edit Write Agent Task WebSearch WebFetch Skill NotebookEdit TodoWrite AskUserQuestion";
        let mut known = |tool: &str| {
            if !self.step() {
                return false;
            }
            let name = tool.split('(').next().unwrap();
            if KNOWN.split_whitespace().any(|n| name == n) {
                return true;
            }
            if let Some(agent) = v["name"].as_str()
                && self
                    .config
                    .claude_tools
                    .get(agent)
                    .is_some_and(|tools| tools.contains(tool))
            {
                self.record_declaration("claude_tools", agent, tool);
                return true;
            }
            false
        };
        // Check all tools even after a miss so the audit records later matches.
        let unknown_deny = deny.iter().filter(|tool| !known(tool)).count() > 0;
        let tools = list(&v["tools"]).unwrap_or_default();
        let unknown = tools.iter().filter(|tool| !known(tool)).count() > 0;
        if unknown_deny {
            self.finding(
                "UNVERIFIED",
                p,
                line(t, "disallowedTools"),
                "disallowedTools",
                vec![],
            )
        }
        let tools_line = line(t, "tools");
        for tool in tools {
            let name = tool.split('(').next().unwrap();
            if !self.step() {
                break;
            }
            if deny.contains(&tool) || deny.contains(name) {
                self.finding("TOOL_CONFLICT", p, tools_line, "tools", vec![])
            }
            if matches!(name, "Agent" | "Task")
                && let Some(targets) = tool
                    .strip_prefix(name)
                    .and_then(|s| s.strip_prefix('('))
                    .and_then(|s| s.strip_suffix(')'))
            {
                if targets.split(',').any(|s| s.trim().is_empty()) {
                    self.finding("AGENT_FIELD", p, tools_line, "tools", vec![])
                } else {
                    edges.extend(targets.split(',').map(|s| s.trim().to_string()))
                }
            }
        }
        if unknown {
            self.finding("UNVERIFIED", p, line(t, "tools"), "tools", vec![])
        }
        if let Some(dir) = &self.config.skill_catalog {
            let root = self.root.join(dir);
            if self.safe(&root).is_ok_and(|d| d.is_dir()) {
                let skills_line = line(t, "skills");
                for skill in list(&v["skills"]).unwrap_or_default() {
                    if !self.step() {
                        break;
                    }
                    if !self
                        .safe(&root.join(skill).join("SKILL.md"))
                        .is_ok_and(|f| f.is_file())
                    {
                        self.finding("REFERENCE_MISSING", p, skills_line, "skills", vec![])
                    }
                }
            }
        }
        edges
    }
    fn references(&mut self, p: &Path, prompt: &str, start: usize) -> Vec<String> {
        static LINK: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?:\]\(([^\s()]+\.md)(?:#[^)]*)?\)|(?:^|[\s`])((?:\.codex/agent-instructions/|@rules/|@skills/|\.codex/rules/)[\w./-]+\.md)\b)").unwrap()
        });
        let mut roles = vec![];
        for (offset, body) in prompt.lines().enumerate() {
            for cap in LINK.captures_iter(body) {
                if !self.step() {
                    break;
                }
                let value = cap.get(1).or(cap.get(2)).unwrap().as_str();
                if value.contains("://") {
                    continue;
                }
                let path = self.mapped(
                    value,
                    if cap.get(1).is_some() {
                        p.parent().unwrap()
                    } else {
                        &self.root
                    },
                );
                let role = value.contains("agent-instructions/");
                if value.starts_with("@skills/") && self.config.skill_catalog.is_none() {
                    continue;
                }
                match self.safe(&path) {
                    Ok(real) if real.is_file() => {
                        if role && self.load(&path).is_some() {
                            roles.push(self.label(&path))
                        }
                    }
                    Err("OUT_OF_SCOPE") => {
                        self.finding("OUT_OF_SCOPE", p, start + offset, "link", vec![])
                    }
                    _ => self.finding(
                        "REFERENCE_MISSING",
                        p,
                        start + offset,
                        if role { "role document" } else { "local link" },
                        vec![self.label(&path)],
                    ),
                }
            }
        }
        roles
    }
    fn edges<'a>(
        &mut self,
        name: &'a str,
        g: &'a Graph,
        stack: &mut Vec<&'a str>,
        done: &mut BTreeSet<&'a str>,
    ) {
        if !done.insert(name) {
            return;
        }
        let (p, line, targets) = &g[name];
        if stack.len() >= 128 {
            self.finding("SCAN_LIMIT", p, 1, "delegation depth", vec![]);
            return;
        }
        stack.push(name);
        for target in targets {
            if !self.step() {
                break;
            }
            if target == name {
                self.finding("DELEGATION_SELF", p, *line, "tools", vec![])
            } else if stack.contains(&target.as_str()) {
                self.finding(
                    "DELEGATION_CYCLE",
                    p,
                    *line,
                    "tools",
                    stack
                        .iter()
                        .copied()
                        .chain([target.as_str()])
                        .map(|n| self.label(&g[n].0))
                        .collect(),
                )
            } else if g.contains_key(target) {
                self.edges(target, g, stack, done)
            } else if !matches!(target.as_str(), "Explore" | "Plan" | "general-purpose") {
                self.finding("DELEGATION_UNKNOWN", p, *line, "tools", vec![])
            }
        }
        stack.pop();
    }
}
