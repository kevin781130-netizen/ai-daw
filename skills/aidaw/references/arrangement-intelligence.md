# 自主 MIDI 编曲 / Arrangement Intelligence v1
适用：明确要求文字模型写可编辑 MIDI、多轨编曲或为现有旋律配器。简单问答或单轨局部修改不走全流程。
不调用 compose_song / separate_stems 代替 MIDI 创作。无音频模型或额外插件仍可运行。

## 决策角色（同一个当前模型可依次承担；不是已实现的并行子 Agent）
1. Producer：读 get_project_overview 与用户 brief，锁定原旋律、节拍、既有轨道、参考约束、目标交付。
2. Composer/Harmony：设计动机、发展、和弦、声部连接；保护原旋律。按需读 theory。
3. Rhythm：设计重音、groove、鼓与 bass 关系。按需读 rhythm。
4. Orchestrator：为每段确定乐器分工、音区、进退、反旋律、力度和奏法；按需读 genres、expression。
5. Critic：以小节/轨道定位问题，提出可操作修改；区分结构错误、风格建议、主观听感。不要强行套用曲式或曲风规则。

## 计划门禁（先验证再写；当前为 Agent 行为约定，不拦截其它直接编辑工具）
调用 validate_arrangement_plan，参数示例：
```json
{"version":1,"intent":"华语抒情，副歌弦乐反旋律","key":"C major","bpm":72,"meter_num":4,"meter_den":4,"motif":"上行三度后下行二度","sections":[{"id":"verse","start_bar":1,"bars":2,"energy":3,"development":"state","chords":["C","Am"]},{"id":"chorus","start_bar":3,"bars":2,"energy":8,"development":"vary","chords":["F","G"]}],"tracks":[{"id":"piano","instrument":"piano","role":"harmony","low":48,"high":84,"active_sections":["verse","chorus"]},{"id":"strings","instrument":"violin","role":"countermelody","low":55,"high":96,"active_sections":["chorus"]}]}
```
valid=false 时修正 errors 后再次验证。warnings 不强制改变艺术选择。
v1 使用固定拍号、从第1小节开始；和弦仅检查条数/非空，不检查符号语法或对位。
原始 ARR-SPEC 模板仅供知识与规划参考，与本工具简化 JSON 合约不等价。

## 落地与交付
在写入前获取项目与插件能力，使用原生工具（按 aidaw_help 实际参数）：
set_tempo/set_time_signature（仅用户允许时）→ set_project_harmony/set_project_sections（整体替换，先保留未授权修改的数据）→ add_track/find_instrument/set_track_instrument → add_clip/add_notes。
用实际返回的稳定 ID，按段分批写入；只修改获准范围。不安装插件、不下载权重。
用 get_clip_notes、get_track_note_stats、analyze_harmony、analyze_track_overlap 核对实际工程，
修复真实错误后重新检查；无权限或工具失败时明确报告，不声称通过。
音频分析可用 analyze_project；客观电平不是主观音乐性。纯文字模型不得声称已经听过 WAV。
未跑盲听、未接真实音源或未完成渲染时标为未验证。保留原生撤销机制；不要无限循环。
