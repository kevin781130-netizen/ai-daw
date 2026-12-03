# Arrangement intelligence: source lock and integration scope
Base: 9f41ed9b3cb96ab9c9164823e4efb9148879f0bf. No provider, DAW engine, plugin host or UI replacement.
- YouAndOrchestra 2bdbc84b9ddc20ffe8324e8cf04c9d4fd6864ce8 (MIT): verbatim .claude/agents/_protocol.md and LICENSE. Role concepts adapted in native skill; no upstream Python conductor or Claude-specific runtime copied.
- music-composition-skills e283141babb8806f2798d5fd2d9e833e75c1bd26 (MIT for original work only): verbatim ARR-SPEC.template.yaml, LICENSE, NOTICE. NOTICE explicitly covers the template but excludes third-party quotes/translations. No book excerpts, case corpus, audio, references or model weights bundled.
- music.build 5a783210c0e93684cb0907464ff0b97553320296 (Apache-2.0): external adapter implemented (see below), upstream code not copied. Java 25; single shared CompositionContext. Run only in a dedicated local single-user process. Upstream documents `./mvnw exec:java -pl music-server` and localhost:3000/mcp. Do not install Java or execute external services automatically. Native AI DAW harmonic/range tools remain authoritative.
- K.G.Studio, AgentDAW, OpenBand: not imported in this commit.
## Verification
Run `cargo test -p ai-daw-daemon --lib --no-default-features arrangement_`; verify native tool list and aidaw_call, then an actual multi-track MIDI arrangement on Windows. This commit contains Rust unit tests but has not been compiled or run in a target environment.
## Boundaries
Structural preflight is read-only; no enforcement at DAW mutation boundary, no independent subagent executor or automatic project rollback; optional external MCP client is described below. Role-based workflow is prompt-guided. Preserve existing short-path operations. Third-party notices must accompany distributions containing the imported files.

## Native bridge extension
Pinned music.build: 5a783210c0e93684cb0907464ff0b97553320296. Verified sources: MusicMcpTools.java, MusicToolDef.java, RulesTools.java, MusicMcpServer.java. No upstream code copied. Native adapter uses existing reqwest and tokio with loopback-only dedicated scratch port, explicit opt-in/clear permission and no network proxy or redirects. Upstream state is shared across clients, not a sandbox; the operator must dedicate the instance. Upstream is not shipped or installed. Server identity/version is checked, but not a cryptographic source-commit attestation.
`review_arrangement_project` reads an actual frozen DAW snapshot; external review supports a subset of fixed-meter notation, not full expressive MIDI or cross-voice counterpoint. Scratch failure never modifies DAW. Native findings, external findings and unverified states are distinct.
Test commands: `cargo test -p ai-daw-daemon --lib --no-default-features arrangement_` and `cargo test -p ai-daw-daemon --lib --no-default-features`. Java25 live integration and Windows end-to-end remain required. Tests added, not executed in this environment.

## Managed arrangement turn
Native chat opt-in command /arrange, no default routing change. Turn-local plan lock, native-only dispatcher, allowlist, four total reviews, 96 model steps/256 tool calls; machine status is limited to the selected frozen native MIDI snapshot. No independent subagent executor, no automatic rollback, no cross-client project lock. External scratch disabled in this mode (use separate explicit authorization). Added original professional practice skill; no additional copyrighted book excerpts or model weights copied. Unit tests added; compile and actual provider tests pending.
