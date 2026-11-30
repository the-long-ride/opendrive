//! User-level MCP registrations and bundled skill installation.

mod config;
mod profiles;

use anyhow::{bail, ensure, Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const SKILL: &str = include_str!("../../../../skills/opendrive/SKILL.md");
const NAME: &str = "opendrive";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AgentConfig {
    Standard(&'static str),
    Devin,
    OpenCode,
    SkillOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Agent {
    pub id: &'static str,
    pub name: &'static str,
    folder: &'static str,
    config: AgentConfig,
    aliases: &'static [&'static str],
    profile_markers: &'static [&'static str],
    home_override: Option<&'static str>,
    config_in_home: bool,
}

impl Agent {
    const fn new(
        id: &'static str,
        name: &'static str,
        folder: &'static str,
        config: &'static str,
    ) -> Self {
        Self {
            id,
            name,
            folder,
            config: AgentConfig::Standard(config),
            aliases: &[],
            profile_markers: &[],
            home_override: None,
            config_in_home: false,
        }
    }

    fn identifiers(self) -> impl Iterator<Item = &'static str> {
        std::iter::once(self.id).chain(self.aliases.iter().copied())
    }

    fn paths(self, home: &Path) -> (Option<PathBuf>, PathBuf) {
        if self.config == AgentConfig::Devin {
            let (config, skill) = profiles::devin_paths(home);
            return (Some(config), skill);
        }
        let alternate = self
            .home_override
            .and_then(std::env::var_os)
            .filter(|folder| !folder.is_empty());
        let custom = alternate.is_some();
        let dir = alternate
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(self.folder));
        let config_dir = if self.config_in_home && !custom {
            home
        } else {
            &dir
        };
        let config = match self.config {
            AgentConfig::OpenCode if config_dir.join("opencode.jsonc").is_file() => {
                Some(config_dir.join("opencode.jsonc"))
            }
            AgentConfig::OpenCode => Some(config_dir.join("opencode.json")),
            AgentConfig::Standard(name) => Some(config_dir.join(name)),
            _ => None,
        };
        (config, dir.join("skills/opendrive/SKILL.md"))
    }

    pub(crate) fn supports_mcp(self) -> bool {
        self.config != AgentConfig::SkillOnly
    }
}

