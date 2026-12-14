use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VenueRig {
    pub version: u32,
    pub name: String,
    pub stage: Stage,
    pub profiles: Vec<Profile>,
    pub fixtures: Vec<Fixture>,
    pub groups: Vec<Group>,
    #[serde(default)]
    pub layouts: Vec<Layout2D>,
}

pub fn extract_rig(show: &Show, name: &str) -> VenueRig {
    let rig_name = if name.trim().is_empty() {
        show.name.clone()
    } else {
        name.trim().to_owned()
    };
    VenueRig {
        version: 1,
        name: rig_name,
        stage: show.stage.clone(),
        profiles: show.profiles.clone(),
        fixtures: show.fixtures.clone(),
        groups: show.groups.clone(),
        layouts: show.layouts.clone(),
    }
}

pub fn save_rig(path: &Path, rig: &VenueRig) -> Result<(), String> {
    if rig.version != 1 || rig.profiles.is_empty() {
        return Err("Invalid venue rig version or empty profiles.".into());
    }
    let mut bytes = serde_json::to_vec_pretty(rig).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    crate::files::atomic(path, &bytes)
}

pub fn open_rig(path: &Path) -> Result<VenueRig, String> {
    if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 64 * 1024 * 1024 {
        return Err("The venue rig exceeds the 64 MB file limit.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let rig: VenueRig = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if rig.version != 1 || rig.profiles.is_empty() {
        return Err("Invalid venue rig file.".into());
    }
    let next_id=rig.fixtures.iter().map(|f|f.id).chain(rig.stage.objects.iter().map(|o|o.id))
        .chain(rig.groups.iter().map(|g|g.id)).max().unwrap_or(0).saturating_add(1);
    if next_id>u32::MAX-20000{return Err("Invalid venue ID counter.".into())}
    crate::files::validate(&Show{
        next_id,stage:rig.stage.clone(),profiles:rig.profiles.clone(),fixtures:rig.fixtures.clone(),
        groups:rig.groups.clone(),layouts:rig.layouts.clone(),..Default::default()
    })?;
    Ok(rig)
}

fn fixture_is_pyro(f: &Fixture, profiles: &[Profile]) -> bool {
    hazard_text(&f.name) || profiles.get(f.profile).is_none_or(Profile::is_pyro)
}

fn fixture_category(f: &Fixture, profiles: &[Profile]) -> &'static str {
    if fixture_is_pyro(f, profiles) {
        return "Laser";
    }
    let Some(p) = profiles.get(f.profile) else {
        return "Wash";
    };
    let kind = p.kind.to_ascii_lowercase();
    let name = p.name.to_ascii_lowercase();
    let cells = p.cells();
    let multi_cell = if !cells.is_empty() {
        cells.len() > 1
    } else {
        p.channels.iter().filter(|c| c.as_str() == "red").count() > 1
    };
    if multi_cell || kind.contains("pixel") || name.contains("pixel") || name.contains("bar") {
        "Pixel bar"
    } else if kind.contains("strobe") || name.contains("strobe") || name.contains("blinder") {
        "Strobe"
    } else if kind.contains("beam") || name.contains("beam") {
        "Beam"
    } else if kind.contains("moving") || (p.channels.iter().any(|c| c == "pan") && p.channels.iter().any(|c| c == "tilt")) {
        "Moving head"
    } else if kind.contains("spot") || name.contains("spot") {
        "Spot"
    } else if kind.contains("wash") || name.contains("wash") || name.contains("par") {
        "Wash"
    } else {
        "Wash"
    }
}

