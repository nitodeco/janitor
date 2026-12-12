use crate::Result;
use serde::Deserialize;
use serde_json::{Value, json};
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
    #[serde(rename = "none")]
    Disabled,
    Claude,
    #[serde(alias = "grok-build")]
    Grok,
    #[serde(alias = "agy")]
    Antigravity,
    OpenCode,
    Pi,
}

impl Agent {
    fn name(&self) -> &'static str {
        match self {
            Self::Disabled => "none",
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Grok => "grok",
            Self::Antigravity => "antigravity",
            Self::OpenCode => "opencode",
            Self::Pi => "pi",
        }
    }

    fn executable(&self) -> &'static str {
        match self {
            Self::Antigravity => "agy",
            _ => self.name(),
        }
    }

    fn configure(&self, command: &mut Command, config: &Config) {
        let effort = config.effort();
        match self {
            Self::Disabled => unreachable!("disabled reviews do not launch an agent"),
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
            Self::Grok => {
                command.args([
                    "--single",
                    "--no-memory",
                    "--no-subagents",
                    "--permission-mode",
                    "dontAsk",
                    "--tools",
                    "web_search",
                    "--allow",
                    "web_search",
                    "--reasoning-effort",
                    effort,
                ]);
            }
            Self::Antigravity => {
                let settings = json!({"permissions": {
                    "deny": ["command(*)", "write_file(*)", "read_file(*)", "mcp(*)"]
                }});
                command.args([
                    "--input-format",
                    "stream-json",
                    "--output-format",
                    "stream-json",
                    "--mode",
                    "plan",
                    "--disable-slash-commands",
                    "--settings",
                    &settings.to_string(),
                    "--effort",
                    effort,
                ]);
            }
            Self::OpenCode => {
                let permission = json!({"*": "deny", "websearch": "allow"});
                let settings = json!({
                    "share": "disabled",
                    "permission": permission,
                    "agent": {"janitor": {"mode": "primary", "permission": permission}}
                });
                command
                    .args(["run", "--pure", "--agent", "janitor", "--variant", effort])
                    .env("OPENCODE_CONFIG_CONTENT", settings.to_string());
            }
            Self::Pi => {
                command.args([
                    "--print",
                    "--no-session",
                    "--no-extensions",
                    "--no-mcp",
                    "--no-skills",
                    "--no-prompt-templates",
                    "--no-context-files",
                    "--thinking",
                    effort,
                ]);

                if let Some(extension) = &config.pi_search_extension {
                    command.args(["--extension", extension, "--tools", "web_search"]);
                } else {
                    command.arg("--no-tools");
                }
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
    pi_search_extension: Option<String>,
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

        if config.disabled() {
            return Ok(config);
        }

        if let Some(model) = &config.model
            && (model.is_empty()
                || model.starts_with('-')
                || model.contains(char::is_whitespace)
                || model.contains(char::is_control))
        {
            return Err("expected a model name without whitespace or leading hyphens".into());
        }

        if let Some(extension) = &config.pi_search_extension
            && (!Path::new(extension).is_absolute() || extension.contains(char::is_control))
        {
            return Err("pi_search_extension requires an absolute path".into());
        }

        match (&config.agent, config.effort()) {
            (Agent::Grok | Agent::Antigravity | Agent::OpenCode, "none")
            | (Agent::Grok | Agent::Pi | Agent::OpenCode, "minimal")
            | (Agent::Pi, "off") => Ok(config),
            (_, "low" | "medium" | "high" | "xhigh" | "max") | (Agent::Codex, "ultra") => {
                Ok(config)
            }
            _ => Err("unsupported reasoning_effort for the selected agent".into()),
        }
    }

    fn effort(&self) -> &str {
        self.reasoning_effort.as_deref().unwrap_or("medium")
    }

    pub fn disabled(&self) -> bool {
        matches!(self.agent, Agent::Disabled)
    }

    pub fn describe(&self) {
        if self.disabled() {
            println!("agent: none");
            return;
        }

        println!(
            "agent: {}\nmodel: {}\nreasoning_effort: {}",
            self.agent.name(),
            self.model.as_deref().unwrap_or("(agent default)"),
            self.effort()
        );

        if matches!(self.agent, Agent::Pi) {
            println!(
                "pi_search_extension: {}",
                self.pi_search_extension
                    .as_deref()
                    .unwrap_or("(none, inventory only)")
            );
        }
    }

    fn command(&self, installed_path: Option<&str>) -> Command {
        let name = self.agent.executable();
        let executable = installed_path
            .filter(|path| match self.agent {
                Agent::Codex => !["claude", "grok", "agy", "opencode", "pi"]
                    .iter()
                    .any(|other| Path::new(path).ends_with(other)),
                _ => Path::new(path).ends_with(name),
            })
            .unwrap_or(name);
        let mut command = Command::new(executable);
        self.agent.configure(&mut command, self);

        if let Some(model) = &self.model {
            command.args(["--model", model]);
        }

        if matches!(self.agent, Agent::Codex) {
            command.arg("-");
        }

        command
    }

    fn prompt(&self, snapshot: &str) -> String {
        let prompt = format!("{}\n{snapshot}", include_str!("review.txt"));

        if matches!(self.agent, Agent::Antigravity) {
            return json!({"event": "user", "message": {"content": prompt}}).to_string();
        }

        prompt
    }

    fn report(&self, stdout: &str) -> Result<String> {
        if stdout.trim().is_empty() {
            return Err("agent returned no report".into());
        }

        match self.agent {
            Agent::Antigravity => antigravity_report(stdout),
            Agent::Pi if self.pi_search_extension.is_none() => Ok(format!(
                "INCOMPLETE — Pi has no search extension. Inventory-only review.\n{stdout}"
            )),
            _ => Ok(stdout.to_owned()),
        }
    }

    pub fn review(&self, installed_path: Option<&str>, snapshot: &str) -> Result<String> {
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
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("cannot launch {name}: {error}"))?;
        let mut stdin = child.stdin.take().ok_or("missing agent input")?;
        let prompt = self.prompt(snapshot);
        let writer = std::thread::spawn(move || writeln!(stdin, "{prompt}"));
        let output = child.wait_with_output()?;
        let sent = writer.join().map_err(|_| "agent input writer failed")?;
        let status = output.status;

        if !status.success() {
            return Err(format!("{name} failed ({status}). Check authentication, model, reasoning effort and CLI version.").into());
        }

        sent?;
        self.report(std::str::from_utf8(&output.stdout)?)
    }
}

