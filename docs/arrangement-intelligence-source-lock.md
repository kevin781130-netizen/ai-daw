# Arrangement intelligence: source lock and integration scope
Base: 9f41ed9b3cb96ab9c9164823e4efb9148879f0bf. No provider, DAW engine, plugin host or UI replacement.
- YouAndOrchestra 2bdbc84b9ddc20ffe8324e8cf04c9d4fd6864ce8 (MIT): verbatim .claude/agents/_protocol.md and LICENSE. Role concepts adapted in native skill; no upstream Python conductor or Claude-specific runtime copied.
- music-composition-skills e283141babb8806f2798d5fd2d9e833e75c1bd26 (MIT for original work only): verbatim ARR-SPEC.template.yaml, LICENSE, NOTICE. NOTICE explicitly covers the template but excludes third-party quotes/translations. No book excerpts, case corpus, audio, references or model weights bundled.
- music.build 5a783210c0e93684cb0907464ff0b97553320296 (Apache-2.0): external candidate, NOT copied or connected yet. Java 25; single shared CompositionContext. Run only in a dedicated local single-user process if enabled later. Upstream documents `./mvnw exec:java -pl music-server` and localhost:3000/mcp. Do not install Java or execute external services automatically. Native AI DAW harmonic/range tools remain authoritative.
- K.G.Studio, AgentDAW, OpenBand: not imported in this commit.
## Verification
Run `cargo test -p <daemon-package-name> arrangement_intelligence` after inspecting crates/daemon/Cargo.toml for the actual package name; verify native tool list and aidaw_call, then an actual multi-track MIDI arrangement on Windows. This commit contains Rust unit tests but has not been compiled or run in a target environment.
## Boundaries
Structural preflight is read-only; no enforcement at DAW mutation boundary, no independent subagent executor, no automatic project rollback, no external MCP client. Role-based workflow is prompt-guided. Preserve existing short-path operations. Third-party notices must accompany distributions containing the imported files.