fn fallback_categories(cat: &'static str) -> &'static [&'static str] {
    match cat {
        "Beam" => &["Beam", "Moving head", "Spot", "Wash", "Pixel bar", "Strobe"],
        "Moving head" => &["Moving head", "Beam", "Spot", "Wash", "Pixel bar", "Strobe"],
        "Spot" => &["Spot", "Moving head", "Beam", "Wash", "Strobe", "Pixel bar"],
        "Wash" => &["Wash", "Pixel bar", "Moving head", "Spot", "Beam", "Strobe"],
        "Pixel bar" => &["Pixel bar", "Wash", "Moving head", "Spot", "Beam", "Strobe"],
        "Strobe" => &["Strobe", "Spot", "Wash", "Beam", "Moving head", "Pixel bar"],
        "Laser" => &["Laser"],
        _ => &["Wash", "Moving head", "Beam", "Spot", "Pixel bar", "Strobe"],
    }
}

fn sort_ids_lr(ids: &mut Vec<u32>, by_id: &BTreeMap<u32, &Fixture>) {
    ids.sort_by(|a, b| {
        let fa = by_id.get(a);
        let fb = by_id.get(b);
        match (fa, fb) {
            (Some(fa), Some(fb)) => fa.pos.x.total_cmp(&fb.pos.x).then(fa.pos.z.total_cmp(&fb.pos.z)).then(a.cmp(b)),
            _ => a.cmp(b),
        }
    });
}

fn norm_t(index: usize, len: usize) -> f32 {
    if len <= 1 {
        0.5
    } else {
        index as f32 / (len - 1) as f32
    }
}

fn pick_by_t(pool: &[u32], t: f32) -> Option<u32> {
    if pool.is_empty() {
        return None;
    }
    let idx = ((t.clamp(0.0, 1.0) * (pool.len() - 1) as f32).round() as usize).min(pool.len() - 1);
    Some(pool[idx])
}

fn clamp_program_for_profile(mut p: Program, profile: Option<&Profile>) -> Program {
    if let Some(prof) = profile {
        let [pan_lo, pan_hi] = crate::physics::travel(&prof.physics.pan_functions, prof.pan.max(1.0));
        let [tilt_lo, tilt_hi] = crate::physics::travel(&prof.physics.tilt_functions, prof.tilt.max(1.0));
        p.pan = p.pan.clamp(pan_lo.min(pan_hi), pan_lo.max(pan_hi));
        p.tilt = p.tilt.clamp(tilt_lo.min(tilt_hi), tilt_lo.max(tilt_hi));
    }
    p
}

fn normalize_name(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

pub fn adapt_show_to_rig(show: &mut Show, mut rig: VenueRig) -> String {
    // Prevent ID collisions with existing scenes/presets/groups so files::validate always succeeds.
    let mut reserved: BTreeSet<u32> = BTreeSet::new();
    for sc in &show.scenes {
        reserved.insert(sc.id);
    }
    for pr in &show.presets {
        reserved.insert(pr.id);
    }
    let mut max_id = reserved.iter().copied().max().unwrap_or(0);
    for f in &rig.fixtures {
        max_id = max_id.max(f.id);
    }
    for o in &rig.stage.objects {
        max_id = max_id.max(o.id);
    }
    for g in &rig.groups {
        max_id = max_id.max(g.id);
    }
    fn next_unique_id(reserved: &mut BTreeSet<u32>, max_id: &mut u32) -> u32 {
        *max_id = max_id.saturating_add(1).max(1);
        while !reserved.insert(*max_id) {
            *max_id = max_id.saturating_add(1);
        }
        *max_id
    }

    let mut fixture_id_remap: BTreeMap<u32, u32> = BTreeMap::new();
    for f in &mut rig.fixtures {
        if f.id == 0 || !reserved.insert(f.id) {
            let old = f.id;
            let fresh = next_unique_id(&mut reserved, &mut max_id);
            f.id = fresh;
            fixture_id_remap.insert(old, fresh);
        }
    }
    if !fixture_id_remap.is_empty() {
        for g in &mut rig.groups {
            for id in &mut g.fixtures {
                if let Some(&fresh) = fixture_id_remap.get(id) {
                    *id = fresh;
                }
            }
        }
        for layout in &mut rig.layouts {
            let new_pos: BTreeMap<u32, [f32; 2]> = layout
                .positions
                .iter()
                .map(|(k, &v)| (*fixture_id_remap.get(k).unwrap_or(k), v))
                .collect();
            let new_grid: BTreeMap<u32, [i32; 2]> = layout
                .grid
                .iter()
                .map(|(k, &v)| (*fixture_id_remap.get(k).unwrap_or(k), v))
                .collect();
            layout.positions = new_pos;
            layout.grid = new_grid;
        }
    }
    for o in &mut rig.stage.objects {
        if o.id == 0 || !reserved.insert(o.id) {
            o.id = next_unique_id(&mut reserved, &mut max_id);
        }
    }

    // Build old fixture indexes (sorted left-to-right) by UUID+break, group, and category.
    let old_by_id: BTreeMap<u32, &Fixture> = show.fixtures.iter().map(|f| (f.id, f)).collect();
    let old_pyro: BTreeSet<u32> = show
        .fixtures
        .iter()
        .filter(|f| show.is_pyro(f))
        .map(|f| f.id)
        .collect();
    let mut old_by_uuid_break: BTreeMap<(&str, u16), u32> = BTreeMap::new();
    let mut old_uuid_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for f in &show.fixtures {
        if !f.mvr_uuid.is_empty() {
            let br = show.profiles.get(f.profile).map_or(0, |p| p.dmx_break);
            old_by_uuid_break.entry((f.mvr_uuid.as_str(), br)).or_insert(f.id);
            *old_uuid_counts.entry(f.mvr_uuid.as_str()).or_insert(0) += 1;
        }
    }

    let mut old_by_cat: BTreeMap<&'static str, Vec<u32>> = BTreeMap::new();
    for f in &show.fixtures {
        let cat = fixture_category(f, &show.profiles);
        old_by_cat.entry(cat).or_default().push(f.id);
    }
    for ids in old_by_cat.values_mut() {
        sort_ids_lr(ids, &old_by_id);
    }

    let old_groups_lr: Vec<(String, Vec<u32>)> = show
        .groups
        .iter()
        .map(|g| {
            let mut ids: Vec<u32> = g
                .fixtures
                .iter()
                .copied()
                .filter(|id| old_by_id.contains_key(id) && !old_pyro.contains(id))
                .collect();
            sort_ids_lr(&mut ids, &old_by_id);
            (normalize_name(&g.name), ids)
        })
        .collect();

    // Build new fixture indexes by group and category.
    let new_by_id: BTreeMap<u32, &Fixture> = rig.fixtures.iter().map(|f| (f.id, f)).collect();
    let mut new_by_cat: BTreeMap<&'static str, Vec<u32>> = BTreeMap::new();
    for f in &rig.fixtures {
        let cat = fixture_category(f, &rig.profiles);
        new_by_cat.entry(cat).or_default().push(f.id);
    }
    for ids in new_by_cat.values_mut() {
        sort_ids_lr(ids, &new_by_id);
    }

    // Map each new fixture to its best matching old fixture pool + normalized left-to-right t.
    // Tuple: (new_id, is_pyro, matched_old_pool, t_in_new)
    let mut plan: Vec<(u32, bool, Vec<u32>, f32)> = Vec::with_capacity(rig.fixtures.len());
    for nf in &rig.fixtures {
        let nf_pyro = fixture_is_pyro(nf, &rig.profiles);
        let nf_cat = fixture_category(nf, &rig.profiles);

        // 0. Priority-0 exact (mvr_uuid, dmx_break) match (preserving Pyro Safe separation).
        if !nf.mvr_uuid.is_empty() {
            let nf_break = rig.profiles.get(nf.profile).map_or(0, |p| p.dmx_break);
            let uuid_hit = old_by_uuid_break
                .get(&(nf.mvr_uuid.as_str(), nf_break))
                .copied()
                .or_else(|| {
                    if nf_break <= 1 && old_uuid_counts.get(nf.mvr_uuid.as_str()) == Some(&1) {
                        old_by_uuid_break.get(&(nf.mvr_uuid.as_str(), 1 - nf_break)).copied()
                    } else {
                        None
                    }
                });
            if let Some(old_id) = uuid_hit {
                if nf_pyro == old_pyro.contains(&old_id) {
                    plan.push((nf.id, nf_pyro, vec![old_id], 0.5));
                    continue;
                }
            }
        }

        if nf_pyro {
            // Never map non-pyro looks onto pyro fixtures: only allow old pyro fixtures.
            let pyro_pool: Vec<u32> = old_by_cat
                .get("Laser")
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|id| old_pyro.contains(id))
                .collect();
            let new_cat_list = new_by_cat.get("Laser").map(Vec::as_slice).unwrap_or(&[]);
            let idx = new_cat_list.iter().position(|&id| id == nf.id).unwrap_or(0);
            plan.push((nf.id, true, pyro_pool, norm_t(idx, new_cat_list.len())));
            continue;
        }

        // 1. Try matching by group name first.
        let mut matched: Option<(Vec<u32>, f32)> = None;
        for ng in &rig.groups {
            if !ng.fixtures.contains(&nf.id) {
                continue;
            }
            let ng_name = normalize_name(&ng.name);
            if ng_name.is_empty() {
                continue;
            }
            let found_old = old_groups_lr
                .iter()
                .find(|(on, ids)| !ids.is_empty() && *on == ng_name)
                .or_else(|| {
                    old_groups_lr
                        .iter()
                        .find(|(on, ids)| !ids.is_empty() && !on.is_empty() && (on.contains(&ng_name) || ng_name.contains(on.as_str())))
                });
            if let Some((_, old_ids)) = found_old {
                let mut ng_ids: Vec<u32> = ng
                    .fixtures
                    .iter()
                    .copied()
                    .filter(|id| new_by_id.get(id).is_some_and(|f| !fixture_is_pyro(f, &rig.profiles)))
                    .collect();
                sort_ids_lr(&mut ng_ids, &new_by_id);
                let idx = ng_ids.iter().position(|&id| id == nf.id).unwrap_or(0);
                matched = Some((old_ids.clone(), norm_t(idx, ng_ids.len())));
                break;
            }
        }

        // 2. Fallback to category match (with semantic fallback order).
        let (pool, t) = if let Some(m) = matched {
            m
        } else {
            let mut chosen_pool = Vec::new();
            for &cand in fallback_categories(nf_cat) {
                if let Some(ids) = old_by_cat.get(cand) {
                    let non_pyro: Vec<u32> = ids.iter().copied().filter(|id| !old_pyro.contains(id)).collect();
                    if !non_pyro.is_empty() {
                        chosen_pool = non_pyro;
                        break;
                    }
                }
            }
            let new_cat_list = new_by_cat.get(nf_cat).map(Vec::as_slice).unwrap_or(&[]);
            let idx = new_cat_list.iter().position(|&id| id == nf.id).unwrap_or(0);
            (chosen_pool, norm_t(idx, new_cat_list.len()))
        };

        plan.push((nf.id, false, pool, t));
    }

    let remap_looks = |looks: &Looks| -> Looks {
        let mut out = Looks::new();
        if looks.is_empty() {
            return out;
        }
        for (new_id, nf_pyro, pool, t) in &plan {
            if pool.is_empty() {
                continue;
            }
            // Prefer exact t-matched old fixture if it's in `looks`; otherwise check active subset of this pool.
            let direct = pick_by_t(pool, *t).and_then(|old_id| looks.get(&old_id).copied());
            let chosen = direct.or_else(|| {
                let active_in_pool: Vec<u32> = pool.iter().copied().filter(|id| looks.contains_key(id)).collect();
                if active_in_pool.is_empty() {
                    None
                } else if *nf_pyro {
                    pick_by_t(&active_in_pool, *t)
                        .filter(|id| old_pyro.contains(id))
                        .and_then(|id| looks.get(&id).copied())
                } else {
                    pick_by_t(&active_in_pool, *t).and_then(|id| looks.get(&id).copied())
                }
            });
            if let Some(mut prog) = chosen {
                if *nf_pyro && direct.is_none() {
                    continue;
                }
                let prof = new_by_id.get(new_id).and_then(|f| rig.profiles.get(f.profile));
                prog = clamp_program_for_profile(prog, prof);
                out.insert(*new_id, prog);
            }
        }
        out
    };

    let mut scenes_remapped = 0usize;
    for sc in &mut show.scenes {
        let had = !sc.looks.is_empty() || sc.chase.steps.iter().any(|st| !st.looks.is_empty());
        sc.looks = remap_looks(&sc.looks);
        for st in &mut sc.chase.steps {
            st.looks = remap_looks(&st.looks);
        }
        if had {
            scenes_remapped += 1;
        }
    }

    let mut presets_remapped = 0usize;
    for pr in &mut show.presets {
        let had = !pr.looks.is_empty();
        pr.looks = remap_looks(&pr.looks);
        if had {
            presets_remapped += 1;
        }
    }

    show.programmer = remap_looks(&show.programmer);

    let rig_name = rig.name.clone();
    let new_count = rig.fixtures.len();
    show.stage = rig.stage;
    show.profiles = rig.profiles;
    show.fixtures = rig.fixtures;
    show.groups = rig.groups;
    show.layouts = rig.layouts;

    // Recalculate next_id strictly above every existing id.
    let mut highest = 0u32;
    for f in &show.fixtures {
        highest = highest.max(f.id);
    }
    for o in &show.stage.objects {
        highest = highest.max(o.id);
    }
    for sc in &show.scenes {
        highest = highest.max(sc.id);
    }
    for pr in &show.presets {
        highest = highest.max(pr.id);
    }
    for g in &show.groups {
        highest = highest.max(g.id);
    }
    show.next_id = highest.saturating_add(1).max(1);
    show.ensure_group_ids();

    format!(
        "Adapted show to '{}' ({} fixtures, {} scenes, {} presets remapped).",
        rig_name, new_count, scenes_remapped, presets_remapped
    )
}

pub fn adapt_new_fixtures_into_group(show: &mut Show, group_idx: usize, new_ids: &[u32]) -> usize {
    if group_idx >= show.groups.len() || new_ids.is_empty() {
        return 0;
    }
    let valid_ids: BTreeSet<u32> = show.fixtures.iter().map(|f| f.id).collect();
    let existing_before: Vec<u32> = show.groups[group_idx]
        .fixtures
        .iter()
        .copied()
        .filter(|id| valid_ids.contains(id))
        .collect();

    let mut added: Vec<u32> = Vec::new();
    for &id in new_ids {
        if valid_ids.contains(&id) && !show.groups[group_idx].fixtures.contains(&id) {
            show.groups[group_idx].fixtures.push(id);
            added.push(id);
        }
    }
    if added.is_empty() || existing_before.is_empty() {
        return 0;
    }

    let by_id: BTreeMap<u32, &Fixture> = show.fixtures.iter().map(|f| (f.id, f)).collect();
    let pyro_ids: BTreeSet<u32> = show
        .fixtures
        .iter()
        .filter(|f| show.is_pyro(f))
        .map(|f| f.id)
        .collect();

    let mut existing_lr = existing_before;
    sort_ids_lr(&mut existing_lr, &by_id);

    let mut all_lr: Vec<u32> = show.groups[group_idx].fixtures.clone();
    sort_ids_lr(&mut all_lr, &by_id);

    let new_positions: Vec<(u32, f32, bool)> = added
        .iter()
        .map(|&id| {
            let idx = all_lr.iter().position(|&x| x == id).unwrap_or(0);
            (id, norm_t(idx, all_lr.len()), pyro_ids.contains(&id))
        })
        .collect();

    let profile_bounds: BTreeMap<u32, ([f32; 2], [f32; 2])> = show
        .fixtures
        .iter()
        .filter_map(|f| {
            show.profiles.get(f.profile).map(|p| {
                (
                    f.id,
                    (
                        crate::physics::travel(&p.physics.pan_functions, p.pan.max(1.0)),
                        crate::physics::travel(&p.physics.tilt_functions, p.tilt.max(1.0)),
                    ),
                )
            })
        })
        .collect();

    let redistribute = |looks: &mut Looks| -> bool {
        let present: Vec<u32> = existing_lr
            .iter()
            .copied()
            .filter(|id| looks.contains_key(id))
            .collect();
        if present.is_empty() {
            return false;
        }
        let non_pyro_present: Vec<u32> = present
            .iter()
            .copied()
            .filter(|id| !pyro_ids.contains(id))
            .collect();
        let pyro_present: Vec<u32> = present
            .iter()
            .copied()
            .filter(|id| pyro_ids.contains(id))
            .collect();

        let mut changed = false;
        for &(nid, t, is_pyro) in &new_positions {
            if looks.contains_key(&nid) {
                continue;
            }
            // Never copy non-pyro looks onto pyro fixtures.
            let pool = if is_pyro { &pyro_present } else { &non_pyro_present };
            if let Some(src_id) = pick_by_t(pool, t) {
                if let Some(&src_prog) = looks.get(&src_id) {
                    let mut prog = src_prog;
                    prog.fx_slot = None;
                    if let Some(&([pan_lo, pan_hi], [tilt_lo, tilt_hi])) = profile_bounds.get(&nid) {
                        prog.pan = prog.pan.clamp(pan_lo.min(pan_hi), pan_lo.max(pan_hi));
                        prog.tilt = prog.tilt.clamp(tilt_lo.min(tilt_hi), tilt_lo.max(tilt_hi));
                    }
                    looks.insert(nid, prog);
                    changed = true;
                }
            }
        }
        changed
    };

    let mut updated = 0usize;
    for sc in &mut show.scenes {
        let mut sc_changed = redistribute(&mut sc.looks);
        for st in &mut sc.chase.steps {
            if redistribute(&mut st.looks) {
                sc_changed = true;
            }
        }
        if sc_changed {
            updated += 1;
        }
    }
    for pr in &mut show.presets {
        if redistribute(&mut pr.looks) {
            updated += 1;
        }
    }
    if redistribute(&mut show.programmer) {
        updated += 1;
    }
    updated
}

#[cfg(test)]
mod venue_rig_extension_tests {
    use super::*;

    #[test]
    fn category_uses_geometry_cells_and_clamp_uses_asymmetric_travel() {
        let mut p = Profile::new("White Tube", "Wash", "dimmer white dimmer white");
        p.cells = vec![
            GeometryCell { name: "C1".into(), order: 0, ..Default::default() },
            GeometryCell { name: "C2".into(), order: 1, ..Default::default() },
        ];
        let mut s = Show::default();
        let pi = s.profiles.len();
        s.profiles.push(p);
        let id = s.patch(pi, "Tube", 1, 1, 1, false).unwrap()[0];
        assert_eq!(fixture_category(s.fixture(id).unwrap(), &s.profiles), "Pixel bar");

        let mut asym = Profile::new("Asym Head", "Spot", "pan tilt dimmer");
        asym.pan = 300.0;
        asym.tilt = 180.0;
        asym.physics.pan_functions = vec![(0, 255, -100.0, 200.0)];
        asym.physics.tilt_functions = vec![(0, 255, -30.0, 150.0)];
        let clamped_hi = clamp_program_for_profile(Program { pan: 250.0, tilt: 170.0, ..Default::default() }, Some(&asym));
        assert!((clamped_hi.pan - 200.0).abs() < 1e-4);
        assert!((clamped_hi.tilt - 150.0).abs() < 1e-4);
        let clamped_lo = clamp_program_for_profile(Program { pan: -140.0, tilt: -80.0, ..Default::default() }, Some(&asym));
        assert!((clamped_lo.pan + 100.0).abs() < 1e-4);
        assert!((clamped_lo.tilt + 30.0).abs() < 1e-4);
    }

    #[test]
    fn adapt_show_prioritizes_mvr_uuid_and_dmx_break_while_enforcing_pyro_safe() {
        let mut show = Show::default();
        let mut p1 = Profile::new("Multi Break 1", "Spot", "dimmer red green blue");
        p1.dmx_break = 1;
        let mut p2 = Profile::new("Multi Break 2", "Spot", "dimmer red green blue");
        p2.dmx_break = 2;
        let pi1 = show.profiles.len();
        show.profiles.push(p1.clone());
        let pi2 = show.profiles.len();
        show.profiles.push(p2.clone());
        let f1 = show.patch(pi1, "Unit A", 1, 1, 1, false).unwrap()[0];
        let f2 = show.patch(pi2, "Unit A Pixels", 1, 10, 1, false).unwrap()[0];
        show.fixtures.iter_mut().find(|f| f.id == f1).unwrap().mvr_uuid = "uuid-multi".into();
        show.fixtures.iter_mut().find(|f| f.id == f2).unwrap().mvr_uuid = "uuid-multi".into();

        let mut looks = Looks::new();
        looks.insert(f1, Program { rgb: [255, 0, 0], dim: 0.9, ..Default::default() });
        looks.insert(f2, Program { rgb: [0, 0, 255], dim: 0.4, ..Default::default() });
        let sc_id = show.id();
        show.scenes.push(Scene { id: sc_id, name: "Look".into(), looks, ..Default::default() });

        // Build target rig with swapped positions and a pyro fixture sharing a non-pyro UUID.
        let mut rig_show = Show::default();
        let r1 = rig_show.profiles.len();
        rig_show.profiles.push(p1);
        let r2 = rig_show.profiles.len();
        rig_show.profiles.push(p2);
        let rp = rig_show.profiles.len();
        rig_show.profiles.push(Profile::new("Flame Jet", "Flame machine", "dimmer arm"));
        let nf2 = rig_show.patch(r2, "Moved Pixels", 2, 1, 1, false).unwrap()[0];
        let nf1 = rig_show.patch(r1, "Moved Main", 2, 10, 1, false).unwrap()[0];
        let npyro = rig_show.patch(rp, "Pyro", 2, 20, 1, false).unwrap()[0];
        rig_show.fixtures.iter_mut().find(|f| f.id == nf1).unwrap().mvr_uuid = "uuid-multi".into();
        rig_show.fixtures.iter_mut().find(|f| f.id == nf2).unwrap().mvr_uuid = "uuid-multi".into();
        rig_show.fixtures.iter_mut().find(|f| f.id == npyro).unwrap().mvr_uuid = "uuid-multi".into();
        let rig = extract_rig(&rig_show, "Target Rig");

        let _ = adapt_show_to_rig(&mut show, rig);
        let sc = show.scenes.iter().find(|s| s.id == sc_id).unwrap();
        let out_main = show.fixtures.iter().find(|f| f.name == "Moved Main 01").unwrap();
        let out_pix = show.fixtures.iter().find(|f| f.name == "Moved Pixels 01").unwrap();
        let out_pyro = show.fixtures.iter().find(|f| f.name == "Pyro 01").unwrap();
        assert_eq!(sc.looks[&out_main.id].rgb, [255, 0, 0]);
        assert_eq!(sc.looks[&out_pix.id].rgb, [0, 0, 255]);
        assert!(!sc.looks.contains_key(&out_pyro.id));
    }
}
