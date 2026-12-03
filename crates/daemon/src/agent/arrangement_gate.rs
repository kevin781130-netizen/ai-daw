//! Opt-in, turn-local policy for the existing built-in chat runtime.
//! This is not a global project lock or an authorization boundary for other clients.
use serde_json::Value;

const MAX_MODEL_STEPS: usize = 96;
const MAX_TOOL_CALLS: usize = 256;
const MAX_REVIEWS: usize = 4; // initial + at most three repair/review cycles

#[derive(Default)]
pub(super) struct Gate {
    enabled: bool,
    plan: Option<Value>,
    edits: usize,
    reviews: usize,
    calls: usize,
    steps: usize,
    dirty: bool,
    passed: bool,
    limit: bool,
}
impl Gate {
    pub(super) fn from_user(text: &str) -> Self {
        let enabled = text.trim_start().split_whitespace().next() == Some("/arrange");
        Self {enabled, ..Self::default()}
    }
    pub(super) fn enabled(&self) -> bool { self.enabled }
    fn is_read(name: &str) -> bool {
        matches!(name,
            "aidaw_help" | "get_capabilities" | "get_project_overview" |
            "get_clip_notes" | "get_transport" | "list_plugins" | "find_instrument" |
            "describe_plugin" | "list_factory_presets" | "list_synth_presets" |
            "get_track_note_stats" | "analyze_harmony" | "analyze_track_overlap" |
            "get_midi_events" | "get_midi_capabilities" | "list_articulation_maps" |
            "what_changed" | "analyze_project" | "preview_track_mix" |
            "plan_string_performance" | "review_string_performance" |
            "capture_arrangement_quality" | "compare_arrangement_quality")
    }
    fn is_edit(name: &str) -> bool {
        matches!(name,
            "set_tempo" | "set_time_signature" | "add_track" | "rename_track" |
            "set_track_meta" | "set_track_instrument" | "load_factory_preset" |
            "set_param" | "set_params" | "add_clip" | "add_note" | "add_notes" |
            "update_notes" | "remove_notes" | "set_note_tag" | "set_note_tags" |
            "set_note_velocity" | "transpose_notes" | "quantize_notes" |
            "strum_notes" | "apply_swing" | "humanize_notes" | "fit_notes_to_range" |
            "set_project_harmony" | "set_project_sections" | "add_midi_events" |
            "set_articulations" | "set_automation" | "import_articulation_map")
    }
    pub(super) fn allowed(name: &str) -> bool {
        Self::is_read(name) || Self::is_edit(name) ||
            matches!(name, "validate_arrangement_plan" | "review_arrangement_project")
    }
    pub(super) fn next_model_step(&mut self) -> bool {
        if !self.enabled { return true; }
        if self.steps >= MAX_MODEL_STEPS || self.calls >= MAX_TOOL_CALLS {
            self.limit=true; return false;
        }
        self.steps+=1;
        true
    }
    pub(super) fn before(&mut self,name:&str,args:&Value)->Result<(),String>{
        if !self.enabled {return Ok(());}
        if self.calls>=MAX_TOOL_CALLS {self.limit=true;return Err("arrangement tool budget exhausted".into());}
        self.calls+=1;
        if !Self::allowed(name) {return Err("tool unavailable in managed arrangement; use native direct tools only".into());}
        if !args.is_object() {return Err("managed tool arguments must be a JSON object".into());}
        if name=="load_factory_preset" && (args.get("master").and_then(Value::as_bool)==Some(true)
            || args.get("effect_index").is_some_and(|v|!v.is_null()) || args.get("track").and_then(Value::as_u64).is_none()) {
            return Err("managed preset loading is limited to a track instrument".into());
        }
        if name=="validate_arrangement_plan" {
            if self.edits>0 || self.reviews>0 {return Err("plan locked after first edit/review; start a new /arrange turn to replan".into());}
            self.plan=None;
        } else if name=="review_arrangement_project" {
            let plan=self.plan.as_ref().ok_or("validate the arrangement plan before review")?;
            if args.get("plan")!=Some(plan) {return Err("review must use the identical validated plan".into());}
            if args.get("external").and_then(Value::as_bool)==Some(true) ||
                args.get("confirm_scratch").and_then(Value::as_bool)==Some(true) {
                return Err("external scratch review disabled in managed mode; separately authorize and run it outside this turn".into());
            }
            if self.passed || self.reviews>=MAX_REVIEWS {return Err("review closed; no additional automatic repair".into());}
            if self.reviews>0 && !self.dirty {return Err("no edit since previous review".into());}
            self.reviews+=1;
            self.dirty=false;
            self.passed=false;
        } else if Self::is_edit(name) {
            if self.plan.is_none() {return Err("valid arrangement plan required before editing".into());}
            if self.passed || self.reviews>=MAX_REVIEWS {return Err("arrangement review closed; start a new turn for further edits".into());}
            // Even a failed tool might have performed a partial write. Never preserve a pass across it.
            self.edits+=1;
            self.dirty=true;
            self.passed=false;
        }
        Ok(())
    }
    pub(super) fn after(&mut self,name:&str,args:&Value,ok:bool,output:&str){
        if !self.enabled || !ok {return;}
        let result=match serde_json::from_str::<Value>(output){Ok(v)=>v,Err(_)=>return};
        if name=="validate_arrangement_plan" {
            if result.get("valid").and_then(Value::as_bool)==Some(true) &&
                result.get("errors").and_then(Value::as_array).map_or(false,|a|a.is_empty()) {
                self.plan=Some(args.clone());
            }
        } else if name=="review_arrangement_project" {
            self.passed=result.get("native_status").and_then(Value::as_str)==Some("pass") &&
                result.get("errors").and_then(Value::as_array).map_or(false,|a|a.is_empty()) &&
                result.get("notes_checked").and_then(Value::as_u64).map_or(false,|n|n>0) &&
                result.get("external_status").and_then(Value::as_str)==Some("not_requested");
        }
    }
    pub(super) fn instructions(&self)->String{
        format!("当前轮为 /arrange 管理模式。优先 aidaw_help(arrangement-intelligence) 与 arrangement-practice；不用整曲音频生成。先读当前工程，给出可编辑多轨 MIDI 计划，直接调用 validate_arrangement_plan，valid 后才写。保留用户未授权修改的轨道和原旋律；只用直接原生工具，不用 aidaw_call。完成后以同一 plan 和实际 track ID 调 review_arrangement_project（external=false）。用原生和声/音域/重叠分析并按实际小节修正，最多初次复查加三次修正复查；一旦复查通过即停止写入。不得声称音频听感、完整对位或外部 MCP 已验收。普通问答不用此模式。当前：plan_valid={}, edits={}, reviews={}/{MAX_REVIEWS}, native_pass={}, tool_calls={}/{MAX_TOOL_CALLS}.",self.plan.is_some(),self.edits,self.reviews,self.passed,self.calls)
    }
    pub(super) fn summary(&self,cancelled:bool)->String{
        let state=if cancelled {"CANCELLED"} else if self.passed {"NATIVE_SNAPSHOT_PASS"} else if self.limit {"BUDGET_EXHAUSTED"} else if self.reviews>=MAX_REVIEWS {"REPAIR_LIMIT_REACHED"} else {"NOT_VERIFIED"};
        format!("**Arrangement Runtime — {state}**\n\nPlan validated: {}; edit attempts: {}; review attempts: {}/{}; model steps: {}; tool calls: {}.\nScope: native selected MIDI snapshot only. External music.build, rendered audio, musical quality and other clients' edits are not verified. No automatic rollback; existing undo history remains available.",self.plan.is_some(),self.edits,self.reviews,MAX_REVIEWS,self.steps,self.calls)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn validated()->Gate{
        let mut g=Gate::from_user("/arrange pop");
        let p=json!({"version":1});
        g.before("validate_arrangement_plan",&p).unwrap();
        g.after("validate_arrangement_plan",&p,true,r#"{"valid":true,"errors":[]}"#);
        g
    }
    fn review(g:&mut Gate,pass:bool){
        let a=json!({"plan":{"version":1},"bindings":[]});
        g.before("review_arrangement_project",&a).unwrap();
        let report=json!({"native_status":if pass {"pass"} else {"findings"},"errors":if pass {vec![]} else {vec!["wrong note"]},"notes_checked":1,"external_status":"not_requested"});
        g.after("review_arrangement_project",&a,true,&report.to_string());
    }
    #[test] fn rejects_malformed_args_and_master_preset(){
        let mut g=validated();
        assert!(g.before("add_notes",&Value::Null).is_err());
        assert!(g.before("load_factory_preset",&json!({"master":true,"effect_index":0})).is_err());
        assert!(g.before("load_factory_preset",&json!({"track":1,"effect_index":0})).is_err());
        assert!(g.before("load_factory_preset",&json!({"track":1,"index":0})).is_ok());
    }
    #[test] fn ordinary_chat_not_gated(){
        let mut g=Gate::from_user("what is /arrange?");
        assert!(!g.enabled());
        assert!(g.before("compose_song",&json!({})).is_ok());
        assert!(!Gate::from_user("/arrangement").enabled());
    }
    #[test] fn invalid_plan_blocks_edits(){
        let mut g=Gate::from_user("/arrange pop");
        let p=json!({});
        assert!(g.before("add_notes",&p).is_err());
        g.before("validate_arrangement_plan",&p).unwrap();
        g.after("validate_arrangement_plan",&p,true,r#"{"valid":false,"errors":["bad"]}"#);
        assert!(g.before("add_notes",&p).is_err());
    }
    #[test] fn blocks_gateway_external_and_unknown(){
        let mut g=validated();
        for name in ["aidaw_call","new_project","remove_track","install_plugin","compose_song","extension.any"] {
            assert!(g.before(name,&json!({})).is_err());
        }
        assert!(g.before("review_arrangement_project",&json!({"plan":{"version":1},"external":true})).is_err());
        assert!(g.before("review_arrangement_project",&json!({"plan":{"version":2}})).is_err());
    }
    #[test] fn passed_review_stops_writes_and_replanning(){
        let mut g=validated();
        g.before("add_notes",&json!({})).unwrap();
        assert!(g.before("validate_arrangement_plan",&json!({})).is_err());
        review(&mut g,true);
        assert!(g.before("update_notes",&json!({})).is_err());
        assert!(g.summary(false).contains("NATIVE_SNAPSHOT_PASS"));
        assert!(g.summary(true).contains("CANCELLED"));
    }
    #[test] fn repair_budget_is_enforced(){
        let mut g=validated();
        review(&mut g,false);
        assert!(g.before("review_arrangement_project",&json!({"plan":{"version":1}})).is_err());
        for _ in 0..3 {
            g.before("update_notes",&json!({})).unwrap();
            review(&mut g,false);
        }
        assert!(g.before("update_notes",&json!({})).is_err());
        assert!(g.summary(false).contains("REPAIR_LIMIT_REACHED"));
    }
    #[test] fn budgets_stop_managed_turn(){
        let mut g=validated();
        for _ in 0..MAX_MODEL_STEPS {assert!(g.next_model_step());}
        assert!(!g.next_model_step());
        assert!(g.summary(false).contains("BUDGET_EXHAUSTED"));
    }
    #[test] fn malformed_or_empty_review_never_passes(){
        let mut g=validated();
        let a=json!({"plan":{"version":1}});
        g.before("review_arrangement_project",&a).unwrap();
        g.after("review_arrangement_project",&a,true,r#"{"native_status":"pass","errors":[],"notes_checked":0,"external_status":"not_requested"}"#);
        assert!(!g.passed);
    }
}