pub(crate) const AGENTS: &[Agent] = &[
    Agent {
        home_override: Some("CODEX_HOME"),
        ..Agent::new("codex", "Codex", ".codex", "config.toml")
    },
    Agent {
        home_override: Some("CLAUDE_CONFIG_DIR"),
        config_in_home: true,
        ..Agent::new("claude", "Claude Code", ".claude", ".claude.json")
    },
    Agent::new("cursor", "Cursor", ".cursor", "mcp.json"),
    Agent {
        aliases: &["antigravity-cli", "antigravity-ide", "agy"],
        profile_markers: &[
            ".gemini/antigravity",
            ".gemini/antigravity-cli",
            ".gemini/antigravity-ide",
        ],
        ..Agent::new(
            "antigravity",
            "Antigravity",
            ".gemini/config",
            "mcp_config.json",
        )
    },
    Agent {
        aliases: &["devin-desktop", "windsurf", "surf"],
        config: AgentConfig::Devin,
        profile_markers: &[".codeium/windsurf"],
        ..Agent::new("devin", "Devin", "", "")
    },
    Agent::new("kiro", "Kiro", ".kiro", "settings/mcp.json"),
    Agent {
        config: AgentConfig::OpenCode,
        ..Agent::new("opencode", "OpenCode", ".config/opencode", "")
    },
    Agent {
        home_override: Some("PI_CODING_AGENT_DIR"),
        ..Agent::new("pi", "Pi", ".pi/agent", "mcp.json")
    },
    Agent {
        config: AgentConfig::SkillOnly,
        aliases: &["dsh"],
        home_override: Some("DSH_HOME"),
        ..Agent::new("deepseek-harness", "DeepSeek Harness", ".dsh", "")
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    InstallMcp(Uuid),
    UninstallMcp,
    InstallSkill,
    UninstallSkill,
}

#[derive(Debug, Clone)]
pub(crate) struct AgentStatus {
    pub detected: bool,
    pub mcp: Result<bool, String>,
    pub skill: Result<bool, String>,
}

pub(crate) fn status(agent: Agent) -> Result<AgentStatus> {
    let home = std::env::home_dir().context("User profile folder is unavailable")?;
    let (config, skill) = agent.paths(&home);
    let detected = config.as_deref().is_some_and(Path::is_file)
        || skill
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .is_some_and(Path::is_dir)
        || agent
            .profile_markers
            .iter()
            .any(|marker| home.join(marker).is_dir())
        || agent.id != "pi"
            && std::env::var_os("PATH").is_some_and(|path| {
                std::env::split_paths(&path).any(|dir| {
                    agent
                        .identifiers()
                        .filter(|name| !matches!(*name, "surf" | "dsh"))
                        .any(|name| {
                            dir.join(name).is_file()
                                || cfg!(windows)
                                    && ["exe", "cmd"]
                                        .iter()
                                        .any(|ext| dir.join(format!("{name}.{ext}")).is_file())
                        })
                })
            });
    let mcp = match (agent.config, config.as_deref()) {
        (AgentConfig::OpenCode, Some(path)) => config::opencode::installed(path),
        (AgentConfig::Devin, Some(path)) => profiles::devin_installed(&home, path),
        (_, Some(path)) => config::installed(path),
        _ => Ok(false),
    }
    .map_err(|error| format!("{error:#}"));
    let skill = if agent.config == AgentConfig::Devin {
        profiles::devin_skill_installed(&home, &skill)
    } else {
        profiles::skill_installed(&skill)
    }
    .map_err(|error| format!("{error:#}"));
    Ok(AgentStatus {
        detected,
        mcp,
        skill,
    })
}

fn read(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(raw) => Ok(Some(raw)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Read {}", path.display())),
    }
}

pub(crate) fn apply(agent: Agent, change: Change) -> Result<()> {
    let home = std::env::home_dir().context("User profile folder is unavailable")?;
    let (config, skill) = agent.paths(&home);
    let account = match change {
        Change::InstallMcp(account) => Some(account),
        Change::UninstallMcp => None,
        Change::UninstallSkill if agent.config == AgentConfig::Devin => {
            return profiles::remove_devin_skill(&home, &skill);
        }
        Change::InstallSkill | Change::UninstallSkill => {
            return profiles::edit_skill(&skill, change == Change::InstallSkill);
        }
    };
    let config = config.context("DeepSeek Harness MCP setup requires a configuration bundle")?;
    match agent.config {
        AgentConfig::OpenCode => config::opencode::edit(&config, account),
        AgentConfig::Devin if account.is_none() => profiles::remove_devin_mcp(&home, &config),
        _ => config::edit(&config, account),
    }
}

pub(crate) fn run_command(args: Vec<String>) -> Result<()> {
    const USAGE: &str = "Usage: opendrive agents list | install-mcp <agent|all> --account UUID | uninstall-mcp <agent|all> | install-skill <agent|all> | uninstall-skill <agent|all>";
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if args == ["list"] {
        for &agent in AGENTS {
            match status(agent) {
                Ok(state) => {
                    println!(
                        "{} ({})  detected={}  mcp={}  skill={}",
                        agent.name,
                        agent.id,
                        state.detected,
                        state.mcp.as_ref().copied().unwrap_or(false),
                        state.skill.as_ref().copied().unwrap_or(false),
                    );
                    for error in [state.mcp, state.skill].into_iter().filter_map(Result::err) {
                        eprintln!("{}: {error}", agent.name);
                    }
                }
                Err(error) => eprintln!("{}: {error:#}", agent.name),
            }
        }
        return Ok(());
    }
    let (target, change) = match args.as_slice() {
        ["install-mcp", target, "--account", account] => (
            *target,
            Change::InstallMcp(
                account
                    .parse()
                    .context("Provide a valid Drive account UUID")?,
            ),
        ),
        ["uninstall-mcp", target] => (*target, Change::UninstallMcp),
        ["install-skill", target] => (*target, Change::InstallSkill),
        ["uninstall-skill", target] => (*target, Change::UninstallSkill),
        _ => bail!(USAGE),
    };
    if target != "all" {
        let agent = AGENTS
            .iter()
            .find(|agent| agent.identifiers().any(|id| id == target))
            .context("Unknown agent. Run opendrive agents list.")?;
        return apply(*agent, change);
    }
    let mut errors = Vec::new();
    for &agent in AGENTS {
        let result = status(agent).and_then(|state| {
            let relevant = match change {
                Change::InstallMcp(_) => agent.supports_mcp() && state.detected,
                Change::InstallSkill => state.detected,
                Change::UninstallMcp => state.mcp.map_err(anyhow::Error::msg)?,
                Change::UninstallSkill => state.skill.map_err(anyhow::Error::msg)?,
            };
            if relevant {
                apply(agent, change)?;
                println!("{}: updated", agent.name);
            }
            Ok(())
        });
        if let Err(error) = result {
            errors.push(format!("{}: {error:#}", agent.name));
        }
    }
    ensure!(errors.is_empty(), "{}", errors.join("\n"));
    Ok(())
}
