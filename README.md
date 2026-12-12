# Janitor

Janitor automatically patches a Debian or Ubuntu server. Optionally, a coding agent checks security advisories against installed packages and requests immediate updates for straightforward fixes. Install it once per host. Each server runs independently, with no central controller, SSH inventory, or continuously running Janitor process.

| Local time | Job | What happens |
| --- | --- | --- |
| 00:00, 06:00, 12:00, 18:00 | Patch | Refresh APT, run `unattended-upgrade` as root, then list pending updates and the reboot marker. |
| 03:00 by default | Optional review | Check the last three days of security news, request eligible fixes, and verify package versions. |

Both jobs write to the systemd journal. Janitor sends no alerts, even for critical findings. The patch timer runs independently of reviews.

## Install

On a 64-bit Debian or Ubuntu server with systemd (x86_64 or ARM64), run:

```sh
curl -fsSL https://raw.githubusercontent.com/nitodeco/janitor/main/install.sh | sudo bash
```

A fresh install enables automatic patching every six hours. **No AI account or agent is required.** Check the timers and recent logs with `sudo janitor status`.

The [installer](install.sh) runs as root. It installs missing prerequisites with APT, downloads the [latest release](https://github.com/nitodeco/janitor/releases/latest) for your CPU, and verifies the archive against GitHub’s SHA-256 digest before running the binary. To inspect the script before running it, download it with `curl -fsSL https://raw.githubusercontent.com/nitodeco/janitor/main/install.sh -o install.sh`, review it, then run `sudo bash install.sh`.

For optional nightly reviews, authenticate a [supported agent](#supported-agents) as a non-root user and run the following command from that account. The default agent is Codex. Omit `02:30` to use 03:00 local time.

```sh
curl -fsSL https://raw.githubusercontent.com/nitodeco/janitor/main/install.sh | sudo bash -s -- --agent 02:30
```

Rerunning the plain installer updates the binary and keeps existing review units, including their account and schedule. Pass `--no-agent` explicitly to remove reviews. The installer leaves `~/.janitor` untouched.

Janitor uses the host's [unattended-upgrades policy](https://ubuntu.com/server/docs/how-to/software/automatic-updates/). Check the allowed repositories, exclusions, and reboot settings under `/etc/apt/apt.conf.d/`. Preview eligible upgrades with `sudo unattended-upgrade --dry-run --verbose`.

The installer copies Janitor to `/usr/local/bin/janitor`, writes the selected systemd units under `/etc/systemd/system/`, and prints the next scheduled runs. A missed run can start when the server comes back online. Existing APT timers stay in place.

| Switch modes | Effect |
| --- | --- |
| `sudo janitor install` | Enable patching and nightly reviews, defaulting to Codex. |
| `sudo janitor install --no-agent` | Keep patching and remove the review service and timer. Your preferences remain on disk. |
| `agent = "none"` in `~/.janitor` | Pause agent calls without removing the timer. Restore the agent name to resume. |

## Automatic fixes

A scheduled review can request an immediate patch run for a confirmed vulnerability with a known fixed package version. Janitor checks the package against the installed inventory and compares versions using `dpkg`. If an installed version is too old, it starts the same patch service used by the six-hour timer. **This can install all updates allowed by the host policy.** The privileged step receives no package names, commands, or repository URLs from the agent.

Afterward, Janitor compares installed versions with the requested minimums. Look for `UPDATED` or `ACTION REQUIRED` after the original report. A version match does not verify that a running service or kernel has restarted. The agent can misidentify a fix. Check the cited advisories for important findings.

Incomplete reviews, unrecognized reports and requests for absent packages do not trigger patches. Janitor leaves changes outside unattended-upgrades policy, such as manual configuration edits or release upgrades, for you. The standalone `janitor review` command only previews findings. Starting `janitor-review.service` runs the full automatic workflow.

**Upgrading from 0.3 or earlier?** Run the new binary’s `install` command with your preferred time and agent path to refresh the systemd units. Replacing the binary alone leaves the old report-only service in place.

## Configure reviews

Janitor reads **`~/.janitor`** from the review account’s home directory before each review. Run `janitor config` as that user to validate the file and see the effective settings without sending inventory. No restart or reinstall is needed.

All fields are optional. Without a file, Janitor uses Codex, the CLI’s default model, and medium reasoning effort. To use Claude Code with Sonnet, save this TOML in `~/.janitor`:

```toml
agent = "claude"
model = "sonnet"
reasoning_effort = "medium"
```

| Key | Accepted values |
| --- | --- |
| `agent` | `"codex"`, `"claude"`, `"grok"`, `"antigravity"`, `"opencode"`, `"pi"`, or `"none"` |
| `model` | A model ID or alias supported by the selected CLI and account. Omit the line to use its default. |
| `reasoning_effort` | `"low"`, `"medium"`, `"high"`, `"xhigh"`, `"max"`, plus the agent-specific options below. Support depends on the model. |
| `pi_search_extension` | Optional absolute path to a trusted Pi extension that registers `web_search`. |

Change or remove the model when switching providers. Invalid configuration stops the review without falling back to another provider. Patching ignores this file. Keep credentials in the agent’s authentication store.

Scheduled reviews search `/usr/local/bin`, `/usr/bin`, `/bin`, and `~/.local/bin`. For a custom installation, pass the full path at install time, for example `sudo janitor install "$(command -v codex)"`. Janitor adds that directory to the service search path. Existing installations with a Codex path can switch agents via the config file.

### Supported agents

| Agent | Config value | Executable | Review behavior |
| --- | --- | --- | --- |
| [Codex](https://developers.openai.com/codex/cli/) | `codex` | `codex` | Read-only sandbox, shell tool disabled, live search enabled. Also accepts `ultra` effort. |
| [Claude Code](https://code.claude.com/docs/en/cli-reference) | `claude` | `claude` | Restricted mode with WebSearch only and external MCP servers disabled. |
| [Grok Build](https://github.com/xai-org/grok-build) | `grok` or `grok-build` | `grok` | Single-turn mode with the web search tool and no subagents. Also accepts `none` and `minimal`. |
| [Antigravity](https://antigravity.google/docs/cli/headless/) | `antigravity` or `agy` | `agy` | Plan mode with commands, file access and MCP calls denied. Only the final response goes to the journal. Also accepts `none`. |
| [OpenCode](https://opencode.ai/docs/websearch) | `opencode` | `opencode` | Uses a search-only agent. Configure a search provider before scheduling. Use `provider/model` for the model. Effort maps to the model variant and also accepts `minimal` and `none`. |
| [Pi](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/cli.md) | `pi` | `pi` | No built-in tools, auto-loaded extensions or MCP. Effort maps to thinking level and also accepts `off` and `minimal`. |

**Pi needs an extension for live search.** Without one, Janitor labels its report `INCOMPLETE` and Pi can still review the supplied inventory. To enable search, set `pi_search_extension` to an absolute file path in `~/.janitor`. Janitor explicitly loads that extension and selects its `web_search` tool. Extension code runs with your account’s privileges, so only use code you trust.

## Check the server

```sh
sudo janitor status
```

This shows the schedules and the last 40 journal entries for each job. To run the scheduled review immediately and read its full output, use the following commands. This sends the host inventory to the chosen provider and can incur usage charges.

```sh
sudo systemctl start janitor-review.service
sudo journalctl -u janitor-review.service --since today --no-pager
```

| Command | Effect |
| --- | --- |
| `janitor check` | Show upgradable packages from the local APT cache and whether `/run/reboot-required` exists. |
| `sudo janitor patch` | Refresh APT and **install eligible updates now**. |
| `janitor review` | Preview the review as a non-root user without installing fixes. |
| `sudo janitor install 01:30` | Change the daily review to 01:30 local time. Reinstalling without a time resets it to 03:00. |

The patch schedule is fixed at six-hour intervals. To upgrade Janitor itself, repeat the download and install step with your preferred review time.

## What the agent sees

Janitor sends the contents of `/etc/os-release`, running kernel version, CPU architecture, installed dpkg package names and versions, pending APT updates, and reboot marker status to the selected agent. Package names can reveal internal software. Review the [prompt](src/review.txt) before enabling this on a sensitive host.

The selected CLI may retain local session history. Scheduled reviews time out after 30 minutes. The prompt asks the agent to check the past three days of news, outstanding actively exploited vulnerabilities regardless of age, and distribution advisories, including fixes backported to older package versions.

Reports start with `CRITICAL`, `ACTION REQUIRED`, `NO CONFIRMED ISSUES`, or `INCOMPLETE` when the agent follows the requested format. Check the cited advisories before acting. The review can miss vulnerabilities and does not inventory container images, application dependencies, or services exposed to the network.

## Troubleshooting

- **Packages remain pending.** APT lists all available upgrades. Only those allowed by the host policy are eligible for automatic installation. Check `sudo journalctl -u janitor-patch.service` and the [unattended-upgrade logs](https://manpages.debian.org/trixie/unattended-upgrades/unattended-upgrade.8.en.html).
- **The review fails.** Check the selected CLI’s login, then run `janitor config` and `janitor review` as the installing user. The systemd service does not inherit your interactive shell environment. If the agent executable moved, rerun the installer with the new path.
- **A reboot is pending.** Arrange a maintenance window if needed. Janitor reports the marker and leaves automatic reboot decisions to the host's policy.

## Uninstall

Stop future runs and let any active jobs finish before removing the files. Check for running jobs with `systemctl list-units --state=running,activating 'janitor-*.service'`.

```sh
sudo systemctl disable --now janitor-patch.timer
if test -f /etc/systemd/system/janitor-review.timer; then
  sudo systemctl disable --now janitor-review.timer
fi
```

Once both services are idle, remove Janitor. This leaves the agent CLI, `~/.janitor`, unattended-upgrades, and their configuration in place.

```sh
sudo rm -f /etc/systemd/system/janitor-patch.service /etc/systemd/system/janitor-patch.timer
sudo rm -f /etc/systemd/system/janitor-review.service /etc/systemd/system/janitor-review.timer
sudo rm -f /usr/local/bin/janitor
sudo systemctl daemon-reload
```

## Build from source

With a current stable Rust toolchain, run `cargo build --release --locked`. The binary is at `target/release/janitor`. Run `cargo test --locked` to execute the tests.

[MIT license](LICENSE)
