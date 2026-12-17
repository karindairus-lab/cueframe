//! Spatial rig topology, fixture role classification, capability extraction,
//! 3D clustering, LED UV projection, and cluster-aware aiming.
//!
//! Strictly enforces Lumora's Pyro Safe invariant: any fixture where
//! `show.is_pyro(f) || profile.is_effect() || profile.unverified` is
//! unconditionally excluded from `RigTopology` and counted in `excluded_pyro_count`.

#![allow(dead_code)]

use crate::model::{aim_program, v, Fixture, Layout2D, Profile, Program, Show, V};
use crate::optics::{self, Kind};
use crate::position_presets::PositionPreset;
use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FixtureRole {
    Beam,
    Spot,
    MovingWash,
    StaticWash,
    PixelBar,
    Strobe,
    Blinder,
    Scanner,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MountKind {
    OverheadTruss,
    Floor,
    RingOrArc,
    VerticalTotem,
    SideWing,
    DelayOrCrowd,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FixtureCaps {
    pub has_pan_tilt: bool,
    pub has_rgb: bool,
    pub has_cmy: bool,
    pub has_color_wheel: bool,
    pub has_white: bool,
    pub has_amber: bool,
    pub has_zoom: bool,
    pub has_gobo: bool,
    pub has_prism: bool,
    pub has_frost: bool,
    pub has_strobe_ch: bool,
    pub dimmer_only: bool,
    pub cell_count: usize,
    pub pan_bounds: [f32; 2],
    pub tilt_bounds: [f32; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct FixtureNode {
    pub fixture_id: u32,
    pub fixture_idx: usize,
    pub role: FixtureRole,
    pub caps: FixtureCaps,
    pub cluster_id: usize,
    pub slot_in_cluster: usize,
    pub cluster_len: usize,
    pub u_lr: f32,
    pub u_sym: f32,
    pub u_ring: f32,
    pub u_depth: f32,
    pub u_height: f32,
    pub led_uv: [f32; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct RigCluster {
    pub id: usize,
    pub role: FixtureRole,
    pub mount: MountKind,
    pub label: String,
    pub center: V,
    pub span_x: f32,
    pub span_y: f32,
    pub span_z: f32,
    pub radius: f32,
    pub node_indices: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleRouting {
    pub aerial: Vec<usize>,
    pub wash: Vec<usize>,
    pub pixel: Vec<usize>,
    pub strobe: Vec<usize>,
    pub blinder: Vec<usize>,
    pub tiny_rig: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RigTopology {
    pub nodes: Vec<FixtureNode>,
    pub clusters: Vec<RigCluster>,
    pub routing: RoleRouting,
    pub by_fixture_id: BTreeMap<u32, usize>,
    pub excluded_pyro_count: usize,
    pub has_led_screen: bool,
}

fn intersect_bounds(range: [f32; 2], limit: Option<[f32; 2]>) -> [f32; 2] {
    let (r_lo, r_hi) = if range[0] <= range[1] {
        (range[0], range[1])
    } else {
        (range[1], range[0])
    };
    match limit {
        Some([a, b]) => {
            let (l_lo, l_hi) = if a <= b { (a, b) } else { (b, a) };
            let lo = r_lo.max(l_lo);
            let hi = r_hi.min(l_hi);
            if lo <= hi {
                [lo, hi]
            } else {
                [lo, lo]
            }
        }
        None => [r_lo, r_hi],
    }
}

fn extract_caps(f: &Fixture, pf: &Profile) -> FixtureCaps {
    let has_ch = |name: &str| pf.channels.iter().any(|c| c == name);
    let has_pan_tilt = has_ch("pan") || has_ch("tilt");
    let has_rgb = has_ch("red") || has_ch("green") || has_ch("blue");
    let has_cmy = has_ch("cyan")
        || has_ch("magenta")
        || has_ch("yellow")
        || has_ch("colorsub_c");
    let has_color_wheel = has_ch("colorWheel") || !pf.wheel.is_empty();
    let has_white = has_ch("white");
    let has_amber = has_ch("amber");
    let has_zoom = has_ch("zoom");
    let has_gobo = has_ch("gobo") || !pf.gobos.is_empty();
    let has_prism = has_ch("prism") || !pf.prism_on.is_empty();
    let has_frost = has_ch("frost") || pf.frost_range.is_some();
    let has_strobe_ch = has_ch("strobe")
        || has_ch("shutter")
        || has_ch("shutter1")
        || has_ch("shutter1strobe");
    let dimmer_only = has_ch("dimmer")
        && !has_pan_tilt
        && !has_rgb
        && !has_cmy
        && !has_color_wheel
        && !has_white
        && !has_amber
        && !has_zoom
        && !has_gobo
        && !has_prism
        && !has_frost
        && !has_strobe_ch;

    let red_count = pf.channels.iter().filter(|c| c.as_str() == "red").count();
    let geom_cells = pf.cells().len();
    let cell_count = geom_cells.max(red_count).max(1);

    let (pan_bounds, tilt_bounds) = if has_pan_tilt {
        let pan_trav = crate::physics::travel(&pf.physics.pan_functions, pf.pan.max(1.0));
        let tilt_trav = crate::physics::travel(&pf.physics.tilt_functions, pf.tilt.max(1.0));
        (
            intersect_bounds(pan_trav, f.pan_limit),
            intersect_bounds(tilt_trav, f.tilt_limit),
        )
    } else {
        ([0.0, 0.0], [0.0, 0.0])
    };

    FixtureCaps {
        has_pan_tilt,
        has_rgb,
        has_cmy,
        has_color_wheel,
        has_white,
        has_amber,
        has_zoom,
        has_gobo,
        has_prism,
        has_frost,
        has_strobe_ch,
        dimmer_only,
        cell_count,
        pan_bounds,
        tilt_bounds,
    }
}

fn classify_role(pf: &Profile, caps: &FixtureCaps) -> FixtureRole {
    let kind_lc = pf.kind.to_ascii_lowercase();
    let name_lc = pf.name.to_ascii_lowercase();
    let opt_kind = optics::kind(pf);

    if opt_kind == Kind::Scanner
        || kind_lc.contains("scanner")
        || name_lc.contains("scanner")
    {
        return FixtureRole::Scanner;
    }

    if name_lc.contains("blinder")
        || name_lc.contains("brute")
        || kind_lc.contains("blinder")
        || kind_lc.contains("brute")
    {
        return FixtureRole::Blinder;
    }

    if name_lc.contains("strobe")
        || kind_lc.contains("strobe")
        || (!caps.has_pan_tilt
            && caps.has_strobe_ch
            && !caps.has_rgb
            && !caps.has_cmy
            && !caps.has_color_wheel
            && !caps.has_white
            && !caps.has_amber)
    {
        return FixtureRole::Strobe;
    }

    if kind_lc.contains("pixel")
        || kind_lc.contains("bar")
        || name_lc.contains("pixel")
        || name_lc.contains("bar")
        || name_lc.contains("tube")
        || (!caps.has_pan_tilt && caps.cell_count > 1)
    {
        return FixtureRole::PixelBar;
    }

    if opt_kind == Kind::Beam
        || kind_lc.contains("beam")
        || name_lc.contains("beam")
        || (caps.has_pan_tilt
            && pf.beam_angle_deg > 0.0
            && pf.beam_angle_deg <= 6.0
            && !name_lc.contains("spot")
            && !name_lc.contains("wash"))
    {
        return FixtureRole::Beam;
    }

    if kind_lc.contains("profile")
        || name_lc.contains("spot")
        || name_lc.contains("profile")
        || (caps.has_pan_tilt
            && (caps.has_gobo || caps.has_prism)
            && !name_lc.contains("wash"))
    {
        return FixtureRole::Spot;
    }

    if caps.has_pan_tilt {
        FixtureRole::MovingWash
    } else {
        FixtureRole::StaticWash
    }
}

fn compute_led_uv(pos: V, show: &Show, fallback_u: f32, fallback_v: f32) -> [f32; 2] {
    let mut best: Option<(f32, &crate::model::Object)> = None;
    for obj in &show.stage.objects {
        if matches!(
            obj.kind.as_str(),
            "LED wall" | "LED floor" | "LED dance floor"
        ) {
            let d = (pos - obj.pos).len();
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, obj));
            }
        }
    }
    let Some((_, obj)) = best else {
        return [fallback_u.clamp(0.0, 1.0), fallback_v.clamp(0.0, 1.0)];
    };
    let local = (pos - obj.pos).unrotate(obj.rot);
    let w = obj.size.x.abs().max(0.1);
    let u = (local.x / w + 0.5).clamp(0.0, 1.0);
    let v_coord = if obj.kind == "LED wall" {
        let h = obj.size.y.abs().max(0.1);
        (1.0 - (local.y / h + 0.5)).clamp(0.0, 1.0)
    } else {
        let d = obj.size.z.abs().max(0.1);
        (local.z / d + 0.5).clamp(0.0, 1.0)
    };
    [u, v_coord]
}

fn is_ring_or_arc(points: &[V]) -> Option<(f32, f32, f32)> {
    let n = points.len();
    if n < 6 {
        return None;
    }
    let cx = points.iter().map(|p| p.x).sum::<f32>() / n as f32;
    let cz = points.iter().map(|p| p.z).sum::<f32>() / n as f32;
    let radii: Vec<f32> = points
        .iter()
        .map(|p| (p.x - cx).hypot(p.z - cz))
        .collect();
    let mean_r = radii.iter().sum::<f32>() / n as f32;
    if mean_r < 0.25 {
        return None;
    }
    let var = radii
        .iter()
        .map(|r| {
            let d = r - mean_r;
            d * d
        })
        .sum::<f32>()
        / n as f32;
    let std_r = var.sqrt();
    if std_r / mean_r >= 0.16 {
        return None;
    }
    let mut angles: Vec<f32> = points
        .iter()
        .map(|p| (p.z - cz).atan2(p.x - cx).rem_euclid(TAU))
        .collect();
    angles.sort_by(|a, b| a.total_cmp(b));
    let mut max_gap = (angles[0] + TAU) - angles[n - 1];
    for i in 1..n {
        let gap = angles[i] - angles[i - 1];
        if gap > max_gap {
            max_gap = gap;
        }
    }
    let span = TAU - max_gap;
    if span >= PI - 1e-3 {
        Some((cx, cz, mean_r))
    } else {
        None
    }
}

fn span_xyz(points: &[V]) -> (V, f32, f32, f32, f32) {
    if points.is_empty() {
        return (V::default(), 0.0, 0.0, 0.0, 0.0);
    }
    let n = points.len() as f32;
    let mut min_v = points[0];
    let mut max_v = points[0];
    let mut sum = V::default();
    for &p in points {
        min_v.x = min_v.x.min(p.x);
        min_v.y = min_v.y.min(p.y);
        min_v.z = min_v.z.min(p.z);
        max_v.x = max_v.x.max(p.x);
        max_v.y = max_v.y.max(p.y);
        max_v.z = max_v.z.max(p.z);
        sum = sum + p;
    }
    let center = sum * (1.0 / n);
    let sx = max_v.x - min_v.x;
    let sy = max_v.y - min_v.y;
    let sz = max_v.z - min_v.z;
    let radius = points
        .iter()
        .map(|&p| (p.x - center.x).hypot(p.z - center.z))
        .fold(0.0_f32, f32::max);
    (center, sx, sy, sz, radius)
}

/// Split a set of fixture indices into connected components in XZ within `max_dist`.
fn split_xz_components(indices: &[usize], fixtures: &[Fixture], max_dist: f32) -> Vec<Vec<usize>> {
    if indices.is_empty() {
        return vec![];
    }
    let mut visited = vec![false; indices.len()];
    let mut comps = Vec::new();
    for start in 0..indices.len() {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        let mut queue = vec![start];
        let mut comp = Vec::new();
        while let Some(cur) = queue.pop() {
            comp.push(indices[cur]);
            let pc = fixtures[indices[cur]].pos;
            for nxt in 0..indices.len() {
                if !visited[nxt] {
                    let pn = fixtures[indices[nxt]].pos;
                    if (pn.x - pc.x).hypot(pn.z - pc.z) <= max_dist {
                        visited[nxt] = true;
                        queue.push(nxt);
                    }
                }
            }
        }
        comps.push(comp);
    }
    comps
}

/// Group indices by 1D coordinate tolerance after sorting by that coordinate.
fn group_by_1d<F: Fn(usize) -> f32>(indices: &[usize], coord: F, tol: f32) -> Vec<Vec<usize>> {
    if indices.is_empty() {
        return vec![];
    }
    let mut sorted = indices.to_vec();
    sorted.sort_by(|&a, &b| coord(a).total_cmp(&coord(b)));
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut current = vec![sorted[0]];
    let mut anchor = coord(sorted[0]);
    for &idx in &sorted[1..] {
        let c = coord(idx);
        if (c - anchor).abs() <= tol {
            current.push(idx);
        } else {
            groups.push(current);
            current = vec![idx];
            anchor = c;
        }
    }
    groups.push(current);
    groups
}

fn extract_vertical_totems(
    indices: &[usize],
    fixtures: &[Fixture],
) -> (Vec<Vec<usize>>, Vec<usize>) {
    if indices.len() < 3 {
        return (vec![], indices.to_vec());
    }
    // Group by XZ proximity (within 1.0m)
    let mut used = vec![false; indices.len()];
    let mut totems = Vec::new();
    let mut rest = Vec::new();
    for i in 0..indices.len() {
        if used[i] {
            continue;
        }
        let pi = fixtures[indices[i]].pos;
        let mut col = vec![indices[i]];
        let mut col_pos = vec![i];
        for j in (i + 1)..indices.len() {
            if used[j] {
                continue;
            }
            let pj = fixtures[indices[j]].pos;
            if (pj.x - pi.x).hypot(pj.z - pi.z) <= 1.0 {
                col.push(indices[j]);
                col_pos.push(j);
            }
        }
        let pts: Vec<V> = col.iter().map(|&fi| fixtures[fi].pos).collect();
        let (_, sx, sy, sz, _) = span_xyz(&pts);
        if col.len() >= 3 && sy > 0.5 && sy > 1.8 * sx.max(sz) {
            for p in col_pos {
                used[p] = true;
            }
            totems.push(col);
        }
    }
    for (i, &fi) in indices.iter().enumerate() {
        if !used[i] {
            rest.push(fi);
        }
    }
    (totems, rest)
}

fn sort_cluster_members(
    members: &mut [usize],
    mount: MountKind,
    center: V,
    fixtures: &[Fixture],
    layout: Option<&Layout2D>,
) {
    match mount {
        MountKind::RingOrArc => {
            members.sort_by(|&a, &b| {
                let pa = fixtures[a].pos;
                let pb = fixtures[b].pos;
                let aa = (pa.z - center.z).atan2(pa.x - center.x).rem_euclid(TAU);
                let ab = (pb.z - center.z).atan2(pb.x - center.x).rem_euclid(TAU);
                aa.total_cmp(&ab)
                    .then_with(|| fixtures[a].id.cmp(&fixtures[b].id))
            });
        }
        MountKind::VerticalTotem => {
            members.sort_by(|&a, &b| {
                fixtures[a]
                    .pos
                    .y
                    .total_cmp(&fixtures[b].pos.y)
                    .then_with(|| fixtures[a].id.cmp(&fixtures[b].id))
            });
        }
        _ => {
            members.sort_by(|&a, &b| {
                let fa = &fixtures[a];
                let fb = &fixtures[b];
                if let Some(lay) = layout {
                    if let (Some(pa), Some(pb)) =
                        (lay.positions.get(&fa.id), lay.positions.get(&fb.id))
                    {
                        return pa[0]
                            .total_cmp(&pb[0])
                            .then_with(|| pa[1].total_cmp(&pb[1]))
                            .then_with(|| fa.id.cmp(&fb.id));
                    }
                    if let (Some(ga), Some(gb)) = (lay.grid.get(&fa.id), lay.grid.get(&fb.id)) {
                        return ga[0]
                            .cmp(&gb[0])
                            .then_with(|| ga[1].cmp(&gb[1]))
                            .then_with(|| fa.id.cmp(&fb.id));
                    }
                }
                fa.pos
                    .x
                    .total_cmp(&fb.pos.x)
                    .then_with(|| fa.pos.z.total_cmp(&fb.pos.z))
                    .then_with(|| fa.id.cmp(&fb.id))
            });
        }
    }
}

fn role_label(role: FixtureRole) -> &'static str {
    match role {
        FixtureRole::Beam => "Beam",
        FixtureRole::Spot => "Spot",
        FixtureRole::MovingWash => "MovingWash",
        FixtureRole::StaticWash => "StaticWash",
        FixtureRole::PixelBar => "PixelBar",
        FixtureRole::Strobe => "Strobe",
        FixtureRole::Blinder => "Blinder",
        FixtureRole::Scanner => "Scanner",
    }
}

fn mount_label(mount: MountKind) -> &'static str {
    match mount {
        MountKind::OverheadTruss => "Truss",
        MountKind::Floor => "Floor",
        MountKind::RingOrArc => "Ring",
        MountKind::VerticalTotem => "Totem",
        MountKind::SideWing => "Wing",
        MountKind::DelayOrCrowd => "Delay",
    }
}

impl RigTopology {
    pub fn build(show: &Show, active_layout: usize) -> Self {
        Self::analyze(show, active_layout, &BTreeSet::new())
    }

    pub fn analyze(show: &Show, active_layout: usize, allowed_groups: &BTreeSet<u32>) -> Self {
        let allowed_fixture_ids: Option<BTreeSet<u32>> = if allowed_groups.is_empty() {
            None
        } else {
            let mut ids = BTreeSet::new();
            for g in &show.groups {
                if allowed_groups.contains(&g.id) {
                    ids.extend(g.fixtures.iter().copied());
                }
            }
            Some(ids)
        };

        let mut excluded_pyro_count = 0usize;
        let mut safe_items: Vec<(usize, FixtureRole, FixtureCaps)> = Vec::new();

        for (idx, f) in show.fixtures.iter().enumerate() {
            let Some(pf) = show.profiles.get(f.profile) else {
                excluded_pyro_count += 1;
                continue;
            };
            if show.is_pyro(f) || pf.is_effect() || pf.unverified {
                excluded_pyro_count += 1;
                continue;
            }
            if let Some(ref allowed) = allowed_fixture_ids {
                if !allowed.contains(&f.id) {
                    continue;
                }
            }
            let caps = extract_caps(f, pf);
            let role = classify_role(pf, &caps);
            safe_items.push((idx, role, caps));
        }

        let has_led_screen = show.stage.objects.iter().any(|o| {
            matches!(
                o.kind.as_str(),
                "LED wall" | "LED floor" | "LED dance floor"
            )
        });

        let (min_y, max_y, min_z, max_z) = if safe_items.is_empty() {
            (0.0, 1.0, 0.0, 1.0)
        } else {
            let mut my0 = f32::INFINITY;
            let mut my1 = f32::NEG_INFINITY;
            let mut mz0 = f32::INFINITY;
            let mut mz1 = f32::NEG_INFINITY;
            for &(idx, _, _) in &safe_items {
                let p = show.fixtures[idx].pos;
                my0 = my0.min(p.y);
                my1 = my1.max(p.y);
                mz0 = mz0.min(p.z);
                mz1 = mz1.max(p.z);
            }
            (my0, my1, mz0, mz1)
        };

        // Group safe fixture indices by role
        let mut by_role: BTreeMap<FixtureRole, Vec<usize>> = BTreeMap::new();
        let mut caps_by_fidx: BTreeMap<usize, FixtureCaps> = BTreeMap::new();
        for (fidx, role, caps) in safe_items {
            by_role.entry(role).or_default().push(fidx);
            caps_by_fidx.insert(fidx, caps);
        }

        let tol_z = (show.stage.depth * 0.12).clamp(1.2, 4.5);
        let tol_y = 2.0_f32;
        let wing_x = show.stage.width * 0.52;
        let delay_z = show.stage.depth * 0.65;
        let layout = show.layouts.get(active_layout);

        let mut clusters: Vec<RigCluster> = Vec::new();
        let mut nodes: Vec<FixtureNode> = Vec::new();
        let mut by_fixture_id: BTreeMap<u32, usize> = BTreeMap::new();

        for (role, fidxs) in by_role {
            let mut raw_clusters: Vec<(MountKind, Vec<usize>)> = Vec::new();
            let (totems, remaining) = extract_vertical_totems(&fidxs, &show.fixtures);
            for t in totems {
                raw_clusters.push((MountKind::VerticalTotem, t));
            }

            let mut floor_bucket = Vec::new();
            let mut delay_bucket = Vec::new();
            let mut wing_l_bucket = Vec::new();
            let mut wing_r_bucket = Vec::new();
            let mut overhead_bucket = Vec::new();

            for &fi in &remaining {
                let f = &show.fixtures[fi];
                if PositionPreset::is_floor_mounted(f, &show.stage) {
                    floor_bucket.push(fi);
                } else if f.pos.z > delay_z {
                    delay_bucket.push(fi);
                } else if f.pos.x.abs() > wing_x {
                    if f.pos.x < 0.0 {
                        wing_l_bucket.push(fi);
                    } else {
                        wing_r_bucket.push(fi);
                    }
                } else {
                    overhead_bucket.push(fi);
                }
            }

            // 1. Floor bucket: group by Z band
            for g in group_by_1d(&floor_bucket, |fi| show.fixtures[fi].pos.z, tol_z) {
                let pts: Vec<V> = g.iter().map(|&fi| show.fixtures[fi].pos).collect();
                let (_, sx, sy, sz, _) = span_xyz(&pts);
                let mount = if g.len() >= 2 && sy > 0.5 && sy > 1.8 * sx.max(sz) {
                    MountKind::VerticalTotem
                } else {
                    MountKind::Floor
                };
                raw_clusters.push((mount, g));
            }

            // 2. DelayOrCrowd bucket: group by Z band
            for g in group_by_1d(&delay_bucket, |fi| show.fixtures[fi].pos.z, tol_z) {
                raw_clusters.push((MountKind::DelayOrCrowd, g));
            }

            // 3. SideWing L/R buckets: group by Y band
            for bucket in [wing_l_bucket, wing_r_bucket] {
                for g in group_by_1d(&bucket, |fi| show.fixtures[fi].pos.y, tol_y) {
                    let pts: Vec<V> = g.iter().map(|&fi| show.fixtures[fi].pos).collect();
                    let (_, sx, sy, sz, _) = span_xyz(&pts);
                    let mount = if g.len() >= 2 && sy > 0.5 && sy > 1.8 * sx.max(sz) {
                        MountKind::VerticalTotem
                    } else {
                        MountKind::SideWing
                    };
                    raw_clusters.push((mount, g));
                }
            }

            // 4. Overhead bucket: group by Y band, isolate XZ components for RingOrArc, else Z band
            for y_band in group_by_1d(&overhead_bucket, |fi| show.fixtures[fi].pos.y, tol_y) {
                let comp_dist = (show.stage.width * 0.12).clamp(3.0, 8.0);
                let mut non_ring = Vec::new();
                for comp in split_xz_components(&y_band, &show.fixtures, comp_dist) {
                    let c_pts: Vec<V> = comp.iter().map(|&fi| show.fixtures[fi].pos).collect();
                    if is_ring_or_arc(&c_pts).is_some() {
                        raw_clusters.push((MountKind::RingOrArc, comp));
                    } else {
                        non_ring.extend(comp);
                    }
                }
                for z_band in group_by_1d(&non_ring, |fi| show.fixtures[fi].pos.z, tol_z) {
                    let z_pts: Vec<V> = z_band.iter().map(|&fi| show.fixtures[fi].pos).collect();
                    let (_, sx, sy, sz, _) = span_xyz(&z_pts);
                    let mount = if is_ring_or_arc(&z_pts).is_some() {
                        MountKind::RingOrArc
                    } else if z_band.len() >= 2 && sy > 0.5 && sy > 1.8 * sx.max(sz) {
                        MountKind::VerticalTotem
                    } else {
                        MountKind::OverheadTruss
                    };
                    raw_clusters.push((mount, z_band));
                }
            }

            // Materialize RigCluster and FixtureNode entries
            for (c_num, (mount, mut members)) in raw_clusters.into_iter().enumerate() {
                let pts: Vec<V> = members.iter().map(|&fi| show.fixtures[fi].pos).collect();
                let (center, span_x, span_y, span_z, radius) = span_xyz(&pts);
                sort_cluster_members(&mut members, mount, center, &show.fixtures, layout);

                let cluster_id = clusters.len();
                let cluster_len = members.len();
                let mut node_indices = Vec::with_capacity(cluster_len);

                for (slot, &fi) in members.iter().enumerate() {
                    let f = &show.fixtures[fi];
                    let caps = caps_by_fidx.remove(&fi).expect("caps present");
                    let u_lr = if cluster_len <= 1 {
                        0.5
                    } else {
                        slot as f32 / (cluster_len - 1) as f32
                    };
                    let u_sym = (u_lr * 2.0 - 1.0).abs().clamp(0.0, 1.0);
                    let u_ring = if mount == MountKind::RingOrArc {
                        (f.pos.z - center.z)
                            .atan2(f.pos.x - center.x)
                            .rem_euclid(TAU)
                            / TAU
                    } else {
                        u_lr
                    };
                    let u_depth = if (max_z - min_z).abs() < 1e-4 {
                        0.5
                    } else {
                        ((f.pos.z - min_z) / (max_z - min_z)).clamp(0.0, 1.0)
                    };
                    let u_height = if (max_y - min_y).abs() < 1e-4 {
                        0.5
                    } else {
                        ((f.pos.y - min_y) / (max_y - min_y)).clamp(0.0, 1.0)
                    };
                    let led_uv = compute_led_uv(f.pos, show, u_lr, 1.0 - u_height);

                    let node_idx = nodes.len();
                    by_fixture_id.insert(f.id, node_idx);
                    node_indices.push(node_idx);
                    nodes.push(FixtureNode {
                        fixture_id: f.id,
                        fixture_idx: fi,
                        role,
                        caps,
                        cluster_id,
                        slot_in_cluster: slot,
                        cluster_len,
                        u_lr,
                        u_sym,
                        u_ring,
                        u_depth,
                        u_height,
                        led_uv,
                    });
                }

                clusters.push(RigCluster {
                    id: cluster_id,
                    role,
                    mount,
                    label: format!("{} {} #{}", role_label(role), mount_label(mount), c_num + 1),
                    center,
                    span_x,
                    span_y,
                    span_z,
                    radius,
                    node_indices,
                });
            }
        }

        let routing = build_routing(&nodes);

        Self {
            nodes,
            clusters,
            routing,
            by_fixture_id,
            excluded_pyro_count,
            has_led_screen,
        }
    }

    pub fn aim_node(
        &self,
        show: &Show,
        node_idx: usize,
        preset: PositionPreset,
        spread: f32,
        front_bias: f32,
    ) -> (f32, f32) {
        let from=self.nodes.get(node_idx).and_then(|n|show.fixtures.get(n.fixture_idx))
            .map_or_else(Program::default,|f|f.home);
        self.aim_from(show,node_idx,preset,spread,front_bias,from)
    }

    pub fn aim_from(&self,show:&Show,node_idx:usize,preset:PositionPreset,spread:f32,front_bias:f32,from:Program)->(f32,f32){
        let Some(node) = self.nodes.get(node_idx) else {return (0.,0.)};
        if !node.caps.has_pan_tilt {
            return (0.0, 0.0);
        }
        let Some(f) = show.fixtures.get(node.fixture_idx) else {
            return (0.0, 0.0);
        };
        let Some(pf) = show.profiles.get(f.profile) else {
            return (0.0, 0.0);
        };
        let Some(cluster) = self.clusters.get(node.cluster_id) else {
            return (0.0, 0.0);
        };

        let stage = &show.stage;
        let k = spread.clamp(0.4, 1.8);
        let deck = stage.height;
        let rig = stage.rig;
        let floor = cluster.mount == MountKind::Floor || PositionPreset::is_floor_mounted(f, stage);

        let mut target = preset.target_for(
            f,
            node.slot_in_cluster,
            node.cluster_len,
            cluster.center.x,
            cluster.span_x.max(2.0),
            stage,
            spread,
        );

        if preset==PositionPreset::Curtain {
            return aim_program(f,pf,from,target,false);
        }
        match cluster.mount {
            MountKind::RingOrArc => {
                let rad = v(f.pos.x - cluster.center.x, 0.0, f.pos.z - cluster.center.z).unit();
                let tang = v(-rad.z, 0.0, rad.x);
                let r = cluster.radius.max(3.0);
                target = match preset {
                    PositionPreset::Center | PositionPreset::FanIn => {
                        v(cluster.center.x, if floor { rig + 2.0 } else { deck + 1.1 }, cluster.center.z)
                    }
                    PositionPreset::FanOut => {
                        let out = cluster.center + rad * (r * (1.6 + 0.7 * k));
                        v(out.x, if floor { rig + 3.0 } else { deck + 0.5 }, out.z)
                    }
                    PositionPreset::Sky => {
                        let out = cluster.center + rad * (r * 1.4 * k);
                        v(out.x, rig + 4.5 * k, out.z)
                    }
                    PositionPreset::Cross | PositionPreset::CrissCross => {
                        let sign = if preset == PositionPreset::CrissCross && node.slot_in_cluster % 2 == 1 {
                            -1.0
                        } else {
                            1.0
                        };
                        let spiral = cluster.center + rad * (r * 0.8) + tang * (sign * r * 0.95 * k);
                        v(spiral.x, if floor { rig + 2.4 } else { deck + 0.6 }, spiral.z)
                    }
                    _ => target,
                };
            }
            MountKind::SideWing => {
                let side = if f.pos.x < 0.0 { -1.0 } else { 1.0 };
                if !matches!(preset, PositionPreset::Crowd | PositionPreset::Sky) {
                    let cross_x = match preset {
                        PositionPreset::Center | PositionPreset::FanIn => 0.0,
                        PositionPreset::Cross => -side * stage.width * 0.25 * k,
                        PositionPreset::SplitLR => side * stage.width * 0.22 * k,
                        _ => -side * stage.width * 0.15 * k,
                    };
                    target.x = cross_x;
                    if floor {
                        target.y = target.y.max(rig + 1.5);
                    }
                }
            }
            MountKind::DelayOrCrowd => {
                target = match preset {
                    PositionPreset::Crowd => {
                        v(f.pos.x + (node.u_lr - 0.5) * 8.0 * k, deck + 0.8, f.pos.z + 18.0 * k)
                    }
                    PositionPreset::Sky => {
                        v(f.pos.x + (node.u_lr - 0.5) * 6.0 * k, rig + 5.0 * k, f.pos.z + 10.0 * k)
                    }
                    PositionPreset::Center | PositionPreset::FanIn => {
                        v(0.0, deck + 1.5, 0.0)
                    }
                    _ => {
                        let tx = (node.u_lr - 0.5) * stage.width * 0.5 * k;
                        v(tx, deck + 1.2, stage.depth * 0.15)
                    }
                };
            }
            MountKind::VerticalTotem => {
                let y_fan = deck + 0.8 + node.u_height * (rig - deck).max(2.0) * 0.65;
                target.y = y_fan;
                target.x = (if f.pos.x < 0.0 { 1.0 } else { -1.0 }) * stage.width * 0.18 * k;
            }
            MountKind::Floor => {
                target.y = target.y.max(rig + 1.2);
            }
            MountKind::OverheadTruss => {}
        }

        let bias=front_bias*stage.depth*0.35;
        // Front trusses fan back across the deck. Crowd and sky are explicit targets.
        if cluster.mount==MountKind::OverheadTruss && f.pos.z>stage.depth*0.2
            && matches!(preset,PositionPreset::FanOut|PositionPreset::VShape|PositionPreset::AFrame) {
            target.z=(f.pos.z-(target.z-f.pos.z).abs()-bias).clamp(-stage.depth*0.4,stage.depth*0.15);
        }else{
            target.z+=bias;
        }

        // aim_program solves limits in mechanical coordinates, then converts
        // back to desk coordinates (including swapped or inverted axes).
        aim_program(f, pf, from, target, false)
    }
}

fn build_routing(nodes: &[FixtureNode]) -> RoleRouting {
    let collect_roles = |roles: &[FixtureRole]| -> Vec<usize> {
        nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| roles.contains(&n.role))
            .map(|(i, _)| i)
            .collect()
    };

    let mut aerial = collect_roles(&[FixtureRole::Beam, FixtureRole::Spot, FixtureRole::Scanner]);
    if aerial.is_empty() {
        aerial = collect_roles(&[FixtureRole::MovingWash]);
    }

    let mut wash = collect_roles(&[FixtureRole::MovingWash, FixtureRole::StaticWash]);
    if wash.is_empty() {
        wash = collect_roles(&[FixtureRole::PixelBar]);
    }
    if wash.is_empty() {
        wash = nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.role == FixtureRole::Beam && n.caps.has_zoom)
            .map(|(i, _)| i)
            .collect();
    }

    let pixel = collect_roles(&[FixtureRole::PixelBar]);

    let mut strobe = collect_roles(&[FixtureRole::Strobe]);
    if strobe.is_empty() {
        let mut beam_strobe: Vec<usize> = nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.role == FixtureRole::Beam && n.caps.has_strobe_ch)
            .map(|(i, _)| i)
            .collect();
        if beam_strobe.is_empty() {
            beam_strobe = collect_roles(&[FixtureRole::Beam]);
        }
        strobe = if !beam_strobe.is_empty() {
            beam_strobe
        } else {
            let sw = collect_roles(&[FixtureRole::StaticWash]);
            if !sw.is_empty() {
                sw
            } else {
                pixel.clone()
            }
        };
    }

    let mut blinder = collect_roles(&[FixtureRole::Blinder]);
    if blinder.is_empty() {
        blinder = collect_roles(&[FixtureRole::StaticWash]);
    }
    if blinder.is_empty() {
        blinder = collect_roles(&[FixtureRole::MovingWash]);
    }
    if blinder.is_empty() {
        blinder = collect_roles(&[FixtureRole::Beam]);
    }

    RoleRouting {
        aerial,
        wash,
        pixel,
        strobe,
        blinder,
        tiny_rig: nodes.len() <= 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_truss_auto_fan_is_mirrored_and_aims_back_over_the_stage(){
        let show=Show::demo();
        let topo=RigTopology::analyze(&show,0,&BTreeSet::new());
        let mut beams=vec![];
        for (i,n) in topo.nodes.iter().enumerate().filter(|(_,n)|n.role==FixtureRole::Beam){
            let f=&show.fixtures[n.fixture_idx];
            let (pan,tilt)=topo.aim_node(&show,i,PositionPreset::FanOut,1.2,0.55);
            let d=crate::model::direction(f,Program{pan,tilt,..f.home});
            assert!(d.y<0. && d.z<0. && d.x*f.pos.x>0.);
            beams.push(d);
        }
        assert_eq!(beams.len(),4);
        for (a,b) in beams.iter().zip(beams.iter().rev()){
            assert!((a.x+b.x).abs()+(a.y-b.y).abs()+(a.z-b.z).abs()<0.001);
        }
    }

    #[test]
    fn rig_topology_classifies_concert_296_fixtures_into_zones_and_rings() {
        let show = Show::concert();
        assert_eq!(show.fixtures.len(), 296);

        let topo = RigTopology::analyze(&show, 0, &BTreeSet::new());
        // 20 pyro/effect fixtures (4 lasers + 4 CO2 + 6 sparks + 4 flames + 2 hazers)
        assert_eq!(topo.excluded_pyro_count, 20);
        assert_eq!(topo.nodes.len(), 276);
        assert_eq!(topo.by_fixture_id.len(), 276);
        assert!(!topo.routing.tiny_rig);

        // Verify no pyro/effect/unverified fixture leaked into nodes
        for node in &topo.nodes {
            let f = &show.fixtures[node.fixture_idx];
            let pf = &show.profiles[f.profile];
            assert!(!show.is_pyro(f));
            assert!(!pf.is_effect());
            assert!(!pf.unverified);
            assert!(node.led_uv[0].is_finite() && (0.0..=1.0).contains(&node.led_uv[0]));
            assert!(node.led_uv[1].is_finite() && (0.0..=1.0).contains(&node.led_uv[1]));
        }

        // Check MountKind presence for Beam clusters:
        // Halo Ring (16), OverheadTruss (4 main trusses), Floor (B-Stage 24), SideWing (32), DelayOrCrowd (32)
        let beam_mounts: Vec<MountKind> = topo
            .clusters
            .iter()
            .filter(|c| c.role == FixtureRole::Beam)
            .map(|c| c.mount)
            .collect();
        assert!(beam_mounts.contains(&MountKind::RingOrArc));
        assert!(beam_mounts.contains(&MountKind::OverheadTruss));
        assert!(beam_mounts.contains(&MountKind::Floor));
        assert!(beam_mounts.contains(&MountKind::SideWing));
        assert!(beam_mounts.contains(&MountKind::DelayOrCrowd));

        // Halo ring should have 16 beams sorted by azimuth
        let ring = topo
            .clusters
            .iter()
            .find(|c| c.role == FixtureRole::Beam && c.mount == MountKind::RingOrArc)
            .expect("beam ring cluster");
        assert_eq!(ring.node_indices.len(), 16);
        for w in ring.node_indices.windows(2) {
            assert!(topo.nodes[w[0]].u_ring <= topo.nodes[w[1]].u_ring);
        }

        // RoleRouting populated across all 5 bands
        assert!(!topo.routing.aerial.is_empty());
        assert!(!topo.routing.wash.is_empty());
        assert!(!topo.routing.pixel.is_empty());
        assert!(!topo.routing.strobe.is_empty());
        assert!(!topo.routing.blinder.is_empty());

        // aim_node produces finite pan/tilt within bounds for Ring, Floor, SideWing, Delay
        for &nidx in &[
            ring.node_indices[0],
            topo.clusters
                .iter()
                .find(|c| c.mount == MountKind::Floor)
                .unwrap()
                .node_indices[0],
            topo.clusters
                .iter()
                .find(|c| c.mount == MountKind::SideWing)
                .unwrap()
                .node_indices[0],
            topo.clusters
                .iter()
                .find(|c| c.mount == MountKind::DelayOrCrowd)
                .unwrap()
                .node_indices[0],
        ] {
            for preset in [
                PositionPreset::Cross,
                PositionPreset::FanOut,
                PositionPreset::Center,
                PositionPreset::Crowd,
                PositionPreset::Sky,
            ] {
                let (pan, tilt) = topo.aim_node(&show, nidx, preset, 1.0, 0.0);
                let caps = &topo.nodes[nidx].caps;
                assert!(pan.is_finite() && tilt.is_finite());
                assert!(pan >= caps.pan_bounds[0] - 1e-4 && pan <= caps.pan_bounds[1] + 1e-4);
                assert!(tilt >= caps.tilt_bounds[0] - 1e-4 && tilt <= caps.tilt_bounds[1] + 1e-4);
            }
        }
    }

    #[test]
    fn rig_topology_handles_static_only_tiny_and_vertical_totem_rigs() {
        // 1. Static-only tiny rig (3 static wash/dimmer fixtures)
        let mut tiny = Show::default();
        // Profile 1 = Wash PAR · 6, Profile 3 = Conventional · 1
        tiny.patch(1, "Par", 1, 1, 2, false).unwrap();
        tiny.patch(3, "Conv", 1, 20, 1, false).unwrap();
        tiny.fixtures[0].pos = v(-2.0, 5.0, 0.0);
        tiny.fixtures[1].pos = v(2.0, 5.0, 0.0);
        tiny.fixtures[2].pos = v(0.0, 5.0, 0.0);

        let tiny_topo = RigTopology::build(&tiny, 0);
        assert_eq!(tiny_topo.nodes.len(), 3);
        assert!(tiny_topo.routing.tiny_rig);
        assert!(tiny_topo.routing.aerial.is_empty());
        assert_eq!(tiny_topo.routing.wash.len(), 3);
        // Graceful fallback: no strobe -> StaticWash; no blinder -> StaticWash
        assert_eq!(tiny_topo.routing.strobe.len(), 3);
        assert_eq!(tiny_topo.routing.blinder.len(), 3);
        assert!(tiny_topo.nodes.iter().all(|n| n.role == FixtureRole::StaticWash));
        let conv_node_idx = tiny_topo.by_fixture_id[&tiny.fixtures[2].id];
        assert!(tiny_topo.nodes[conv_node_idx].caps.dimmer_only);

        // aim_node on non-pan/tilt returns (0, 0)
        assert_eq!(
            tiny_topo.aim_node(&tiny, 0, PositionPreset::Center, 1.0, 0.0),
            (0.0, 0.0)
        );

        // 2. Vertical totem rig (4 moving beams stacked vertically)
        let mut totem = Show::default();
        let beam_pf = Profile::new(
            "Beam 230",
            "Beam",
            "pan panFine tilt tiltFine dimmer strobe colorWheel",
        );
        totem.profiles.push(beam_pf);
        let p_idx = totem.profiles.len() - 1;
        totem.patch(p_idx, "Totem", 1, 1, 4, false).unwrap();
        for (i, y) in [1.5_f32, 3.0, 4.5, 6.0].into_iter().enumerate() {
            totem.fixtures[i].pos = v(-4.0, y, 0.0);
            totem.fixtures[i].rot = V::default();
        }
        // Also add an unverified profile fixture to test pyro/unverified exclusion
        let mut unv = Profile::new("Mystery", "Beam", "pan tilt dimmer");
        unv.unverified = true;
        totem.profiles.push(unv);
        let u_idx = totem.profiles.len() - 1;
        totem.patch(u_idx, "Unverified", 2, 1, 1, false).unwrap();

        let totem_topo = RigTopology::build(&totem, 0);
        assert_eq!(totem_topo.excluded_pyro_count, 1);
        assert_eq!(totem_topo.nodes.len(), 4);
        assert!(totem_topo.routing.tiny_rig);
        assert_eq!(totem_topo.clusters.len(), 1);
        assert_eq!(totem_topo.clusters[0].mount, MountKind::VerticalTotem);
        // Sorted by pos.y ascending
        for w in totem_topo.clusters[0].node_indices.windows(2) {
            assert!(totem_topo.nodes[w[0]].u_height <= totem_topo.nodes[w[1]].u_height);
        }

        // 3. allowed_groups filtering
        let mut show_grp = totem;
        show_grp.groups.push(crate::model::Group {
            id: 42,
            name: "First Two".into(),
            fixtures: vec![show_grp.fixtures[0].id, show_grp.fixtures[1].id],
            ..Default::default()
        });
        let allowed: BTreeSet<u32> = [42].into_iter().collect();
        let filtered = RigTopology::analyze(&show_grp, 0, &allowed);
        assert_eq!(filtered.nodes.len(), 2);
        assert_eq!(filtered.excluded_pyro_count, 1);
    }
}
