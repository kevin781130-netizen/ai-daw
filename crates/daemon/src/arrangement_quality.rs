//! Read-only objective evidence and A/B comparison. Not an audio listener,
//! authorization system, persisted checkpoint, or automatic project rollback.
use ai_daw_engine::model::Project;
use serde::{Serialize,Deserialize};
use schemars::JsonSchema;
use serde_json::Value;
use sha2::{Sha256,Digest};
use std::collections::{BTreeMap, BTreeSet};
use super::arrangement_review::{self,ReviewArgs};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CaptureArgs {
    pub start_beat:f64,
    pub end_beat:f64,
    #[serde(default="default_rate")]
    pub sample_rate:u32,
    #[serde(default)]
    pub tracks:Option<Vec<u64>>,
    #[serde(default)]
    pub audio:bool,
    /// Same native plan and track bindings on both captures. External MCP is prohibited here.
    review:ReviewArgs,
}
fn default_rate()->u32{44100}

#[derive(Debug,Clone,Serialize,Deserialize,JsonSchema,PartialEq)]
#[serde(deny_unknown_fields)]
struct Scope {
    start_beat:f64,end_beat:f64,sample_rate:u32,tracks:Option<Vec<u64>>,audio:bool,review_sha256:String,
}
#[derive(Debug,Clone,Serialize,Deserialize,JsonSchema)]
#[serde(deny_unknown_fields)]
struct Metrics {
    frames:usize, channels:usize, sample_peak_dbfs:Option<f64>,true_peak_dbtp:Option<f64>,
    integrated_lufs:Option<f64>,rms_dbfs:Option<f64>,samples_at_or_above_full_scale:usize,
}
#[derive(Debug,Clone,Serialize,Deserialize,JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Evidence {
    schema_version:u8,
    scope:Scope,
    project_sha256:String,
    global_sha256:String,
    track_sha256:BTreeMap<u64,String>,
    native_status:String,
    native_errors:Vec<String>,
    native_warnings:Vec<String>,
    notes_checked:usize,
    audio_status:String,
    audio_warnings:Vec<String>,
    metrics:Option<Metrics>,
}
#[derive(Debug,Deserialize,JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CompareArgs {
    baseline:Evidence,
    candidate:Evidence,
    /// Allowed track IDs; changes elsewhere or to global project data are flagged.
    allowed_tracks:Vec<u64>,
    #[serde(default)]
    allow_global_changes:bool,
}
#[derive(Debug,Serialize)]
pub(crate) struct Comparison {
    status:&'static str,
    current_matches_candidate:bool,
    changed_tracks:Vec<u64>,
    unexpected_tracks:Vec<u64>,
    global_changed:bool,
    findings:Vec<String>,
    audio_deltas:Option<Value>,
    recommendation:&'static str,
    scope:&'static str,
}
fn digest<T:Serialize>(value:&T)->Result<String,String>{
    let bytes=serde_json::to_vec(value).map_err(|e|e.to_string())?;
    Ok(format!("{:x}",Sha256::digest(bytes)))
}
fn fingerprints(project:&Project)->Result<(String,String,BTreeMap<u64,String>),String>{
    let project_hash=digest(project)?;
    let mut tracks=BTreeMap::new();
    for t in &project.tracks{
        let prefix=format!("{}:",t.id.0);
        let tags:BTreeMap<_,_>=project.note_tags.iter().filter(|(k,_)|k.starts_with(&prefix)).collect();
        if tracks.insert(t.id.0,digest(&(t,tags))?).is_some(){return Err("duplicate track ID".into());}
    }
    let global=digest(&(&project.name,&project.transport,&project.master,&project.master_effects,
        &project.pan_law,&project.harmony,&project.sections))?;
    // Ordering of existing tracks is deliberately not covered by the protected-track rule;
    // full project hash still detects it. Record no plugin state or paths in the evidence.
    Ok((project_hash,global,tracks))
}
pub(crate) fn capture(project:&Project,args:&CaptureArgs)->Result<Evidence,String>{
    if args.review.external||args.review.confirm_scratch{return Err("quality capture only permits native review".into());}
    if !args.start_beat.is_finite()||!args.end_beat.is_finite()||args.start_beat<0.0||
        args.end_beat<=args.start_beat||args.end_beat>project.length_beats()||
        ![44100,48000].contains(&args.sample_rate){return Err("invalid explicit capture range or sample rate".into());}
    let tracks=if let Some(ids)=&args.tracks{
        let unique:BTreeSet<_>=ids.iter().copied().collect();
        if ids.is_empty()||unique.len()!=ids.len()||ids.iter().any(|id|!project.tracks.iter().any(|t|t.id.0==*id)){
            return Err("invalid audio track selection".into());
        }
        Some(unique.into_iter().collect())
    }else{None};
    let (project_sha256,global_sha256,track_sha256)=fingerprints(project)?;
    let r=serde_json::to_value(arrangement_review::review(project,args.review.clone())).map_err(|e|e.to_string())?;
    let strings=|k:&str|->Vec<String>{r[k].as_array().into_iter().flatten().filter_map(|v|v.as_str().map(str::to_owned)).collect()};
    Ok(Evidence{schema_version:1,scope:Scope{start_beat:args.start_beat,end_beat:args.end_beat,sample_rate:args.sample_rate,
        tracks,audio:args.audio,review_sha256:digest(&args.review)?},
        project_sha256,global_sha256,track_sha256,native_status:r["native_status"].as_str().unwrap_or("not_verified").into(),
        native_errors:strings("errors"),native_warnings:strings("warnings"),notes_checked:r["notes_checked"].as_u64().unwrap_or(0) as usize,
        audio_status:(if args.audio{"not_verified"}else{"not_requested"}).into(),audio_warnings:vec![],metrics:None})
}
fn finite(n:f64)->Option<f64>{n.is_finite().then_some(n)}
impl Evidence{
    pub(crate) fn audio_issue(&mut self,reason:&str){self.audio_status="not_verified".into();self.audio_warnings.push(reason.into());self.metrics=None;}
    pub(crate) fn measure(&mut self,data:&[f32],channels:usize,frames:usize,warnings:Vec<String>){
        self.audio_warnings=warnings;
        if frames==0||channels==0||data.iter().any(|x|!x.is_finite())||frames.checked_mul(channels)!=Some(data.len()){
            self.audio_issue("empty or invalid rendered audio");return;
        }
        match ai_daw_analysis::analyze(data,channels,self.scope.sample_rate as f64){
            Ok(r)=>{
                let metrics=Metrics{frames,channels,sample_peak_dbfs:finite(r.loudness.sample_peak_dbfs),
                    true_peak_dbtp:finite(r.loudness.true_peak_dbtp),integrated_lufs:finite(r.loudness.integrated_lufs),
                    rms_dbfs:finite(r.rms_dbfs),samples_at_or_above_full_scale:data.iter().filter(|x|x.abs()>=1.0).count()};
                self.audio_status=(if !self.audio_warnings.is_empty(){"not_verified"}
                    else if metrics.rms_dbfs.map_or(true,|v|v < -90.0){"silent_or_near_silent"}
                    else if metrics.true_peak_dbtp.is_none()||metrics.integrated_lufs.is_none(){"not_verified"}
                    else{"measured"}).into();
                self.metrics=Some(metrics);
            }
            Err(e)=>self.audio_issue(&e.to_string())
        }
    }
}
fn valid_metrics(m:&Metrics)->bool {
    m.frames>0 && m.channels>0 &&
    [m.sample_peak_dbfs,m.true_peak_dbtp,m.integrated_lufs,m.rms_dbfs].iter()
        .all(|x|x.is_some_and(|n|n.is_finite())) &&
    m.rms_dbfs.is_some_and(|n|n >= -90.0) &&
    m.frames.checked_mul(m.channels).is_some_and(|n|m.samples_at_or_above_full_scale<=n)
}
fn valid_digest(s:&str)->bool{s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())}
fn valid_evidence(e:&Evidence)->bool{
    e.schema_version==1&&valid_digest(&e.project_sha256)&&valid_digest(&e.global_sha256)&&valid_digest(&e.scope.review_sha256)&&
    e.track_sha256.values().all(|v|valid_digest(v))&&e.scope.start_beat.is_finite()&&e.scope.end_beat.is_finite()&&
    e.scope.start_beat>=0.0&&e.scope.end_beat>e.scope.start_beat&&[44100,48000].contains(&e.scope.sample_rate)
}
pub(crate) fn compare(project:&Project,args:CompareArgs)->Result<Comparison,String>{
    let a=args.baseline;let b=args.candidate;
    if !valid_evidence(&a)||!valid_evidence(&b)||a.scope!=b.scope{return Err("invalid or mismatched A/B scope, plan, selection or sample rate".into());}
    let allowed:BTreeSet<_>=args.allowed_tracks.into_iter().collect();
    let (current_hash,current_global,current_tracks)=fingerprints(project)?;
    let current=current_hash==b.project_sha256 && current_global==b.global_sha256 && current_tracks==b.track_sha256;
    let keys:BTreeSet<_>=a.track_sha256.keys().chain(b.track_sha256.keys()).copied().collect();
    let changed:Vec<_>=keys.into_iter().filter(|k|a.track_sha256.get(k)!=b.track_sha256.get(k)).collect();
    let unexpected:Vec<_>=changed.iter().copied().filter(|k|!allowed.contains(k)).collect();
    let global=a.global_sha256!=b.global_sha256;
    let mut findings=Vec::new();
    if !current{findings.push("current project differs from candidate; recapture before any decision".into());}
    if !unexpected.is_empty(){findings.push("changes outside allowed track IDs".into());}
    if global&&!args.allow_global_changes{findings.push("global project data changed".into());}
    if a.native_status!="pass"||!a.native_errors.is_empty()||a.notes_checked==0{findings.push("baseline native MIDI not verified".into());}
    if b.native_status!="pass"||!b.native_errors.is_empty()||b.notes_checked==0{findings.push("candidate native MIDI not verified".into());}
    let mut deltas=None;
    if a.scope.audio{
        match (&a.metrics,&b.metrics){
            (Some(x),Some(y)) if a.audio_status=="measured"&&b.audio_status=="measured"&&
                a.audio_warnings.is_empty()&&b.audio_warnings.is_empty()&&x.frames==y.frames&&x.channels==y.channels&&
                valid_metrics(x)&&valid_metrics(y)=>{
                let delta=|p:Option<f64>,q:Option<f64>|p.zip(q).and_then(|(p,q)|finite(q-p));
                deltas=Some(serde_json::json!({"integrated_lufs":delta(x.integrated_lufs,y.integrated_lufs),
                    "true_peak_dbtp":delta(x.true_peak_dbtp,y.true_peak_dbtp),"rms_dbfs":delta(x.rms_dbfs,y.rms_dbfs),
                    "baseline_full_scale_samples":x.samples_at_or_above_full_scale,"candidate_full_scale_samples":y.samples_at_or_above_full_scale}));
                if y.true_peak_dbtp.map_or(true,|v|!v.is_finite()||v>0.0)||y.samples_at_or_above_full_scale>0{
                    findings.push("candidate full-scale/true-peak risk; inspect gain and render".into());
                }
            }
            _=>findings.push("audio evidence incomplete, silent, degraded or different frame/channel count".into())
        }
    }
    let status=if !current{"stale_candidate"}else if !unexpected.is_empty()||(global&&!args.allow_global_changes){"scope_violation"}
        else if !findings.is_empty(){"findings"}else{"objective_comparison_ready"};
    let recommendation=if status=="objective_comparison_ready"{"human_listening_and_acceptance_required"}
        else{"inspect_findings; if rejecting, use native history under user control and recapture baseline"};
    Ok(Comparison{status,current_matches_candidate:current,changed_tracks:changed,unexpected_tracks:unexpected,
        global_changed:global,findings,audio_deltas:deltas,recommendation,
        scope:"Caller-supplied evidence, not signed or an authorization boundary. No musical winner, automatic rollback, or acoustic equivalence asserted."})
}