fn antigravity_report(stream: &str) -> Result<String> {
    for line in stream.lines().filter(|line| !line.trim().is_empty()) {
        let event: Value = serde_json::from_str(line)?;

        if event["event"] == "result" {
            if event["result"]["status"] != "SUCCESS" {
                return Err("Antigravity review failed".into());
            }

            return event["result"]["response"]
                .as_str()
                .filter(|text| !text.trim().is_empty())
                .map(str::to_owned)
                .ok_or_else(|| "Antigravity returned no report".into());
        }
    }

    Err("missing Antigravity result".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_can_be_disabled_without_deleting_preferences() {
        assert!(
            Config::parse("agent = 'none'\nmodel = 'sonnet'")
                .unwrap()
                .disabled()
        );
        assert!(!Config::default().disabled());
    }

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
    fn agent_selection_overrides_other_installed_executables() {
        for (agent, binary, flag) in [
            ("grok-build", "grok", "--reasoning-effort"),
            ("antigravity", "agy", "--effort"),
            ("opencode", "opencode", "--variant"),
            ("pi", "pi", "--thinking"),
        ] {
            let config = Config::parse(&format!(
                "agent = '{agent}'\nmodel = 'test'\nreasoning_effort = 'high'"
            ))
            .unwrap();
            let command = config.command(Some("/opt/codex"));
            assert_eq!(command.get_program(), binary);
            let args = command.get_args().collect::<Vec<_>>();
            assert!(args.windows(2).any(|pair| pair == [flag, "high"]));
            assert!(args.windows(2).any(|pair| pair == ["--model", "test"]));
            let path = format!("/opt/{binary}");
            assert_eq!(config.command(Some(&path)).get_program(), path.as_str());
            assert_eq!(
                Config::default().command(Some(&path)).get_program(),
                "codex"
            );
        }
    }

    #[test]
    fn antigravity_encodes_one_turn_and_only_prints_the_result() {
        let config = Config::parse("agent = 'agy'").unwrap();
        let prompt = config.prompt("apt=1\nquoted=\"value\"");
        assert_eq!(prompt.lines().count(), 1);
        let event: Value = serde_json::from_str(&prompt).unwrap();
        assert_eq!(event["event"], "user");
        assert!(
            event["message"]["content"]
                .as_str()
                .unwrap()
                .ends_with("apt=1\nquoted=\"value\"")
        );
        let stream = r#"{"event":"step_update","text":"ignored"}
{"event":"result","result":{"status":"SUCCESS","response":"report"}}"#;
        assert_eq!(config.report(stream).unwrap(), "report");
        for bad in [
            "",
            "invalid",
            r#"{"event":"init"}"#,
            r#"{"event":"result","result":{"status":"ERROR","response":"failed"}}"#,
        ] {
            assert!(config.report(bad).is_err());
        }
    }

    #[test]
    fn pi_requires_an_explicit_extension_for_search() {
        let config = Config::parse("agent = 'pi'").unwrap();
        assert!(
            config
                .command(None)
                .get_args()
                .any(|arg| arg == "--no-tools")
        );
        assert!(config.report("report").unwrap().starts_with("INCOMPLETE"));
        let search = Config::parse("agent = 'pi'\npi_search_extension = '/opt/search.ts'").unwrap();
        let command = search.command(None);
        let args = command.get_args().collect::<Vec<_>>();
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--extension", "/opt/search.ts"])
        );
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--tools", "web_search"])
        );
        assert_eq!(search.report("report").unwrap(), "report");
    }

    #[test]
    fn rejects_invalid_or_ambiguous_settings() {
        for input in [
            "agent = 'unknown'",
            "agent = 'pi'\npi_search_extension = 'relative.ts'",
            "agent = 'antigravity'\nreasoning_effort = 'minimal'",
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
