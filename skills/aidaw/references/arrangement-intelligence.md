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

## 实际 MIDI 回读复查（第一刀）
- 完成写入后调用 `review_arrangement_project`，传原版 `plan` 与 `bindings: [{plan_track:"piano",track:实际DAW轨道ID,instrument:"Piano"}]`。每个计划轨道唯一绑定，默认 `external:false`。
- native_status 只表示冻结快照与计划的固定拍号/速度、音域、时间边界、活跃段落、轨道绑定；不是完整和声/音乐性 PASS。仍须调用原生 analyze_harmony、analyze_track_overlap、get_track_note_stats（以及必要时 audio analysis）。修正具体片段后重新复查；最多三轮自动修正，之后报告剩余问题，不自动删除用户数据。
- 可选 music.build：独立单用户暂存实例，固定上游 commit 见 source-lock。管理员自行配置 `AIDAW_MUSIC_BUILD_SCRATCH_PORT` 并启动服务；只接 127.0.0.1，默认关闭，不自动安装。明确告知用户会清空此**独立暂存**乐谱，获得当前确认后才传 `external:true,confirm_scratch:true`。禁止指向含作品的实例。跨进程不能保证独占，禁止其它客户端同时使用。
- 外部检查从实际 MIDI 记谱音符转换，使用固定 1/16 网格及受支持时值，重叠音拆独立 voice；拒绝不精确转换、变拍、未映射或鼓轨（此版本整个外部检查标为 not_verified）。不验证 CC/音高表达、实际音符偏移或渲染音色。规则报告为文本，严格识别；findings 含建议/警告，不等于硬错误。not_verified 不可当 PASS。
- 乐理工具：score.set_metadata / voice.create / rules.check / rules.check_range；score.clear 仅用于已确认暂存服务，开始及结束清理。连接失败/超时/清理失败时报告未验证，必要时重启专用实例。不要把这些检查描述为完整对位或音乐性保证。

## /arrange 管理模式（内置 Chat）
在聊天输入开头显式使用 `/arrange 需求`。普通聊天继续原流程，不自动强制规划。
本模式原生直接工具白名单；有效 plan 前不执行写入；首个编辑/复查后锁定 plan；复查必须提交相同 JSON 计划与实际轨道 ID。初次复查及最多三次修改后复查；96 次模型请求、256 次工具调用上限。无编辑不得反复复查，成功后不再写入。模型文字不决定通过状态，程序追加验收摘要。独立 scratch music.build 在本模式禁用，需另行确认后使用普通工具。外部 MCP / CLI 与 UI 编辑不受此轮 gate 限制。它不是全局事务、权限隔离、完整和声验收或自动回滚。
先读 `aidaw_help("arrangement-practice")` 获取适用的专业编曲提示。
