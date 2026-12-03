# 专业演奏计划 / arrangement-performance
目标：原生 AI DAW 中可编辑的独立演奏声部，不用生成音频代替 MIDI。当前是确定性单声部计划 + 回读工具，不是采样音源或音频引擎。

1. 先 list_plugins/find_instrument、describe_plugin、get_midi_capabilities，确认实际插件。Kontakt 通过原生 VST3 宿主加载；音色 patch 需在插件界面确认，不猜 NKI 文件或厂商映射。
2. list_articulation_maps 按厂商/产品/patch 查；经用户允许导入正确 map。已有映射优先，不覆盖未经批准的现有映射。用 get_midi_events 确认实际奏法名。CC1/CC11 是否分别负责动态与表情，以具体 patch 手册或用户确认为准。
3. 对独立 Violin I/II、Viola、Cello 单声部片段调用 plan_string_performance：
```json
{"track":1,"clip":2,"plugin_id":"实际插件ID","start_velocity":55,"peak_velocity":90,"end_velocity":48,"peak_position":0.62,"humanize_velocity":2,"legato_ms":20,"articulation":"实际映射中的连奏名称","cc1":[40,90,35],"cc11":[65,100,60],"confirmed_cc_mapping":true}
```
若未确认 CC 或奏法，省略相应字段，legato_ms=0。每个片段最多 512 音符；固定速度；不支持多声部、已有重叠、变速图。该工具不写工程；会保留音高、记谱起点、原 offset、原 ornament。只给相邻、无休止、不同音高、同通道的音符建议有限重叠。力度变化可复现，不随机移动记谱位置。
4. 核对 proposal.expected，用原生 update_notes 批量写入 id/duration/velocity（不要改 pitch/start/offset）；set_note_tag 逐项保留原 ornament；set_automation 逐条写预览的完整新 CC lane。已有自动化/其他片段/通用 MIDI/MPE 时不自动生成 CC，避免覆盖。每个原生写操作可撤销，非全局原子事务；应用前重读工程，用户同时编辑时重新规划。
5. 调 review_string_performance({expected:完整原始 proposal.expected})，检查实际 MIDI 回读。失败仅修复差异；先演奏复查再做最终 review_arrangement_project，因为管理模式最终通过后锁写。实际音源响应、CC 曲线听感、连奏/音色必须试听，不得将 midi_readback_pass 说成音频验收。
6. AgentDAW 可选独立音色查询脚本见 docs/arrangement-performance.md；不把 GPL 引擎/Windows DLL 复制入主产品，不自动执行或安装。音色查询结果不能证明 AI DAW 的 patch 已载入。
