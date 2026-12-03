//! Review a frozen DAW project snapshot. The optional music.build service is a
//! disposable external score, never an authoritative DAW project.
use super::arrangement_intelligence::{self, ArrangementPlan};
use ai_daw_engine::model::Project;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use schemars::JsonSchema;
use std::{collections::HashSet, sync::Mutex, time::Duration};
use reqwest::header::{HeaderValue, ACCEPT, CONTENT_TYPE};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReviewArgs {
    plan: ArrangementPlan,
    bindings: Vec<Binding>,
    #[serde(default)]
    pub(crate) external: bool,
    /// Explicit user permission to clear the configured dedicated scratch service.
    #[serde(default)]
    pub(crate) confirm_scratch: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Binding {
    plan_track: String,
    track: u64,
    /// Exact music.build written-range instrument name. None = native check only.
    instrument: Option<String>,
}
#[derive(Debug, Serialize)]
pub(crate) struct Review {
    native_status: &'static str,
    errors: Vec<String>,
    warnings: Vec<String>,
    notes_checked: usize,
    external_status: &'static str,
    external_reports: Vec<String>,
    external_detail: String,
    scope: &'static str,
}
#[derive(Clone, Debug)]
struct Event { start: f64, duration: f64, pitch: u8 }
#[derive(Clone, Debug)]
struct Voice { name: String, instrument: String, notes: String }
static SCRATCH: Mutex<()> = Mutex::new(());
const MAX_BODY: usize = 262_144;
const MAX_VOICES: usize = 16;
const MAX_EVENTS: usize = 16_000;
const EPS: f64 = 1e-7;

pub(crate) fn review(project: &Project, args: ReviewArgs) -> Review {
    let structural = arrangement_intelligence::validate(&args.plan);
    let mut r = Review {
        native_status: "not_verified", errors: structural.errors, warnings: structural.warnings,
        notes_checked: 0, external_status: if args.external { "not_verified" } else { "not_requested" }, external_reports: vec![],
        external_detail: String::new(),
        scope: "Frozen snapshot; selected MIDI notation positions only. Not audio, CC, expression, harmony correctness or subjective quality.",
    };
    if !structural.valid { r.native_status = "findings"; return r; }
    let p = &args.plan;
    if !project.transport.keyframes.is_empty() || (project.transport.tempo - p.bpm).abs() > EPS
        || project.transport.time_sig_num != p.meter_num || project.transport.time_sig_den != p.meter_den {
        r.errors.push("project tempo/meter differs or has keyframes; fixed-meter v1 cannot verify".into());
    }
    let bar_beats = p.meter_num as f64 * 4.0 / p.meter_den as f64;
    let total = p.sections.iter().map(|s| s.bars as f64).sum::<f64>() * bar_beats;
    let mut bound = HashSet::new();
    let mut actual = HashSet::new();
    let mut voices = Vec::new();
    let mut unsupported = Vec::new();
    for b in &args.bindings {
        if !bound.insert(b.plan_track.as_str()) || !actual.insert(b.track) {
            r.errors.push(format!("duplicate binding: {}", b.plan_track)); continue;
        }
        let Some(t) = p.tracks.iter().find(|t| t.id == b.plan_track) else {
            r.errors.push(format!("unknown plan track {}", b.plan_track)); continue;
        };
        let Some(track) = project.tracks.iter().find(|t| t.id.0 == b.track) else {
            r.errors.push(format!("missing DAW track {}", b.track)); continue;
        };
        let mut events = Vec::new();
        let mut seen = HashSet::new();
        for clip in &track.clips {
            for n in &clip.notes {
                r.notes_checked += 1;
                if r.notes_checked > MAX_EVENTS {
                    r.errors.push("note limit exceeded; review a smaller project".into());
                    r.native_status = "not_verified"; return r;
                }
                let start = clip.start + n.start;
                let end = start + n.duration;
                let location = format!("track {} clip {} note {}", b.track, clip.id.0, n.id);
                if !start.is_finite() || !end.is_finite() || n.duration <= 0.0
                    || n.start < -EPS || n.start + n.duration > clip.length + EPS
                    || start < -EPS || end > total + EPS || n.pitch > 127 {
                    r.errors.push(format!("{location}: invalid or out-of-bounds note")); continue;
                }
                if n.pitch < t.low || n.pitch > t.high {
                    r.errors.push(format!("{location}: pitch {} outside {}..{}", n.pitch, t.low, t.high));
                }
                for s in &p.sections {
                    let a = (s.start_bar - 1) as f64 * bar_beats;
                    let z = a + s.bars as f64 * bar_beats;
                    if start < z - EPS && end > a + EPS {
                        seen.insert(s.id.as_str());
                        if !t.active_sections.contains(&s.id) {
                            r.errors.push(format!("{location}: sounds in inactive section {}", s.id));
                        }
                    }
                }
                events.push(Event {start, duration:n.duration, pitch:n.pitch});
            }
        }
        if events.is_empty() { r.errors.push(format!("track {} has no MIDI notes", b.track)); }
        for section in &t.active_sections {
            if !seen.contains(section.as_str()) {
                r.warnings.push(format!("track {} has no notes in planned active section {}", b.track, section));
            }
        }
        if args.external {
            if matches!(t.role.to_ascii_lowercase().as_str(), "drums" | "percussion") {
                unsupported.push(format!("track {}: percussion excluded", b.track));
            } else if let Some(instrument) = b.instrument.as_ref().filter(|s| !s.trim().is_empty()) {
                match encode_voices(events, total, b.track, instrument) {
                    Ok(v) => voices.extend(v),
                    Err(e) => unsupported.push(format!("track {}: {e}", b.track)),
                }
            } else { unsupported.push(format!("track {}: no external instrument mapping", b.track)); }
        }
    }
    for t in &p.tracks {
        if !bound.contains(t.id.as_str()) { r.errors.push(format!("unbound plan track {}", t.id)); }
    }
    r.native_status = if r.errors.is_empty() { "pass" } else { "findings" };
    if !args.external { return r; }
    r.external_status = "not_verified";
    if !r.errors.is_empty() { r.external_detail = "native findings; fix and retry".into(); return r; }
    if !args.confirm_scratch { r.external_detail = "explicit user confirmation of disposable service required".into(); return r; }
    if !unsupported.is_empty() || voices.is_empty() || voices.len() > MAX_VOICES {
        r.external_detail = format!("unsupported or incomplete representation: {}; voices={}", unsupported.join("; "), voices.len());
        return r;
    }
    if (p.bpm - p.bpm.round()).abs() > EPS {
        r.external_detail = "music.build requires integer BPM".into(); return r;
    }
    let port = match std::env::var("AIDAW_MUSIC_BUILD_SCRATCH_PORT").ok().and_then(|s|s.parse::<u16>().ok()).filter(|n| *n >= 1024) {
        Some(n)=>n, None=>{r.external_detail="dedicated scratch port not configured".into(); return r;}
    };
    let Ok(_guard) = SCRATCH.try_lock() else { r.external_detail="scratch review busy".into(); return r; };
    let meter = format!("{}/{}",p.meter_num,p.meter_den);
    let bpm = p.bpm as u32;
    let outcome = std::thread::spawn(move || -> Result<Vec<String>,String> {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e|e.to_string())?;
        rt.block_on(async {
            tokio::time::timeout(Duration::from_secs(60), external_review(port,bpm,meter,voices))
                .await.map_err(|_|"review timed out; restart dedicated scratch service before retry".to_string())?
        })
    }).join();
    match outcome {
        Ok(Ok(reports)) => {
            r.external_status = if reports.iter().all(|s| report_kind(s)==Some(false)) {"pass"} else if reports.iter().any(|s|report_kind(s).is_none()) {"not_verified"} else {"findings"};
            r.external_reports=reports;
            r.external_detail="music.build rule and written-range reports; no cross-track harmonic or listening guarantee".into();
        }
        Ok(Err(e)) => r.external_detail=e,
        Err(_) => r.external_detail="scratch worker panicked; restart scratch service".into(),
    }
    r
}

