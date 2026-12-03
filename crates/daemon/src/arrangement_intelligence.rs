//! Provider-neutral structural preflight for symbolic arrangement. No project mutation or IO.
//! Inspired by YouAndOrchestra's decision roles and ARR-SPEC; original implementation.
use serde::{Deserialize, Serialize};
use schemars::JsonSchema;
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ArrangementPlan {
    pub version: u8,
    pub intent: String,
    pub key: String,
    pub bpm: f64,
    pub meter_num: u8,
    pub meter_den: u8,
    pub motif: String,
    pub sections: Vec<Section>,
    pub tracks: Vec<TrackPlan>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Section {
    pub(crate) id: String,
    pub(crate) start_bar: u32,
    pub(crate) bars: u32,
    pub(crate) energy: u8,
    pub(crate) development: String,
    /// One non-empty chord description per bar; multiple chords may share a string.
    pub(crate) chords: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TrackPlan {
    pub(crate) id: String,
    pub(crate) instrument: String,
    pub(crate) role: String,
    pub(crate) low: u8,
    pub(crate) high: u8,
    /// Section IDs in which this track plays.
    pub(crate) active_sections: Vec<String>,
}
#[derive(Debug, Serialize)]
pub(crate) struct Report {
    pub(crate) valid: bool,
    pub(crate) errors: Vec<String>,
    pub(crate) warnings: Vec<String>,
}
pub(crate) fn validate(plan: &ArrangementPlan) -> Report {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    if plan.version != 1 { errors.push("unsupported version".into()); }
    for (name, value) in [("intent", &plan.intent), ("key", &plan.key), ("motif", &plan.motif)] {
        if value.trim().is_empty() { errors.push(format!("{name} is required")); }
    }
    if !plan.bpm.is_finite() || !(20.0..=400.0).contains(&plan.bpm) {
        errors.push("bpm must be finite and within 20..400".into());
    }
    if !(1..=32).contains(&plan.meter_num) || ![1, 2, 4, 8, 16, 32].contains(&plan.meter_den) {
        errors.push("unsupported fixed meter".into());
    }
    if plan.sections.is_empty() || plan.sections.len() > 256 {
        errors.push("require 1..256 sections".into());
    }
    if plan.tracks.is_empty() || plan.tracks.len() > 128 {
        errors.push("require 1..128 tracks".into());
    }
    let mut ids = HashSet::new();
    let mut expected = Some(1_u32);
    for s in &plan.sections {
        if s.id.trim().is_empty() || !ids.insert(s.id.as_str()) {
            errors.push(format!("invalid or duplicate section id: {}", s.id));
        }
        if expected != Some(s.start_bar) || s.bars == 0 || s.bars > 4096 {
            errors.push(format!("section {}: non-contiguous or invalid bar range", s.id));
        }
        expected = s.start_bar.checked_add(s.bars);
        if expected.is_none() { errors.push("bar overflow".into()); }
        if s.chords.len() != s.bars as usize || s.chords.iter().any(|c| c.trim().is_empty()) {
            errors.push(format!("section {}: require one chord description per bar", s.id));
        }
        if s.energy > 10 || s.development.trim().is_empty() {
            errors.push(format!("section {}: invalid energy or development", s.id));
        }
    }
    let mut track_ids = HashSet::new();
    for t in &plan.tracks {
        if t.id.trim().is_empty() || !track_ids.insert(t.id.as_str()) {
            errors.push(format!("invalid or duplicate track id: {}", t.id));
        }
        if t.instrument.trim().is_empty() || t.role.trim().is_empty() || t.low > t.high || t.high > 127 {
            errors.push(format!("track {}: invalid instrument, role, or MIDI range", t.id));
        }
        let mut active = HashSet::new();
        if t.active_sections.is_empty() || t.active_sections.iter().any(|s| !ids.contains(s.as_str()) || !active.insert(s.as_str())) {
            errors.push(format!("track {}: invalid or duplicate active section", t.id));
        }
    }
    for section in &plan.sections {
        if !plan.tracks.iter().any(|t| t.active_sections.contains(&section.id)) {
            warnings.push(format!("section {} has no active track; confirm intentional silence", section.id));
        }
    }
    if plan.sections.len() > 1 && plan.sections.windows(2).all(|w| w[0].energy == w[1].energy) {
        warnings.push("flat energy curve: confirm artistic intent".into());
    }
    if plan.tracks.len() > 1 && plan.tracks.iter().all(|t| t.active_sections.len() == plan.sections.len()) {
        warnings.push("all tracks active throughout: consider intentional texture changes".into());
    }
    Report { valid: errors.is_empty(), errors, warnings }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn plan() -> ArrangementPlan {
        serde_json::from_value(serde_json::json!({
            "version":1,"intent":"quiet piano to strings","key":"C major","bpm":72,
            "meter_num":4,"meter_den":4,"motif":"rising third",
            "sections":[{"id":"verse","start_bar":1,"bars":2,"energy":3,"development":"state","chords":["C","Am"]},
                        {"id":"chorus","start_bar":3,"bars":2,"energy":8,"development":"vary","chords":["F","G"]}],
            "tracks":[{"id":"pno","instrument":"piano","role":"harmony","low":48,"high":84,"active_sections":["verse","chorus"]},
                      {"id":"vln","instrument":"violin","role":"countermelody","low":55,"high":96,"active_sections":["chorus"]}]
        })).unwrap()
    }
    #[test] fn accepts_valid_plan() { let r=validate(&plan()); assert!(r.valid); assert!(r.warnings.is_empty()); }
    #[test] fn rejects_gap_and_wrong_chord_count() { let mut p=plan(); p.sections[1].start_bar=4; p.sections[0].chords.pop(); assert_eq!(validate(&p).errors.len(),2); }
    #[test] fn rejects_invalid_range_and_unknown_section() { let mut p=plan(); p.tracks[0].high=128; p.tracks[1].active_sections.push("missing".into()); assert!(!validate(&p).valid); }
    #[test] fn rejects_duplicates_and_overflow() { let mut p=plan(); p.sections[1].id="verse".into(); p.sections[1].start_bar=u32::MAX; assert!(!validate(&p).valid); }
    #[test] fn warns_without_rejecting_flat_energy() { let mut p=plan(); p.sections[1].energy=3; let r=validate(&p); assert!(r.valid); assert!(!r.warnings.is_empty()); }
    #[test] fn rejects_unknown_fields() { assert!(serde_json::from_value::<ArrangementPlan>(serde_json::json!({"unexpected":true})).is_err()); }
}
