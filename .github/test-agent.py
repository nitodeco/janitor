#!/usr/bin/env python3
import json
import os
from pathlib import Path
import sys

binary = Path(sys.argv[0]).name
arguments = sys.argv[1:]
prompt = sys.stdin.read()
assert os.getuid() != 0
assert not any("apt=" in argument for argument in arguments)


def option(flag):
    return arguments[arguments.index(flag) + 1]


if binary == "codex":
    assert arguments[:2] == ["--search", "exec"]
    assert option("--sandbox") == "read-only"
    assert option("--disable") == "shell_tool"
else:
    assert option("--model") == "test-model"

if binary == "claude":
    assert "--restricted" in arguments
    assert option("--tools") == "WebSearch"
elif binary == "grok":
    assert option("--tools") == "web_search"
    assert "--single" in arguments
elif binary == "agy":
    assert option("--mode") == "plan"
    assert "command(*)" in json.loads(option("--settings"))["permissions"]["deny"]
    prompt = json.loads(prompt)["message"]["content"]
elif binary == "opencode":
    assert "--pure" in arguments
    settings = json.loads(os.environ["OPENCODE_CONFIG_CONTENT"])
    assert settings["agent"][option("--agent")]["permission"] == {
        "*": "deny",
        "websearch": "allow",
    }
elif binary == "pi":
    assert {"--no-tools", "--no-extensions", "--no-mcp"} <= set(arguments)

assert "\napt=" in prompt
assert "last three days" in prompt
report = f"{binary}-complete"
if binary == "codex":
    report = f"ACTION REQUIRED\n{report}\nJANITOR_FIX apt=2\nJANITOR_FIX dpkg=3"
if binary == "agy":
    print(json.dumps({"event": "init"}))
    print(json.dumps({"event": "result", "result": {"status": "SUCCESS", "response": report}}))
else:
    print(report)