// Exact 1/16-grid notated representation, splitting independent overlapping notes
// into nonoverlapping voices. Never quantize an unsupported duration or onset.
fn ticks(b: f64) -> Result<u32,String> {
    let n=b*4.0;
    if !n.is_finite() || n < 0.0 || n > 65_536.0 || (n-n.round()).abs()>EPS {
        return Err("off-grid or oversized symbolic position".into());
    }
    Ok(n.round() as u32)
}
fn code(t:u32)->Option<&'static str> {
    match t {16=>Some("w"),12=>Some("dh"),8=>Some("h"),6=>Some("dq"),4=>Some("q"),3=>Some("de"),2=>Some("e"),1=>Some("s"),_=>None}
}
fn pitch(n:u8)->String {
    const NAMES:[&str;12]=["C","C#","D","D#","E","F","F#","G","G#","A","A#","B"];
    format!("{}{}",NAMES[(n%12) as usize],i16::from(n/12)-1)
}
fn rests(out:&mut Vec<String>,mut len:u32) {
    for t in [16,12,8,6,4,3,2,1] {
        while len>=t {out.push(format!("r/{}",code(t).unwrap()));len-=t;}
    }
}
fn encode_voices(events:Vec<Event>, total:f64, track:u64, instrument:&str)->Result<Vec<Voice>,String>{
    let total=ticks(total)?;
    let mut notes=Vec::new();
    for e in events {
        let a=ticks(e.start)?;let d=ticks(e.duration)?;
        if code(d).is_none() || a.checked_add(d).map_or(true,|z|z>total) || e.pitch>127 {
            return Err("unsupported note duration or extent".into());
        }
        notes.push((a,d,e.pitch));
    }
    notes.sort_unstable();
    let mut lanes:Vec<(u32,Vec<String>)>=Vec::new();
    for (a,d,p) in notes {
        let index=if let Some(i)=lanes.iter().position(|(end,_)|*end<=a){i}else{
            if lanes.len()>=MAX_VOICES{return Err("polyphony exceeds voice limit".into());}
            lanes.push((0,Vec::new()));lanes.len()-1
        };
        let (end,tokens)=&mut lanes[index];
        rests(tokens,a-*end);
        tokens.push(format!("{}/{}",pitch(p),code(d).unwrap()));
        *end=a+d;
    }
    Ok(lanes.into_iter().enumerate().map(|(i,(end,mut tokens))|{
        rests(&mut tokens,total-end);
        Voice{name:format!("track_{track}_voice_{i}"),instrument:instrument.to_owned(),notes:tokens.join(" ")}
    }).collect())
}

