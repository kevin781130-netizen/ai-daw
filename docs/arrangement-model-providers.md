# Arrangement model providers (second knife)
One native AI DAW agent loop and one chosen provider per turn. No fallback, no automatic model switching, no nested DAW/MCP execution by CLI bridge. LM Studio and Ollama retain original native OpenAI-compatible endpoints (127.0.0.1:1234/v1 and :11434/v1). Tool-call support depends on loaded model.

## CLI opt-in
Requires Python 3.10+ and a separately installed, authenticated, compatible vendor CLI. Use vendor sign-in; the bridge does not collect vendor session credentials. Native Windows .exe required (npm .cmd wrappers not accepted). Run from repository root, replacing executable with actual trusted path:
```text
python tools/provider_bridge/provider_bridge.py --provider codex --executable codex --acknowledge-cli-cloud
python tools/provider_bridge/provider_bridge.py --provider claude --executable claude --acknowledge-cli-cloud
```
Separate processes/ports 18761 and 18762; only start the provider you need. Optional --model selects the vendor model at launch. Copy displayed loopback base URL and local bearer token into Settings > Text generation, select Codex CLI or Claude Code CLI preset, enable only desired provider. Model alias codex-cli or claude-code-cli is not a vendor model ID. /models verifies bridge connectivity, not vendor authentication or real inference. Try ordinary chat, then /arrange. Stop bridge with Ctrl+C. No installer, login automation or CLI process automatically launched by DAW.

CLI returns a structured proposal, translated to existing SSE tool_calls; native runtime executes tools and sends results back. CLI output is buffered per request, not token streaming. No shell interpolation, no user-controlled executable/flags, local bearer token, loopback-only, no CORS, single request per bridge, 120s child timeout, no retries. UI cancel drops host response, but a CLI request may continue until timeout; OS process-tree cancellation is not guaranteed. CLI may use cloud quota even on loopback. Read-only Codex sandbox, disabled shell/MCP config, temporary workdir and Claude tool restrictions reduce exposure, but are not an OS security boundary; only use trusted installed CLI/config on a trusted machine; do not send sensitive project data without permission. Managed organization settings and CLI versions may differ; reject malformed responses, do not bypass safety settings if flags fail. No guaranteed support for Intel Monterey CLI binaries.

Tests: `python -m unittest discover -s tools/provider_bridge -p "test_*.py"`. Mock HTTP and SSE only; real CLI authentication, versions, structured-output flags, Windows/macOS execution and native DAW roundtrip require UAT. This branch is stacked on arrangement-intelligence; do not merge before its compilation and UAT.
