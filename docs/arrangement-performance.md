# Arrangement performance — third knife
Stacked on 17f319c9bf0de930eaa5a93430464a3715e1742d. Reuse the existing native VST3 Kontakt host, ArtiCluster map library (MIT), note tags, MIDI scheduling and undo pipeline. No replacement of host or IPC schema.

Native MCP tools: `plan_string_performance` and `review_string_performance`. See `skills/aidaw/references/arrangement-performance.md`. Plan is read-only; apply with existing update_notes/set_note_tag/set_automation. Verification covers proposed MIDI fields, not plugin sound. Existing /arrange gate allows map import and read-only performance tools; no new automatic engine loop. Native plan supports independent monophonic phrases, not chords/polyphonic string patches; fixed tempo only; velocity humanization only; CC automation is opt-in and refuses existing lanes/other clips/raw MIDI/MPE. Imported maps can still differ from actual loaded patch; human patch confirmation remains necessary.

## Optional separate AgentDAW catalog adapter
Upstream: https://github.com/Eqarx/AgentDAW/tree/e26934e6bd7b7fc112049324202633f47bb94394 (GPL-3.0). Audited studio.py library CLI and instrument.py Kontakt worker. No GPL code, DLL, patches or samples copied. Operator supplies a separate trusted pinned Windows x64 checkout and its working Python environment. No automatic downloading, execution, patch loading or rendering.

```powershell
python tools/arrangement_performance/kontakt_catalog.py --checkout "E:\\AgentDAW" --query "Violin" --acknowledge-trusted-checkout
```

The script checks clean pinned checkout and only invokes the upstream library query. It returns catalog JSON to the operator, not an installed DAW patch. Local paths may be sensitive; do not send to external providers without authorization. Actual NKI/NKM loading, native VSTpreset transfer and external render/import are not implemented; use Kontakt GUI and native sound-memory workflow to capture authorized patch state. External render remains an independent future adapter subject to license review.

Tests: `cargo test -p ai-daw-daemon --lib --no-default-features arrangement_performance`; `python -m unittest discover -s tools/arrangement_performance -p "test_*.py"`. Tests added, not executed here. Native plugin/render UAT and all earlier gates pending.
