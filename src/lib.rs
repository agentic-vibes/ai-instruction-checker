mod agents;
mod discovery;
mod report;
mod resolve;
pub use report::*;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub project_doc_fallback_filenames: Vec<String>,
    pub project_doc_max_bytes: Option<usize>,
    pub instruction_files: Option<String>,
    pub aliases: BTreeMap<String, String>,
    pub codex_models: BTreeMap<String, String>,
    pub claude_tools: BTreeMap<String, BTreeSet<String>>,
    pub filter_examples: BTreeSet<String>,
    pub codex_agents: Option<String>,
    pub claude_agents: Option<String>,
    pub rules: Option<String>,
    pub skill_catalog: Option<String>,
    pub exclude: Vec<PathBuf>,
    pub suppress: Vec<Suppression>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suppression {
    pub rule: String,
    pub path: String,
    pub reason: String,
}

pub struct Options {
    pub root: PathBuf,
    pub cwd: PathBuf,
    pub target: Option<PathBuf>,
    pub paths: Vec<PathBuf>,
    pub config: Option<PathBuf>,
    pub allow: Vec<PathBuf>,
    pub user: Option<PathBuf>,
    pub profile: String,
    pub agents_only: bool,
}
struct Scan {
    config: Config,
    root: PathBuf,
    cwd: PathBuf,
    target: Option<PathBuf>,
    allowed: Vec<PathBuf>,
    user: Option<PathBuf>,
    files: BTreeSet<PathBuf>,
    dirs: BTreeSet<PathBuf>,
    cache: BTreeMap<PathBuf, Arc<str>>,
    remaining: usize,
    processed: usize,
    work: usize,
    report: Report,
}
pub fn scan(options: Options) -> Result<Report, &'static str> {
    if !matches!(options.profile.as_str(), "codex" | "claude-code" | "all") {
        return Err("invalid profile");
    }
    let mut s = Scan::discover(&options)?;
    for profile in ["codex", "claude-code"] {
        if options.profile != "all" && options.profile != profile {
            continue;
        }
        if !options.agents_only {
            if profile == "codex" {
                s.codex()
            } else {
                s.claude()
            }
        }
        s.agents(profile);
    }
    s.report.findings.retain(|f| {
        !s.config
            .suppress
            .iter()
            .any(|x| x.rule == f.rule && x.path == f.path && f.severity != "incomplete")
    });
    Ok(s.report)
}
fn local(p: &Path) -> bool {
    !p.is_absolute()
        && p.components().all(|c| {
            matches!(
                c,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        })
}
