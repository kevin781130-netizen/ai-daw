//! Pure snapshot-based expressive string planning and read-back.
//! No audio host changes, guessed keyswitches, plugin installation or project writes.
use ai_daw_engine::model::{Project, TrackId, ClipId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const EPS: f64 = 1e-6;
const MAX_NOTES: usize = 512;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PerformanceArgs {
    track: u64,
    clip: u64,
    /// Exact currently loaded instrument plugin ID.
    plugin_id: String,
    /// Phrase velocity shape, 1..127.
    start_velocity: u8,
    peak_velocity: u8,
    end_velocity: u8,
    /// Peak position in the phrase, 0..1 exclusive.
    peak_position: f64,
    /// Optional deterministic velocity variation, maximum 6.
    #[serde(default)]
    humanize_velocity: u8,
    /// Maximum overlap of contiguous notes, in milliseconds. Requires explicit articulation.
    #[serde(default)]
    legato_ms: f64,
    /// Exact existing articulation name, already mapped for this actual patch.
    articulation: Option<String>,
    /// User-confirmed patch-specific CC mappings. None = no generated lane.
    cc1: Option<[u8; 3]>,
    cc11: Option<[u8; 3]>,
    #[serde(default)]
    confirmed_cc_mapping: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Patch {
    id: u64,
    pitch: u8,
    start: f64,
    duration: f64,
    velocity: u8,
    offset: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Tag {
    id: u64,
    articulation: String,
    ornament: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Point { beat: f64, value: u8 }
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Lane { param: String, points: Vec<Point> }
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Expected {
    track: u64,
    clip: u64,
    plugin_id: String,
    notes: Vec<Patch>,
    tags: Vec<Tag>,
    automation: Vec<Lane>,
}
#[derive(Debug, Serialize)]
pub(crate) struct Proposal {
    expected: Expected,
    warnings: Vec<String>,
    scope: &'static str,
}
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PerformanceReviewArgs { expected: Expected }
#[derive(Debug, Serialize)]
pub(crate) struct Review {
    status: &'static str,
    findings: Vec<String>,
    notes_checked: usize,
    scope: &'static str,
}
const SCOPE: &str = "Selected MIDI notation, velocity, articulation labels and automation read-back only; actual patch response/audio not verified.";

fn interpolate(v:[u8;3], x:f64, peak:f64)->f64 {
    let (a,b,t)=if x<=peak {(v[0],v[1],x/peak)}else{(v[1],v[2],(x-peak)/(1.0-peak))};
    f64::from(a)+(f64::from(b)-f64::from(a))*t
}
fn jitter(id:u64, amount:u8)->i32 {
    let n=id.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((n>>32) % (2*u64::from(amount)+1)) as i32-i32::from(amount)
}
fn valid_triplet(v:[u8;3])->bool {v.iter().all(|&n|n<=127)}
fn cc_param_matches(param:&str,cc:u8)->bool {
    let parts:Vec<_>=param.split(':').collect();
    matches!(parts.as_slice(), ["cc", c] | ["cc", _, c] if c.parse::<u8>().ok()==Some(cc))
}
pub(crate) fn plan(project:&Project,args:PerformanceArgs)->Result<Proposal,String>{
    let track=project.track(TrackId(args.track)).ok_or("missing track")?;
    let plugin=track.instrument.as_ref().ok_or("no loaded instrument")?;
    if !plugin.enabled || plugin.plugin_id!=args.plugin_id || args.plugin_id.trim().is_empty(){
        return Err("instrument disabled or mismatched".into());
    }
    let clip=track.clips.iter().find(|c|c.id==ClipId(args.clip)).ok_or("missing clip")?;
    if clip.audio.is_some() || clip.notes.is_empty() || clip.notes.len()>MAX_NOTES {
        return Err("require one nonempty MIDI clip with <=512 notes".into());
    }
    if !project.transport.keyframes.is_empty() || !project.transport.tempo.is_finite() || project.transport.tempo<=0.0 {
        return Err("fixed tempo required for millisecond legato conversion".into());
    }
    let velocity=[args.start_velocity,args.peak_velocity,args.end_velocity];
    if velocity.iter().any(|v|*v==0||*v>127) || !args.peak_position.is_finite()
        || !(0.0<args.peak_position&&args.peak_position<1.0) || args.humanize_velocity>6
        || !args.legato_ms.is_finite() || !(0.0..=50.0).contains(&args.legato_ms) {
        return Err("invalid velocity, phrase peak, humanize or overlap".into());
    }
    if args.legato_ms>0.0 && args.articulation.is_none() {return Err("legato requires exact mapped articulation".into());}
    let meta=track.meta.as_ref();
    if let Some(name)=&args.articulation {
        if !meta.and_then(|m|m.articulations.get(name)).map_or(false,|s|!s.is_empty()){
            return Err("requested articulation not in current track map".into());
        }
    }
    if (args.cc1.is_some()||args.cc11.is_some()) && !args.confirmed_cc_mapping{
        return Err("confirm actual patch CC1/CC11 mapping first".into());
    }
    let mut notes:Vec<_>=clip.notes.iter().collect();
    let mut ids=HashSet::new();
    if !clip.start.is_finite()||clip.start<0.0||!clip.length.is_finite()||clip.length<=0.0 {
        return Err("invalid clip bounds".into());
    }
    for n in &notes {
        if n.id==0||!ids.insert(n.id)||n.pitch>127||!n.start.is_finite()||!n.duration.is_finite()
            ||!n.offset.is_finite()||n.start<0.0||n.duration<=0.0||n.start+n.duration>clip.length+EPS
            ||n.start+n.offset<0.0||n.start+n.offset+n.duration>clip.length+EPS {
            return Err("invalid or out-of-bounds note".into());
        }
    }
    notes.sort_by(|a,b|a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
    // Require independent monophonic notation; preserve existing expressive offsets.
    if notes.windows(2).any(|w|w[0].start+w[0].duration>w[1].start+EPS ||
        w[0].start+w[0].offset+w[0].duration>w[1].start+w[1].offset+EPS) {
        return Err("polyphonic or already overlapping phrase; split/review manually".into());
    }
    let first=notes[0].start;
    let last=notes[notes.len()-1].start+notes[notes.len()-1].duration;
    let span=last-first;
    let overlap=args.legato_ms*project.transport.tempo/60000.0;
    let mut expected=Expected{track:args.track,clip:args.clip,plugin_id:args.plugin_id,notes:vec![],tags:vec![],automation:vec![]};
    let mut warnings=vec!["Map and CC confirmation do not establish actual plugin response.".into()];
    for (i,n) in notes.iter().enumerate() {
        let x=((n.start-first)/span).clamp(0.0,1.0);
        let v=(interpolate(velocity,x,args.peak_position).round() as i32+jitter(n.id,args.humanize_velocity)).clamp(1,127) as u8;
        let mut duration=n.duration;
        if overlap>0.0 {
            if let Some(next)=notes.get(i+1) {
                let gap=next.start+next.offset-(n.start+n.offset+n.duration);
                // Do not bridge deliberate rests; do not lengthen repeated pitches.
                if gap>=-EPS && gap<=EPS && n.pitch!=next.pitch && n.channel==next.channel {
                    duration=(n.duration+overlap.min(next.duration*0.25)).min(clip.length-n.start-n.offset).min(clip.length-n.start);
                }
            }
        }
        expected.notes.push(Patch{id:n.id,pitch:n.pitch,start:n.start,duration,velocity:v,offset:n.offset});
        if let Some(name)=&args.articulation {
            let prior=project.note_tag(TrackId(args.track),ClipId(args.clip),n.id);
            expected.tags.push(Tag{id:n.id,articulation:name.clone(),ornament:prior.and_then(|t|t.ornament.clone())});
        }
    }
    for (cc,values) in [(1,args.cc1),(11,args.cc11)] {
        let Some(values)=values else{continue};
        if !valid_triplet(values){return Err("CC values must be 0..127".into());}
        // Whole-lane replacement must not overwrite existing automation, other clips or raw CC events.
        if track.clips.iter().any(|c|c.id!=clip.id && (!c.notes.is_empty()||c.audio.is_some()))
            || track.automation.iter().any(|l|cc_param_matches(&l.param,cc))
            || meta.map_or(false,|m|!m.midi_events.is_empty()||m.mpe.is_some())
            || notes.iter().any(|n|n.channel.unwrap_or(0)!=0) {
            return Err(format!("CC{cc} lane conflicts with existing content, raw MIDI or channel configuration; edit manually"));
        }
        expected.automation.push(Lane{param:format!("cc:{cc}"),points:vec![
            Point{beat:clip.start+first,value:values[0]},
            Point{beat:clip.start+first+span*args.peak_position,value:values[1]},
            Point{beat:clip.start+last,value:values[2]},
        ]});
    }
    if args.legato_ms>0.0 && expected.notes.iter().zip(&notes).all(|(p,n)|(p.duration-n.duration).abs()<=EPS){
        warnings.push("No contiguous different-pitch transitions eligible for overlap.".into());
    }
    Ok(Proposal{expected,warnings,scope:SCOPE})
}
fn near(a:f64,b:f64)->bool{a.is_finite()&&b.is_finite()&&(a-b).abs()<=EPS}
pub(crate) fn review(project:&Project,args:PerformanceReviewArgs)->Review{
    let e=args.expected;
    let mut r=Review{status:"findings",findings:vec![],notes_checked:0,scope:SCOPE};
    let Some(t)=project.track(TrackId(e.track)) else{r.findings.push("missing track".into());return r};
    if t.instrument.as_ref().map_or(true,|p|p.plugin_id!=e.plugin_id||!p.enabled){r.findings.push("instrument changed or disabled".into());}
    let Some(c)=t.clips.iter().find(|c|c.id==ClipId(e.clip)) else{r.findings.push("missing clip".into());return r};
    if c.audio.is_some()||e.notes.is_empty()||e.notes.len()>MAX_NOTES||e.notes.len()!=c.notes.len(){r.findings.push("note count/type mismatch".into());return r;}
    let mut ids=HashSet::new();
    for p in &e.notes{
        if !ids.insert(p.id){r.findings.push(format!("duplicate expected note {}",p.id));continue;}
        match c.notes.iter().find(|n|n.id==p.id){
            Some(n) if n.pitch==p.pitch&&near(n.start,p.start)&&near(n.duration,p.duration)&&n.velocity==p.velocity&&near(n.offset,p.offset)=>r.notes_checked+=1,
            _=>r.findings.push(format!("note {} differs or missing",p.id))
        }
    }
    let mut tag_ids=HashSet::new();
    for tag in &e.tags{
        if !ids.contains(&tag.id)||!tag_ids.insert(tag.id)||
            !t.meta.as_ref().and_then(|m|m.articulations.get(&tag.articulation)).map_or(false,|s|!s.is_empty())||
            !project.note_tag(TrackId(e.track),ClipId(e.clip),tag.id).map_or(false,|n|n.articulation.as_ref()==Some(&tag.articulation)&&n.ornament==tag.ornament){
            r.findings.push(format!("note {} articulation mismatch",tag.id));
        }
    }
    let mut lane_ids=HashSet::new();
    for lane in &e.automation{
        if !matches!(lane.param.as_str(),"cc:1"|"cc:11")||!lane_ids.insert(lane.param.as_str())||lane.points.len()!=3{
            r.findings.push("invalid expected CC lane".into());continue;
        }
        let exact=t.automation.iter().find(|l|l.param==lane.param);
        if !exact.map_or(false,|l|l.points.len()==lane.points.len()&&l.points.iter().zip(&lane.points).all(|(a,b)|near(a.beat,b.beat)&&near(f64::from(a.value),f64::from(b.value)))){
            r.findings.push(format!("{} automation mismatch",lane.param));
        }
    }
    if r.findings.is_empty(){r.status="midi_readback_pass";}
    r
}
#[cfg(test)]
mod tests{
    use super::*;
    use ai_daw_engine::model::{Track,Clip,Note,MixerChannel,PluginInstance,TrackMeta,ArticulationSwitch,AutomationLane,AutomationPoint};
    use serde_json::json;
    fn fixture()->(Project,PerformanceArgs){
        let mut p=Project::new("strings");
        let notes:Vec<Note>=serde_json::from_value(json!([
            {"id":1,"pitch":60,"start":0.0,"duration":1.0,"velocity":80},
            {"id":2,"pitch":62,"start":1.0,"duration":1.0,"velocity":80},
            {"id":3,"pitch":64,"start":3.0,"duration":1.0,"velocity":80}
        ])).unwrap();
        let mut meta=TrackMeta::default();
        let art:ArticulationSwitch=serde_json::from_value(json!({"keyswitch":24})).unwrap();
        meta.articulations.insert("legato".into(),art);
        p.tracks.push(Track{id:TrackId(1),name:"Violin".into(),instrument:Some(PluginInstance::new("test")),effects:vec![],
            clips:vec![Clip{id:ClipId(2),start:4.0,length:4.0,notes,audio:None}],mixer:MixerChannel::default(),
            sends:vec![],output:None,automation:vec![],meta:Some(meta)});
        let a=serde_json::from_value(json!({"track":1,"clip":2,"plugin_id":"test","start_velocity":50,"peak_velocity":90,
            "end_velocity":45,"peak_position":0.5,"legato_ms":20,"articulation":"legato",
            "cc1":[35,85,40],"cc11":[60,100,55],"confirmed_cc_mapping":true})).unwrap();
        (p,a)
    }
    #[test]fn plan_preserves_score_and_rests(){
        let(p,a)=fixture();let before=serde_json::to_value(&p).unwrap();
        let out=plan(&p,a).unwrap();
        assert!(near(out.expected.notes[0].duration,1.04));
        assert!(near(out.expected.notes[1].duration,1.0));
        assert_eq!(out.expected.notes[2].pitch,64);
        assert!(near(out.expected.automation[0].points[0].beat,4.0));
        assert_eq!(serde_json::to_value(&p).unwrap(),before);
    }
    #[test]fn rejects_missing_map_and_unconfirmed_cc(){
        let(p,mut a)=fixture();a.articulation=Some("guessed".into());assert!(plan(&p,a).is_err());
        let(p,mut a)=fixture();a.confirmed_cc_mapping=false;assert!(plan(&p,a).is_err());
    }
    #[test]fn refuses_existing_lane(){
        let(mut p,a)=fixture();
        p.tracks[0].automation.push(AutomationLane{param:"cc:0:1".into(),points:vec![AutomationPoint{beat:0.0,value:60.0}]});
        assert!(plan(&p,a).is_err());
    }
    #[test]fn readback_detects_missing_edits(){
        let(p,a)=fixture();let out=plan(&p,a).unwrap();
        assert_eq!(review(&p,PerformanceReviewArgs{expected:out.expected}).status,"findings");
    }
    #[test]fn readback_matches_exact_notes_tags_and_cc(){
        let(mut p,a)=fixture();let out=plan(&p,a).unwrap();let e=out.expected;
        for (n,q) in p.tracks[0].clips[0].notes.iter_mut().zip(&e.notes){n.duration=q.duration;n.velocity=q.velocity;}
        for tag in &e.tags{p.set_note_tag(TrackId(1),ClipId(2),tag.id,Some(ai_daw_engine::model::NoteTag{ornament:tag.ornament.clone(),articulation:Some(tag.articulation.clone())}));}
        for lane in &e.automation{p.tracks[0].automation.push(AutomationLane{param:lane.param.clone(),points:lane.points.iter().map(|q|AutomationPoint{beat:q.beat,value:f32::from(q.value)}).collect()});}
        let r=review(&p,PerformanceReviewArgs{expected:e});assert_eq!(r.status,"midi_readback_pass");assert_eq!(r.notes_checked,3);
    }
}
