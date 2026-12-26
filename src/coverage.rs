use super::*;

impl Scan {
    pub(super) fn record_declaration(&mut self, key: &'static str, agent: &str, identifier: &str) {
        if self.coverage {
            self.declarations.insert(Declaration {
                key,
                agent: agent.into(),
                identifier: identifier.into(),
                used: true,
            });
        }
    }

    fn check_pairs(&mut self) {
        if self.config.role_pairs.is_empty() {
            return;
        }
        let agents: BTreeMap<_, _> = self
            .report
            .agents
            .iter()
            .enumerate()
            .map(|(i, a)| ((a.profile, a.name.clone()), i))
            .collect();
        for pair in std::mem::take(&mut self.config.role_pairs) {
            if !self.step() {
                break;
            }
            let codex = agents
                .get(&("codex", pair.codex.clone()))
                .map(|i| &self.report.agents[*i]);
            let claude = agents
                .get(&("claude-code", pair.claude.clone()))
                .map(|i| &self.report.agents[*i]);
            let expected = self.label(&self.mapped(&pair.role, &self.root));
            let mut related = vec![expected.clone()];
            if let Some(other) = claude {
                related.push(other.origin.clone())
            }
            if let Some(agent) = codex {
                let Some(budget) = self.work.checked_sub(agent.roles.len()).filter(|n| *n > 0)
                else {
                    self.finding(
                        "SCAN_LIMIT",
                        &self.root.clone(),
                        1,
                        "role comparisons",
                        vec![],
                    );
                    self.work = 0;
                    return;
                };
                self.work = budget;
                if claude.is_some() && agent.roles.contains(&expected) {
                    continue;
                }
                related.extend(agent.roles.iter().cloned());
            }
            let origin = codex
                .or(claude)
                .map_or_else(|| self.root.clone(), |a| self.root.join(&a.origin));
            let detail = format!(
                "codex={} ({}) claude={} ({}) expected={} actual={:?}",
                pair.codex,
                if codex.is_some() {
                    "present"
                } else {
                    "missing"
                },
                pair.claude,
                if claude.is_some() {
                    "present"
                } else {
                    "missing"
                },
                expected,
                codex.map_or(&[][..], |a| a.roles.as_slice())
            );
            self.finding("ROLE_PAIR", &origin, 1, &detail, related);
        }
    }

    pub(super) fn finish_coverage(&mut self, o: &Options, full: bool) {
        if full && self.report.complete {
            if o.profile == "all" {
                self.check_pairs()
            }
            for (rule, _) in std::mem::take(&mut self.expected) {
                self.finding(
                    "FILTER_EXPECTATION",
                    &self.root.join(&rule),
                    1,
                    "expected rule has no evaluated path filter",
                    vec![],
                );
            }
        }
        let mut unused: BTreeSet<_> = (0..self.config.suppress.len()).collect();
        let mut suppressions = BTreeMap::new();
        for (i, s) in self.config.suppress.iter().enumerate() {
            suppressions.insert((s.rule.as_str(), s.path.as_str()), i);
        }
        self.report.findings.retain(|f| {
            if f.severity != "incomplete"
                && let Some(i) = suppressions.get(&(f.rule, f.path.as_str()))
            {
                unused.remove(i);
                return false;
            }
            true
        });
        if !self.coverage {
            return;
        }
        let audit = full && self.report.complete && self.config.exclude.is_empty();
        if audit && !o.agents_only && o.profile == "all" {
            self.report.unused_suppressions = Some(unused.into_iter().collect());
        }
        let mut include = |key, agent: &String, identifier: &String| {
            let item = Declaration {
                key,
                agent: agent.clone(),
                identifier: identifier.clone(),
                used: true,
            };
            if self.declarations.contains(&item) {
                self.report.declarations.push(item)
            } else if audit {
                self.report.declarations.push(Declaration {
                    used: false,
                    ..item
                })
            }
        };
        if o.profile != "claude-code" {
            for (agent, id) in &self.config.codex_models {
                include("codex_models", agent, id)
            }
        }
        if o.profile != "codex" {
            for (agent, tools) in &self.config.claude_tools {
                for tool in tools {
                    include("claude_tools", agent, tool)
                }
            }
        }
    }
}