struct Client {
    http:reqwest::Client, url:String, session:Option<HeaderValue>, version:Option<String>, id:u64,
}
impl Client {
    fn new(port:u16)->Result<Self,String>{
        let http=reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(2)).timeout(Duration::from_secs(5)).build().map_err(|e|e.to_string())?;
        Ok(Self{http,url:format!("http://127.0.0.1:{port}/mcp"),session:None,version:None,id:0})
    }
    async fn post(&mut self, body:Value, id:Option<u64>)->Result<Value,String>{
        let mut req=self.http.post(&self.url).header(ACCEPT,"application/json, text/event-stream").json(&body);
        if let Some(s)=&self.session {req=req.header("Mcp-Session-Id",s.clone());}
        if let Some(v)=&self.version {req=req.header("MCP-Protocol-Version",v.as_str());}
        let mut res=req.send().await.map_err(|e|e.to_string())?;
        if !res.status().is_success(){return Err(format!("MCP HTTP {}",res.status()));}
        if let Some(s)=res.headers().get("mcp-session-id"){self.session=Some(s.clone());}
        if id.is_none(){return Ok(Value::Null);}
        let id=id.unwrap();
        let sse=res.headers().get(CONTENT_TYPE).and_then(|v|v.to_str().ok()).map_or(false,|v|v.starts_with("text/event-stream"));
        let mut data=Vec::new();
        while let Some(chunk)=res.chunk().await.map_err(|e|e.to_string())? {
            if data.len()+chunk.len()>MAX_BODY{return Err("MCP response too large".into());}
            data.extend_from_slice(&chunk);
            if sse {
                if let Some(v)=sse_response(&data,id)? {return rpc_result(v,id);}
            }
        }
        if sse{return Err("SSE ended without matching response".into());}
        let v=serde_json::from_slice(&data).map_err(|e|format!("invalid MCP JSON: {e}"))?;
        rpc_result(v,id)
    }
    async fn call(&mut self,method:&str,params:Value)->Result<Value,String>{
        self.id+=1;let id=self.id;
        self.post(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),Some(id)).await
    }
    async fn init(&mut self)->Result<(),String>{
        let v=self.call("initialize",json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"aidaw-arrangement","version":"1"}})).await?;
        if v.pointer("/serverInfo/name").and_then(Value::as_str)!=Some("music.build") ||
            v.pointer("/serverInfo/version").and_then(Value::as_str)!=Some("0.1.0") {
            return Err("unexpected scratch service identity".into());
        }
        let version=v.get("protocolVersion").and_then(Value::as_str).ok_or("missing protocol version")?;
        if !["2025-03-26","2025-06-18","2025-11-25"].contains(&version){return Err("unsupported protocol version".into());}
        self.version=Some(version.to_owned());
        self.post(json!({"jsonrpc":"2.0","method":"notifications/initialized"}),None).await?;
        Ok(())
    }
    async fn tool(&mut self,name:&str,args:Value)->Result<String,String>{
        let v=self.call("tools/call",json!({"name":name,"arguments":args})).await?;
        tool_text(&v).map_err(|e|format!("{name}: {e}"))
    }
}
fn rpc_result(v:Value,id:u64)->Result<Value,String>{
    if v.get("jsonrpc").and_then(Value::as_str)!=Some("2.0") || v.get("id").and_then(Value::as_u64)!=Some(id){return Err("MCP response ID/version mismatch".into());}
    if v.get("error").is_some(){return Err(format!("MCP RPC error: {}",v["error"]));}
    v.get("result").cloned().ok_or("missing MCP result".into())
}
fn sse_response(bytes:&[u8],id:u64)->Result<Option<Value>,String>{
    let text=match std::str::from_utf8(bytes){Ok(t)=>t,Err(e) if e.error_len().is_none()=>return Ok(None),Err(_)=>return Err("invalid SSE UTF-8".into())};
    let normalized=text.replace("\r\n","\n");
    let mut frames=normalized.split("\n\n").peekable();
    while let Some(frame)=frames.next(){
        if frames.peek().is_none(){break;} // require a complete event
        let data=frame.lines().filter_map(|l|l.strip_prefix("data:")).map(|l|l.strip_prefix(' ').unwrap_or(l)).collect::<Vec<_>>().join("\n");
        if data.is_empty(){continue;}
        let v:Value=serde_json::from_str(&data).map_err(|e|format!("invalid SSE data: {e}"))?;
        if v.get("id").and_then(Value::as_u64)==Some(id){return Ok(Some(v));}
    }
    Ok(None)
}
fn tool_text(v:&Value)->Result<String,String>{
    if v.get("isError").and_then(Value::as_bool)==Some(true){return Err(format!("tool error: {}",v));}
    if v.get("isError").is_some() && !v["isError"].is_boolean(){return Err("invalid isError".into());}
    let items=v.get("content").and_then(Value::as_array).ok_or("missing tool content")?;
    let text=items.iter().filter(|i|i.get("type").and_then(Value::as_str)==Some("text")).filter_map(|i|i.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n");
    if text.trim().is_empty(){return Err("empty tool report".into());}
    Ok(text)
}
// Pinned upstream RulesTools emits these two success prefixes or a violation summary.
// Unknown or malformed text is never interpreted as a pass.
fn report_kind(s:&str)->Option<bool>{
    let line=s.lines().next()?.trim();
    if line.contains("(skipped ") {return None;}
    if line=="✓ No violations found." {return Some(false);}
    if line.starts_with("✓ All notes in '") && line.contains(" range ") && line.ends_with('.') {return Some(false);}
    let (a,b)=line.split_once(" violation(s)")?;
    let count=a.parse::<u64>().ok()?;
    let (_,tail)=b.split_once(": ")?;
    let parts:Vec<_>=tail.split(", ").collect();
    if parts.len()!=3{return None;}
    let e=parts[0].strip_suffix(" error(s)")?.parse::<u64>().ok()?;
    let w=parts[1].strip_suffix(" warning(s)")?.parse::<u64>().ok()?;
    let s=parts[2].strip_suffix(" suggestion(s)")?.parse::<u64>().ok()?;
    if count==0 || e.checked_add(w)?.checked_add(s)?!=count{return None;}
    Some(true)
}
async fn external_review(port:u16,bpm:u32,meter:String,voices:Vec<Voice>)->Result<Vec<String>,String>{
    let mut c=Client::new(port)?;
    c.init().await?;
    c.tool("score.clear",json!({})).await.map_err(|e|format!("{e}; scratch state uncertain, restart before retry"))?;
    let result=async {
        c.tool("score.set_metadata",json!({"title":"AIDAW scratch review","tempo":bpm,"time_signature":meter})).await?;
        for v in &voices {c.tool("voice.create",json!({"name":v.name,"notes":v.notes})).await?;}
        let mut out=vec![c.tool("rules.check",json!({})).await?];
        for v in &voices {out.push(c.tool("rules.check_range",json!({"voice":v.name,"instrument":v.instrument})).await?);}
        Ok::<_,String>(out)
    }.await;
    let cleanup=c.tool("score.clear",json!({})).await;
    if let Err(e)=cleanup {return Err(format!("scratch cleanup failed: {e}; restart service before retry"));}
    result
}
#[cfg(test)]
mod tests{
    use super::*;
    fn fixture() -> (Project, ReviewArgs) {
        use ai_daw_engine::model::{Track, TrackId, Clip, ClipId, Note, MixerChannel};
        let mut p=Project::new("review");
        p.transport.tempo=72.0;
        let note:Note=serde_json::from_value(json!({"id":1,"pitch":60,"start":0.0,"duration":1.0,"velocity":80})).unwrap();
        p.tracks.push(Track{id:TrackId(1),name:"piano".into(),instrument:None,effects:vec![],
            clips:vec![Clip{id:ClipId(2),start:0.0,length:4.0,notes:vec![note],audio:None}],
            mixer:MixerChannel::default(),sends:vec![],output:None,automation:vec![],meta:None});
        let a=serde_json::from_value(json!({"plan":{"version":1,"intent":"test","key":"C major","bpm":72,
            "meter_num":4,"meter_den":4,"motif":"C","sections":[{"id":"a","start_bar":1,"bars":1,"energy":5,"development":"state","chords":["C"]}],
            "tracks":[{"id":"p","instrument":"piano","role":"harmony","low":48,"high":72,"active_sections":["a"]}]},
            "bindings":[{"plan_track":"p","track":1}]})).unwrap();
        (p,a)
    }
    #[test] fn native_checks_actual_snapshot_without_mutation(){
        let (p,a)=fixture();
        let before=serde_json::to_value(&p).unwrap();
        let report=review(&p,a);
        assert_eq!(report.native_status,"pass");
        assert_eq!(report.notes_checked,1);
        assert_eq!(report.external_status,"not_requested");
        assert_eq!(serde_json::to_value(&p).unwrap(),before);
    }
    #[test] fn native_rejects_actual_out_of_range_note(){
        let (mut p,a)=fixture();
        p.tracks[0].clips[0].notes[0].pitch=84;
        let report=review(&p,a);
        assert_eq!(report.native_status,"findings");
        assert!(report.errors.iter().any(|e|e.contains("outside")));
    }
    #[test] fn external_requires_explicit_confirmation(){
        let (p,mut a)=fixture();
        a.external=true;
        let report=review(&p,a);
        assert_eq!(report.external_status,"not_verified");
        assert!(report.external_detail.contains("confirmation"));
    }
    #[test] fn overlapping_notes_preserve_timing(){
        let v=encode_voices(vec![Event{start:0.0,duration:2.0,pitch:60},Event{start:1.0,duration:1.0,pitch:64}],4.0,1,"Piano").unwrap();
        assert_eq!(v.len(),2);
        assert_eq!(v[0].notes,"C4/h r/h");
        assert_eq!(v[1].notes,"r/q E4/q r/h");
    }
    #[test] fn refuses_unsupported_rhythm(){
        assert!(encode_voices(vec![Event{start:1.0/3.0,duration:1.0,pitch:60}],4.0,1,"Piano").is_err());
        assert!(encode_voices(vec![Event{start:0.0,duration:1.25,pitch:60}],4.0,1,"Piano").is_err());
    }
    #[test] fn rule_reports_fail_closed(){
        assert_eq!(report_kind("✓ No violations found."),Some(false));
        assert_eq!(report_kind("✓ No violations found (skipped 1 percussion voice(s): [x])."),None);
        assert_eq!(report_kind("1 violation(s): 0 error(s), 1 warning(s), 0 suggestion(s)"),Some(true));
        assert_eq!(report_kind("1 violation(s): 0 error(s), 0 warning(s), 0 suggestion(s)"),None);
        assert_eq!(report_kind("OK"),None);
    }
    #[test] fn sse_requires_complete_matching_frame(){
        let s=b"event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{}}\r\n\r\n";
        assert!(sse_response(s,7).unwrap().is_some());
        assert!(sse_response(s,8).unwrap().is_none());
        assert!(sse_response(&s[..s.len()-2],7).unwrap().is_none());
    }
    #[test] fn tool_error_never_passes(){
        assert!(tool_text(&json!({"isError":true,"content":[{"type":"text","text":"✓ No violations found."}]})).is_err());
        assert!(rpc_result(json!({"jsonrpc":"2.0","id":2,"result":{}}),1).is_err());
    }
}
