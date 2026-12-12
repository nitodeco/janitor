use crate::Result;
use serde::Deserialize;
use std::{
    env, fs,
    io::{ErrorKind, Write},
    path::Path,
    process::{Command, Stdio},
};

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Agent {
    #[default]
    Codex,
    Claude,
}

impl Agent {
    fn name(&self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
        }
    }

    fn configure(&self, command: &mut Command, effort: &str) {
        match self {
            Self::Codex => {
                command.args([
                    "--search",
                    "exec",
                    "--ignore-user-config",
                    "--disable",
                    "shell_tool",
                    "--ephemeral",
                    "--skip-git-repo-check",
                    "--sandbox",
                    "read-only",
                    "--color",
                    "never",
                    "-c",
                    &format!("model_reasoning_effort=\"{effort}\""),
                ]);
            }
            Self::Claude => {
                command.args([
                    "--print",
                    "--restricted",
                    "--no-session-persistence",
                    "--strict-mcp-config",
                    "--tools",
                    "WebSearch",
                    "--allowedTools",
                    "WebSearch",
                    "--effort",
                    effort,
                ]);
            }
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    agent: Agent,
    model: Option<String>,
    reasoning_effort: Option<String>,
}

impl Config {
    pub fn load() -> Result<Self> {
        let path = env::home_dir()
            .ok_or("cannot locate home directory")?
            .join(".janitor");

        match fs::read_to_string(&path) {
            Ok(contents) => Self::parse(&contents),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
        .map_err(|error| format!("{}: {error}", path.display()).into())
    }

    fn parse(contents: &str) -> Result<Self> {
        let config: Self = toml::from_str(contents)?;

        if let Some(model) = &config.model
            && (model.is_empty()
                || model.starts_with('-')
                || model.contains(char::is_whitespace)
                || model.contains(char::is_control))
        {
            return Err("expected a model name without whitespace or leading hyphens".into());
        }

        match (&config.agent, config.effort()) {
            (_, "low" | "medium" | "high" | "xhigh" | "max") | (Agent::Codex, "ultra") => {
                Ok(config)
            }
            _ => Err("unsupported reasoning_effort for the selected agent".into()),
        }
    }

    fn effort(&self) -> &str {
        self.reasoning_effort.as_deref().unwrap_or("medium")
    }

    pub fn describe(&self) {
        println!(
            "agent: {}\nmodel: {}\nreasoning_effort: {}",
            self.agent.name(),
            self.model.as_deref().unwrap_or("(agent default)"),
            self.effort()
        );
    }

    fn command(&self, installed_path: Option<&str>) -> Command {
        let name = self.agent.name();
        let executable = installed_path
            .filter(|path| match self.agent {
                Agent::Codex => !Path::new(path).ends_with("claude"),
                Agent::Claude => Path::new(path).ends_with("claude"),
            })
            .unwrap_or(name);
        let mut command = Command::new(executable);
        self.agent.configure(&mut command, self.effort());

        if let Some(model) = &self.model {
            command.args(["--model", model]);
        }

        if matches!(self.agent, Agent::Codex) {
            command.arg("-");
        }

        command
    }

    pub fn review(&self, installed_path: Option<&str>, snapshot: &str) -> Result<()> {
        let name = self.agent.name();
        let mut command = self.command(installed_path);

        if let (Some(home), Some(path)) = (env::home_dir(), env::var_os("PATH")) {
            command.env(
                "PATH",
                env::join_paths(env::split_paths(&path).chain([home.join(".local/bin")]))?,
            );
        }

        let mut child = command
            .current_dir("/")
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("cannot launch {name}: {error}"))?;
        let mut stdin = child.stdin.take().ok_or("missing agent input")?;
        let sent = writeln!(stdin, "{}\n{snapshot}", include_str!("review.txt"));
        drop(stdin);
        let status = child.wait()?;

        if !status.success() {
            return Err(format!("{name} failed ({status}). Check authentication, model, reasoning effort and CLI version.").into());
        }

        sent?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_review_keeps_codex_read_only() {
        let config = Config::parse("").unwrap();
        let command = config.command(Some("/opt/bin/codex"));
        let args = command.get_args().collect::<Vec<_>>();
        assert_eq!(command.get_program(), "/opt/bin/codex");
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--sandbox", "read-only"])
        );
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--disable", "shell_tool"])
        );
        assert!(
            args.windows(2)
                .any(|pair| pair == ["-c", "model_reasoning_effort=\"medium\""])
        );
        assert!(!args.iter().any(|arg| *arg == "--model"));
    }

    #[test]
    fn model_and_effort_are_passed_to_codex() {
        let config = Config::parse("model = 'my-model'\nreasoning_effort = 'high'").unwrap();
        let command = config.command(None);
        assert_eq!(command.get_program(), "codex");
        let args = command.get_args().collect::<Vec<_>>();
        assert!(args.windows(2).any(|pair| pair == ["--model", "my-model"]));
        assert!(
            args.windows(2)
                .any(|pair| pair == ["-c", "model_reasoning_effort=\"high\""])
        );
    }

    #[test]
    fn claude_replaces_the_installed_codex_and_only_gets_search() {
        let config =
            Config::parse("agent = 'claude'\nmodel = 'sonnet'\nreasoning_effort = 'low'").unwrap();
        let command = config.command(Some("/opt/bin/codex"));
        assert_eq!(command.get_program(), "claude");
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [
                "--print",
                "--restricted",
                "--no-session-persistence",
                "--strict-mcp-config",
                "--tools",
                "WebSearch",
                "--allowedTools",
                "WebSearch",
                "--effort",
                "low",
                "--model",
                "sonnet"
            ]
        );
    }

    #[test]
    fn rejects_invalid_or_ambiguous_settings() {
        for input in [
            "agent = 'unknown'",
            "agent = 'claude'\nreasoning_effort = 'ultra'",
            "reasoning_effort = 'extreme'",
            "model = ''",
            "model = '--help'",
            "model = 'a b'",
            "model = 'a'\nmodel = 'b'",
            "modle = 'typo'",
            "model =",
        ] {
            assert!(Config::parse(input).is_err(), "{input}");
        }
    }
}
