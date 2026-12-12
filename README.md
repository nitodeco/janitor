# Janitor

Janitor keeps a Debian or Ubuntu server patched and asks Codex or Claude Code to review security advisories against the software installed on that machine. Install it once per host. Each server runs independently, with no central controller, SSH inventory, or continuously running Janitor process.

| Local time | Job | What happens |
| --- | --- | --- |
| 00:00, 06:00, 12:00, 18:00 | Patch | Refresh APT, run `unattended-upgrade` as root, then list pending updates and the reboot marker. |
| 03:00 by default | Review | Run the selected agent as the installing user with live web search and write a report to the systemd journal. |

**Patching is automatic. Follow-up is manual.** Janitor sends no alerts, even for critical findings. The review agent cannot apply fixes. If the review fails, the patch job still runs.

## Install

Use a Debian or Ubuntu host with systemd, a 64-bit ARM or x86 Linux installation, and a non-root account with sudo access. A Raspberry Pi running 64-bit Ubuntu uses the ARM64 build.

Install [Codex CLI](https://developers.openai.com/codex/cli/) (default) or [Claude Code](https://code.claude.com/docs/en/cli-reference) on the server. Sign in as the non-root user who will run reviews. Check authentication with `codex login status` or `claude auth status`. For Claude Code, [select the agent](#configure-reviews) before the first review.

```sh
sudo apt-get update
sudo apt-get install -y unattended-upgrades curl ca-certificates
```

Janitor uses the host's [unattended-upgrades policy](https://ubuntu.com/server/docs/how-to/software/automatic-updates/). Check the allowed repositories, exclusions, and reboot settings under `/etc/apt/apt.conf.d/`. To preview eligible upgrades before enabling the timers, run `sudo unattended-upgrade --dry-run --verbose`.

Download the [latest release](https://github.com/nitodeco/janitor/releases/latest) and enable both timers from the same account.

```sh
(
  set -eu
  workdir=$(mktemp -d)
  trap 'rm -rf "$workdir"' EXIT
  archive="janitor-$(uname -m)-unknown-linux-musl.tar.gz"
  curl -fsSL "https://github.com/nitodeco/janitor/releases/latest/download/$archive" -o "$workdir/janitor.tar.gz"
  tar -xzf "$workdir/janitor.tar.gz" -C "$workdir" janitor
  sudo "$workdir/janitor" install
)
```

The installer copies Janitor to `/usr/local/bin/janitor` and writes two services and two persistent timers under `/etc/systemd/system/`. It prints the next scheduled runs. A missed run can start when the server comes back online. Existing APT timers stay in place.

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
| `agent` | `"codex"` or `"claude"` |
| `model` | A model ID or alias supported by the selected CLI and account. Omit the line to use its default. |
| `reasoning_effort` | `"low"`, `"medium"`, `"high"`, `"xhigh"`, `"max"`, or Codex-only `"ultra"`. Support depends on the model. |

Change or remove the model when switching providers. Invalid configuration stops the review without falling back to another provider. Patching ignores this file. Keep credentials in the agent’s authentication store.

Scheduled reviews search `/usr/local/bin`, `/usr/bin`, `/bin`, and `~/.local/bin`. For a custom installation, pass the full path at install time, for example `sudo janitor install "$(command -v codex)"`. Janitor adds that directory to the service search path. Existing installations with a Codex path can still switch to Claude Code via the config file.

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
| `janitor review` | Run a one-off review in your terminal as a non-root user. |
| `sudo janitor install 01:30` | Change the daily review to 01:30 local time. Reinstalling without a time resets it to 03:00. |

The patch schedule is fixed at six-hour intervals. To upgrade Janitor itself, repeat the download and install step with your preferred review time.

## What the agent sees

Janitor sends the contents of `/etc/os-release`, running kernel version, CPU architecture, installed dpkg package names and versions, pending APT updates, and reboot marker status to the selected agent. Package names can reveal internal software. Review the [prompt](src/review.txt) before enabling this on a sensitive host.

Codex runs with a read-only sandbox, shell tool disabled, and user config ignored. Claude Code runs in restricted mode with only WebSearch enabled and no external MCP servers. Scheduled reviews time out after 30 minutes. The prompt asks the agent to check the past seven days of news, actively exploited vulnerabilities, and distribution advisories, including fixes backported to older package versions.

Reports start with `CRITICAL`, `ACTION REQUIRED`, `NO CONFIRMED ISSUES`, or `INCOMPLETE` when the agent follows the requested format. Check the cited advisories before acting. The review can miss vulnerabilities and does not inventory container images, application dependencies, or services exposed to the network.

## Troubleshooting

- **Packages remain pending.** APT lists all available upgrades. Only those allowed by the host policy are eligible for automatic installation. Check `sudo journalctl -u janitor-patch.service` and the [unattended-upgrade logs](https://manpages.debian.org/trixie/unattended-upgrades/unattended-upgrade.8.en.html).
- **The review fails.** Check the selected CLI’s login, then run `janitor config` and `janitor review` as the installing user. The systemd service does not inherit your interactive shell environment. If the agent executable moved, rerun the installer with the new path.
- **A reboot is pending.** Arrange a maintenance window if needed. Janitor reports the marker and leaves automatic reboot decisions to the host's policy.

## Uninstall

Stop future runs and let any active jobs finish before removing the files. Check for running jobs with `systemctl list-units --state=running,activating 'janitor-*.service'`.

```sh
sudo systemctl disable --now janitor-patch.timer janitor-review.timer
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