#[cfg(test)]
mod tests{
    use super::*;
    use ai_daw_engine::model::{Track,TrackId,MixerChannel};
    fn fixture()->(Project,Evidence){
        let mut p=Project::new("ab");
        p.tracks.push(Track{id:TrackId(1),name:"piano".into(),instrument:None,effects:vec![],clips:vec![],
            mixer:MixerChannel::default(),sends:vec![],output:None,automation:vec![],meta:None});
        let (h,g,t)=fingerprints(&p).unwrap();
        let e=Evidence{schema_version:1,scope:Scope{start_beat:0.0,end_beat:4.0,sample_rate:44100,tracks:None,audio:false,review_sha256:"a".repeat(64)},
            project_sha256:h,global_sha256:g,track_sha256:t,native_status:"pass".into(),native_errors:vec![],native_warnings:vec![],
            notes_checked:1,audio_status:"not_requested".into(),audio_warnings:vec![],metrics:None};
        (p,e)
    }
    fn args(a:Evidence,b:Evidence)->CompareArgs{CompareArgs{baseline:a,candidate:b,allowed_tracks:vec![],allow_global_changes:false}}
    #[test]fn identical_is_not_musical_pass(){let(p,e)=fixture();let r=compare(&p,args(e.clone(),e)).unwrap();assert_eq!(r.status,"objective_comparison_ready");assert!(r.recommendation.contains("human"));}
    #[test]fn changed_protected_track_flagged(){let(mut p,a)=fixture();p.tracks[0].name="other".into();let mut b=a.clone();(b.project_sha256,b.global_sha256,b.track_sha256)=fingerprints(&p).unwrap();let r=compare(&p,args(a,b)).unwrap();assert_eq!(r.status,"scope_violation");assert_eq!(r.unexpected_tracks,vec![1]);}
    #[test]fn stale_and_scope_mismatch(){let(mut p,a)=fixture();p.name="changed".into();assert_eq!(compare(&p,args(a.clone(),a.clone())).unwrap().status,"stale_candidate");let mut b=a.clone();b.scope.sample_rate=48000;assert!(compare(&p,args(a,b)).is_err());}
    #[test]fn missing_audio_never_ready(){let(p,mut a)=fixture();a.scope.audio=true;assert_eq!(compare(&p,args(a.clone(),a)).unwrap().status,"findings");}
    #[test]fn candidate_hash_components_must_match(){
        let(p,a)=fixture();let mut b=a.clone();b.track_sha256.insert(1,"b".repeat(64));
        assert_eq!(compare(&p,args(a,b)).unwrap().status,"stale_candidate");
    }
    #[test]fn invalid_audio_metrics_never_ready(){
        let(p,mut a)=fixture();a.scope.audio=true;a.audio_status="measured".into();
        a.metrics=Some(Metrics{frames:100,channels:2,sample_peak_dbfs:Some(-2.0),true_peak_dbtp:Some(-1.0),
            integrated_lufs:None,rms_dbfs:Some(-20.0),samples_at_or_above_full_scale:0});
        assert_eq!(compare(&p,args(a.clone(),a)).unwrap().status,"findings");
    }
    #[test]fn native_failure_never_ready(){let(p,a)=fixture();let mut b=a.clone();b.native_status="findings".into();assert_eq!(compare(&p,args(a,b)).unwrap().status,"findings");}
}
