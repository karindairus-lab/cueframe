use crate::model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::TAU;

fn find_template(templates: &[(&'static str, Profile)], prefix: &str) -> Profile {
    templates
        .iter()
        .find(|(_, p)| p.name.starts_with(prefix))
        .map(|(_, p)| p.clone())
        .unwrap_or_else(|| panic!("missing template {prefix}"))
}

fn patch_seq(
    s: &mut Show,
    uni: &mut u16,
    addr: &mut u16,
    profile: usize,
    base_name: &str,
    positions: &[(V, V)],
    group_name: &str,
) -> Vec<u32> {
    let span = s.profiles[profile].channels.len();
    let mut ids = Vec::with_capacity(positions.len());
    for (idx, &(pos, rot)) in positions.iter().enumerate() {
        if *addr as usize + span > 513 {
            *uni += 1;
            *addr = 1;
        }
        let patched = s
            .patch(profile, base_name, *uni, *addr, 1, false)
            .expect("valid concert patch");
        let id = patched[0];
        let f = s.fixtures.iter_mut().find(|f| f.id == id).unwrap();
        f.name = format!("{base_name} {:02}", idx + 1);
        f.pos = pos;
        f.rot = rot;
        ids.push(id);
        *addr += span as u16;
    }
    s.groups.push(Group {
        name: group_name.into(),
        fixtures: ids.clone(),
        ..Default::default()
    });
    ids
}

fn aim_fixture(f: &Fixture, prof: &Profile, target: V) -> (f32, f32) {
    aim(f.pos, target, f.rot, prof.pan, prof.tilt, 0., 0.)
}

impl Show {
    /// Builds a 100,000-capacity Mega-Festival concert stage (116 m facade × 100 m crowd)
    /// with 296 fixtures (200 Moving Beams + 96 Wash/Spot/Pixel/Strobe/Blinder/FX) distributed
    /// evenly across the main stage, mega-wings, catwalk B-stage, and 6 crowd delay towers.
    pub fn concert() -> Self {
        let mut s = Self {
            name: "Mega Festival 100K (200 Beams)".into(),
            stage: Stage {
                width: 60.,
                depth: 26.,
                height: 3.0,
                rig: 20.0,
                haze: 0.42,
                platform: true,
                backdrop: false,
                objects: vec![],
                ..Default::default()
            },
            exclusive: false,
            bpm: 128.,
            pages: vec!["Main".into(), "Bumps & FX".into()],
            tracks: vec!["Main".into(), "FX".into()],
            ..Default::default()
        };

        let templates = crate::optics::templates();
        let prof_wash = 0usize; // Moving wash · 11
        let prof_spot = 6usize; // Profile spot · 16
        let prof_pixel = 7usize; // Pixel bar · 24

        let mut add_prof = |prefix: &str| {
            let p = find_template(&templates, prefix);
            s.profiles.push(p);
            s.profiles.len() - 1
        };
        let prof_beam_7r = add_prof("Moving beam 7R 230 W");
        let prof_beam_9r = add_prof("Moving beam 9R 260 W");
        let prof_strobe = add_prof("LED strobe");
        let prof_blinder = add_prof("Mini Brute 4-lite");
        let prof_laser = add_prof("RGB animation laser");
        let prof_co2 = add_prof("CO2 jet");
        let prof_spark = add_prof("Cold spark");
        let prof_flame = add_prof("DMX flame machine (1");
        let prof_hazer = add_prof("Hazer / fine mist");

        let line = |count: usize, x0: f32, x1: f32, y: f32, z: f32, rot: V| -> Vec<(V, V)> {
            (0..count)
                .map(|i| {
                    let t = if count <= 1 { 0.5 } else { i as f32 / (count - 1) as f32 };
                    (v(x0 + (x1 - x0) * t, y, z), rot)
                })
                .collect()
        };

        // --- Universes 1..=7: 200 Moving Beams spread across 116 m facade + 80 m crowd depth ---
        let mut uni = 1u16;
        let mut addr = 1u16;
        let mut all_beams = Vec::with_capacity(200);

        let beam_front = patch_seq(
            &mut s,
            &mut uni,
            &mut addr,
            prof_beam_7r,
            "Beam Front",
            &line(24, -28.0, 28.0, 19.3, 10.5, V::default()),
            "Beam Main Front (24)",
        );
        let beam_mid = patch_seq(
            &mut s,
            &mut uni,
            &mut addr,
            prof_beam_7r,
            "Beam Mid",
            &line(24, -28.0, 28.0, 19.3, 3.5, V::default()),
            "Beam Main Mid (24)",
        );
        let beam_center = patch_seq(
            &mut s,
            &mut uni,
            &mut addr,
            prof_beam_9r,
            "Beam Center",
            &line(24, -28.0, 28.0, 19.3, -3.5, V::default()),
            "Beam Main Center (24)",
        );
        let beam_upstage = patch_seq(
            &mut s,
            &mut uni,
            &mut addr,
            prof_beam_9r,
            "Beam Upstage",
            &line(24, -28.0, 28.0, 19.3, -10.5, V::default()),
            "Beam Main Upstage (24)",
        );

        let mut wing_pos = Vec::with_capacity(32);
        wing_pos.extend(line(8, -54.0, -31.0, 16.5, 4.0, V::default()));
        wing_pos.extend(line(8, -54.0, -31.0, 11.5, 6.5, V::default()));
        wing_pos.extend(line(8, 31.0, 54.0, 16.5, 4.0, V::default()));
        wing_pos.extend(line(8, 31.0, 54.0, 11.5, 6.5, V::default()));
        let beam_wings = patch_seq(
            &mut s,
            &mut uni,
            &mut addr,
            prof_beam_9r,
            "Beam Wing",
            &wing_pos,
            "Beam Mega Wings L/R (32)",
        );

        let halo_pos: Vec<(V, V)> = (0..16)
            .map(|i| {
                let a = i as f32 * TAU / 16.0;
                (v(a.cos() * 9.5, 16.8, a.sin() * 9.5), V::default())
            })
            .collect();
        let beam_halo = patch_seq(
            &mut s,
            &mut uni,
            &mut addr,
            prof_beam_7r,
            "Beam Halo",
            &halo_pos,
            "Beam Halo Ring (16)",
        );

        let mut bstage_pos = Vec::with_capacity(24);
        for side in [-2.8_f32, 2.8_f32] {
            for k in 0..6 {
                let z = 15.0 + k as f32 * 4.0;
                bstage_pos.push((v(side, 3.05, z), v(180., 0., 0.)));
            }
        }
        for i in 0..12 {
            let a = i as f32 * TAU / 12.0;
            bstage_pos.push((v(a.cos() * 5.6, 3.05, 44.0 + a.sin() * 5.6), v(180., 0., 0.)));
        }
        let beam_bstage = patch_seq(
            &mut s,
            &mut uni,
            &mut addr,
            prof_beam_9r,
            "Beam B-Stage",
            &bstage_pos,
            "Beam Catwalk & B-Stage (24)",
        );

        let mut delay_pos = Vec::with_capacity(32);
        for &dx in &[-46.0_f32, -24.0, 24.0, 46.0] {
            for b in 0..5 {
                let ox = (b as f32 - 2.0) * 1.15;
                delay_pos.push((v(dx + ox, 16.2, 44.0), V::default()));
            }
        }
        for &dx in &[-30.0_f32, 30.0] {
            for b in 0..6 {
                let ox = (b as f32 - 2.5) * 1.15;
                delay_pos.push((v(dx + ox, 16.2, 80.0), V::default()));
            }
        }
        let beam_delay = patch_seq(
            &mut s,
            &mut uni,
            &mut addr,
            prof_beam_9r,
            "Beam Delay",
            &delay_pos,
            "Beam Crowd Delay Towers (32)",
        );

        for list in [
            &beam_front,
            &beam_mid,
            &beam_center,
            &beam_upstage,
            &beam_wings,
            &beam_halo,
            &beam_bstage,
            &beam_delay,
        ] {
            all_beams.extend_from_slice(list);
        }
        s.groups.push(Group {
            name: "All 200 Beams".into(),
            fixtures: all_beams.clone(),
            ..Default::default()
        });

        // --- Universes 8..=12: 96 Supporting Fixtures across Stage, Wings, B-Stage & Delay Towers ---
        uni = 8;
        addr = 1;
        let mut wash_pos = line(8, -26.5, 26.5, 19.3, 7.0, V::default());
        wash_pos.extend(line(8, -26.5, 26.5, 19.3, -7.0, V::default()));
        wash_pos.extend(line(4, -52.0, -33.0, 16.5, 5.5, V::default()));
        wash_pos.extend(line(4, 33.0, 52.0, 16.5, 5.5, V::default()));
        let washes = patch_seq(&mut s, &mut uni, &mut addr, prof_wash, "Moving Wash", &wash_pos, "Moving Wash (24)");

        uni = 9;
        addr = 1;
        let mut spot_pos = line(8, -24.0, 24.0, 18.6, 16.0, V::default());
        spot_pos.extend(line(4, -22.0, 22.0, 19.4, -11.5, V::default()));
        spot_pos.extend([
            (v(-25.0, 16.5, 44.0), V::default()),
            (v(-23.0, 16.5, 44.0), V::default()),
            (v(23.0, 16.5, 44.0), V::default()),
            (v(25.0, 16.5, 44.0), V::default()),
        ]);
        let spots = patch_seq(&mut s, &mut uni, &mut addr, prof_spot, "Profile Spot", &spot_pos, "Profile Spot (16)");

        uni = 10;
        addr = 1;
        let mut pix_pos = line(8, -14.5, 14.5, 16.6, -12.0, V::default());
        pix_pos.extend(line(8, -26.0, 26.0, 3.06, 12.6, v(90., 0., 0.)));
        let pixels = patch_seq(&mut s, &mut uni, &mut addr, prof_pixel, "Pixel Bar", &pix_pos, "Pixel Bars (16)");

        uni = 11;
        addr = 1;
        let mut strobe_pos = line(4, -24.0, 24.0, 19.2, 0.0, V::default());
        strobe_pos.extend([(v(-42.0, 16.6, 4.5), V::default()), (v(42.0, 16.6, 4.5), V::default())]);
        for &(sx, sz) in &[(-46.0, 44.0), (-24.0, 44.0), (24.0, 44.0), (46.0, 44.0), (-30.0, 80.0), (30.0, 80.0)] {
            strobe_pos.push((v(sx, 16.6, sz), V::default()));
        }
        let strobes = patch_seq(&mut s, &mut uni, &mut addr, prof_strobe, "LED Strobe", &strobe_pos, "Strobes (12)");

        let blinder_pos = vec![
            (v(-42.0, 16.4, 6.8), v(-24., 0., 0.)),
            (v(-16.0, 19.4, 11.2), v(-24., 0., 0.)),
            (v(16.0, 19.4, 11.2), v(-24., 0., 0.)),
            (v(42.0, 16.4, 6.8), v(-24., 0., 0.)),
            (v(-46.0, 14.8, 44.6), v(-20., 0., 0.)),
            (v(-24.0, 14.8, 44.6), v(-20., 0., 0.)),
            (v(24.0, 14.8, 44.6), v(-20., 0., 0.)),
            (v(46.0, 14.8, 44.6), v(-20., 0., 0.)),
        ];
        let blinders = patch_seq(&mut s, &mut uni, &mut addr, prof_blinder, "Blinder", &blinder_pos, "Audience Blinders (8)");

        uni = 12;
        addr = 1;
        let laser_pos = vec![
            (v(-36.0, 3.2, -5.0), V::default()),
            (v(-12.0, 3.2, -8.0), V::default()),
            (v(12.0, 3.2, -8.0), V::default()),
            (v(36.0, 3.2, -5.0), V::default()),
        ];
        let lasers = patch_seq(&mut s, &mut uni, &mut addr, prof_laser, "Laser", &laser_pos, "Lasers (4)");

        let co2_pos = vec![
            (v(-14.0, 3.05, 12.2), V::default()),
            (v(14.0, 3.05, 12.2), V::default()),
            (v(-4.5, 3.05, 48.0), V::default()),
            (v(4.5, 3.05, 48.0), V::default()),
        ];
        let co2s = patch_seq(&mut s, &mut uni, &mut addr, prof_co2, "CO2 Jet", &co2_pos, "CO2 Jets (4)");

        let spark_pos = vec![
            (v(-20.0, 3.05, 12.4), V::default()),
            (v(-7.0, 3.05, 12.4), V::default()),
            (v(7.0, 3.05, 12.4), V::default()),
            (v(20.0, 3.05, 12.4), V::default()),
            (v(-4.0, 3.05, 49.5), V::default()),
            (v(4.0, 3.05, 49.5), V::default()),
        ];
        let sparks = patch_seq(&mut s, &mut uni, &mut addr, prof_spark, "Cold Spark", &spark_pos, "Cold Sparks (6)");

        let flame_pos = vec![
            (v(-16.0, 3.8, -8.5), V::default()),
            (v(16.0, 3.8, -8.5), V::default()),
            (v(-5.5, 3.05, 44.0), V::default()),
            (v(5.5, 3.05, 44.0), V::default()),
        ];
        let flames = patch_seq(&mut s, &mut uni, &mut addr, prof_flame, "Flame Jet", &flame_pos, "Flames (4)");

        let hazer_pos = vec![(v(-28.0, 3.05, 0.0), V::default()), (v(28.0, 3.05, 0.0), v(0., 180., 0.))];
        let hazers = patch_seq(&mut s, &mut uni, &mut addr, prof_hazer, "Hazer", &hazer_pos, "Hazers (2)");

        // --- 100,000-Capacity Mega-Festival Scenery ---
        let add_obj = |s: &mut Show, kind: usize, name: &str, p: V, size: V, rot: V, col: [u8; 3]| {
            s.add_object(kind);
            let o = s.stage.objects.last_mut().unwrap();
            o.name = name.into();
            o.pos = p;
            o.size = size;
            o.rot = rot;
            o.color = col;
        };

        // Wing Deck Extensions -> 116 m wide stage front
        add_obj(&mut s, 13, "Stage Wing Deck L", v(-44.0, 1.5, -1.0), v(28.0, 3.0, 18.0), V::default(), [24, 26, 32]);
        add_obj(&mut s, 13, "Stage Wing Deck R", v(44.0, 1.5, -1.0), v(28.0, 3.0, 18.0), V::default(), [24, 26, 32]);

        // Overhead Main Roof Trusses (60 m) + Mothergrids lifted cleanly on top
        for (name, z) in [
            ("Front Truss", 10.5),
            ("Mid-Front Truss", 3.5),
            ("Center Truss", -3.5),
            ("Upstage Truss", -10.5),
        ] {
            add_obj(&mut s, 0, name, v(0., 19.9, z), v(60.0, 0.65, 0.65), V::default(), [146, 158, 178]);
        }
        add_obj(&mut s, 0, "FOH Spot Truss", v(0., 19.3, 16.0), v(52.0, 0.5, 0.5), V::default(), [120, 132, 152]);
        for (name, x) in [("Left Mothergrid", -30.35), ("Right Mothergrid", 30.35)] {
            add_obj(&mut s, 0, name, v(x, 20.55, 0.0), v(24.0, 0.65, 0.65), v(0., 90., 0.), [136, 148, 168]);
        }
        add_obj(&mut s, 1, "Halo Center Ring", v(0., 17.5, 0.), v(19.0, 0.55, 19.0), V::default(), [162, 174, 194]);

        // Wing Trusses (two tiers out to x = ±58 m) + Grounded Outer Towers
        for (side, x, outer_x) in [("L", -44.0_f32, -58.35_f32), ("R", 44.0_f32, 58.35_f32)] {
            add_obj(&mut s, 0, &format!("Wing High Truss {side}"), v(x, 17.1, 4.0), v(28.0, 0.55, 0.55), V::default(), [140, 152, 172]);
            add_obj(&mut s, 0, &format!("Wing Low Truss {side}"), v(x, 12.1, 6.5), v(28.0, 0.50, 0.50), V::default(), [130, 142, 162]);
            add_obj(&mut s, 3, &format!("Wing Tower Outer {side}"), v(outer_x, 8.9, 4.0), v(0.65, 17.8, 0.65), V::default(), [124, 136, 154]);
        }
        for &tx in &[-30.35_f32, 30.35] {
            for &tz in &[-10.5, -3.5, 3.5, 10.5] {
                add_obj(&mut s, 3, "Main Support Tower", v(tx, 10.25, tz), v(0.68, 20.5, 0.68), V::default(), [124, 136, 154]);
            }
        }

        // 6 Crowd Delay Towers across the 100K audience bowl (4 @ z=44 m, 2 @ z=80 m)
        for (i, &(dx, dz)) in [(-46.0, 44.0), (-24.0, 44.0), (24.0, 44.0), (46.0, 44.0), (-30.0, 80.0), (30.0, 80.0)].iter().enumerate() {
            add_obj(&mut s, 3, &format!("Delay Tower {}", i + 1), v(dx, 9.0, dz), v(0.95, 18.0, 0.95), V::default(), [118, 128, 148]);
            if i == 1 || i == 2 {
                // Wider T-bar so Delay PA hangs cleanly on the outer wing (x = ±30 m), clear of Delay IMAG (x = ±19..±29 m)
                add_obj(&mut s, 0, &format!("Delay T-Bar {}", i + 1), v(dx, 16.8, dz), v(14.2, 0.52, 0.52), V::default(), [140, 152, 172]);
                add_obj(&mut s, 32, &format!("Delay PA {}", i + 1), v(dx + if dx < 0. { -6.0 } else { 6.0 }, 13.6, dz + 0.7), v(1.0, 4.0, 0.8), V::default(), [36, 40, 50]);
            } else {
                add_obj(&mut s, 0, &format!("Delay T-Bar {}", i + 1), v(dx, 16.8, dz), v(7.2, 0.48, 0.48), V::default(), [140, 152, 172]);
                add_obj(&mut s, 32, &format!("Delay PA {}", i + 1), v(dx, 13.8, dz + 0.7), v(1.0, 4.0, 0.8), V::default(), [36, 40, 50]);
            }
        }

        // 7 LED Screens (Main + Wings + Outer IMAGs + Crowd Delay IMAGs) with Grounded Support Frames
        add_obj(&mut s, 4, "Main Stadium LED", v(0., 9.6, -12.4), v(32.0, 13.0, 0.30), V::default(), [110, 68, 225]);
        add_obj(&mut s, 51, "Main LED Frame", v(0., 9.75, -12.75), v(33.0, 13.5, 0.45), V::default(), [128, 140, 160]);
        add_obj(&mut s, 4, "Wing LED L", v(-36.0, 9.2, -7.5), v(16.0, 10.0, 0.24), v(0., 12., 0.), [58, 185, 235]);
        add_obj(&mut s, 51, "Wing LED Frame L", v(-36.0, 7.2, -7.85), v(16.6, 14.4, 0.45), v(0., 12., 0.), [128, 140, 160]);
        add_obj(&mut s, 4, "Wing LED R", v(36.0, 9.2, -7.5), v(16.0, 10.0, 0.24), v(0., -12., 0.), [58, 185, 235]);
        add_obj(&mut s, 51, "Wing LED Frame R", v(36.0, 7.2, -7.85), v(16.6, 14.4, 0.45), v(0., -12., 0.), [128, 140, 160]);
        add_obj(&mut s, 4, "Outer IMAG L", v(-54.0, 10.2, 2.5), v(12.0, 8.0, 0.24), v(0., 22., 0.), [172, 82, 248]);
        add_obj(&mut s, 51, "Outer IMAG Frame L", v(-54.0, 7.4, 2.3), v(12.8, 14.8, 0.45), v(0., 22., 0.), [128, 140, 160]);
        add_obj(&mut s, 4, "Outer IMAG R", v(54.0, 10.2, 2.5), v(12.0, 8.0, 0.24), v(0., -22., 0.), [172, 82, 248]);
        add_obj(&mut s, 51, "Outer IMAG Frame R", v(54.0, 7.4, 2.3), v(12.8, 14.8, 0.45), v(0., -22., 0.), [128, 140, 160]);
        add_obj(&mut s, 4, "Delay IMAG L", v(-24.0, 10.4, 44.8), v(10.0, 5.8, 0.24), V::default(), [72, 210, 245]);
        add_obj(&mut s, 0, "Delay IMAG Truss L", v(-24.0, 13.55, 44.45), v(10.2, 0.42, 0.42), V::default(), [130, 142, 162]);
        add_obj(&mut s, 4, "Delay IMAG R", v(24.0, 10.4, 44.8), v(10.0, 5.8, 0.24), V::default(), [72, 210, 245]);
        add_obj(&mut s, 0, "Delay IMAG Truss R", v(24.0, 13.55, 44.45), v(10.2, 0.42, 0.42), V::default(), [130, 142, 162]);

        // Catwalk Runway + 12 m B-Stage Circle + Risers + Centerpiece DJ Booth + Stairs + Grounded FOH Complex
        add_obj(&mut s, 14, "Catwalk Runway", v(0., 1.5, 25.0), v(5.2, 3.0, 24.0), V::default(), [46, 50, 62]);
        add_obj(&mut s, 15, "B-Stage Arena Circle", v(0., 1.5, 44.0), v(12.0, 3.0, 12.0), V::default(), [52, 56, 70]);
        add_obj(&mut s, 19, "Stage Stairs L", v(-4.5, 1.5, 14.2), v(2.0, 3.0, 2.8), V::default(), [58, 63, 78]);
        add_obj(&mut s, 19, "Stage Stairs R", v(4.5, 1.5, 14.2), v(2.0, 3.0, 2.8), V::default(), [58, 63, 78]);
        add_obj(&mut s, 6, "Drum Riser", v(0., 3.5, -7.5), v(8.0, 1.0, 5.0), V::default(), [44, 48, 60]);
        add_obj(&mut s, 44, "Headliner DJ Booth", v(0.0, 4.88, -7.2), v(3.8, 1.76, 1.6), V::default(), [72, 188, 255]);
        add_obj(&mut s, 6, "Band Riser L", v(-13.0, 3.4, -7.0), v(6.0, 0.8, 4.0), V::default(), [44, 48, 60]);
        add_obj(&mut s, 6, "Band Riser R", v(13.0, 3.4, -7.0), v(6.0, 0.8, 4.0), V::default(), [44, 48, 60]);
        add_obj(&mut s, 13, "FOH Riser Deck", v(0.0, 0.6, 62.0), v(8.2, 1.2, 4.8), V::default(), [34, 38, 48]);
        add_obj(&mut s, 8, "FOH Command Complex", v(0.0, 1.9, 61.5), v(6.2, 1.4, 2.0), V::default(), [42, 46, 58]);
        add_obj(&mut s, 45, "FOH Operator", v(0.0, 2.06, 62.6), v(2.0, 1.72, 1.2), V::default(), [74, 80, 96]);
        add_obj(&mut s, 51, "FOH Roof Frame", v(0.0, 2.6, 62.0), v(8.4, 5.2, 0.35), V::default(), [126, 136, 154]);

        // Main & Outfill Line Arrays + Subwoofers + Wedges
        add_obj(&mut s, 32, "Main PA Array L", v(-30.0, 14.0, 10.8), v(1.3, 6.2, 0.9), v(0., 6., 0.), [36, 40, 50]);
        add_obj(&mut s, 32, "Main PA Array R", v(30.0, 14.0, 10.8), v(1.3, 6.2, 0.9), v(0., -6., 0.), [36, 40, 50]);
        add_obj(&mut s, 32, "Outfill PA Array L", v(-48.0, 13.0, 7.8), v(1.1, 4.8, 0.8), v(0., 28., 0.), [36, 40, 50]);
        add_obj(&mut s, 32, "Outfill PA Array R", v(48.0, 13.0, 7.8), v(1.1, 4.8, 0.8), v(0., -28., 0.), [36, 40, 50]);
        for k in 0..14 {
            let x = -42.0 + k as f32 * (84.0 / 13.0);
            if x.abs() > 4.2 {
                add_obj(&mut s, 33, &format!("Subwoofer {}", k + 1), v(x, 0.45, 13.6), v(1.6, 0.9, 0.9), V::default(), [30, 32, 40]);
            }
        }
        for (k, &wx) in [-16.0, -9.0, -4.5, 4.5, 9.0, 16.0].iter().enumerate() {
            add_obj(&mut s, 36, &format!("Wedge {}", k + 1), v(wx, 3.17, 11.4), v(0.6, 0.34, 0.5), V::default(), [34, 36, 46]);
        }

        // Front Barrier (clear of Stage Stairs L/R at x = ±3.5..±5.5) + 100,000-Capacity Stadium/Festival Crowd Field
        add_obj(&mut s, 12, "Front Barrier L", v(-29.2, 0.55, 15.2), v(45.6, 1.1, 0.6), V::default(), [88, 94, 108]);
        add_obj(&mut s, 12, "Front Barrier R", v(29.2, 0.55, 15.2), v(45.6, 1.1, 0.6), V::default(), [88, 94, 108]);
        for (name, p, sz, count) in [
            ("Pit Crowd L", v(-28.0, 0.9, 28.0), v(46.0, 1.8, 22.0), 300u16),
            ("Pit Crowd R", v(28.0, 0.9, 28.0), v(46.0, 1.8, 22.0), 300u16),
            ("Mid Crowd L", v(-34.0, 0.9, 58.0), v(50.0, 1.8, 28.0), 280u16),
            ("Mid Crowd R", v(34.0, 0.9, 58.0), v(50.0, 1.8, 28.0), 280u16),
            ("Front Center GA", v(0.0, 0.9, 54.8), v(20.0, 1.8, 8.2), 90u16),
            ("Rear Center GA", v(0.0, 0.9, 70.5), v(22.0, 1.8, 10.0), 110u16),
            ("Rear Bowl L", v(-28.0, 0.9, 90.0), v(56.0, 1.8, 28.0), 300u16),
            ("Rear Bowl R", v(28.0, 0.9, 90.0), v(56.0, 1.8, 28.0), 300u16),
        ] {
            add_obj(&mut s, 9, name, p, sz, V::default(), [62, 68, 86]);
            if let Some(crowd) = s.stage.objects.last_mut() {
                crowd.surface.audience = count;
            }
        }

        // --- Pre-aim Fixtures & Build Selective Presets ---
        let id_to_idx: BTreeMap<u32, usize> = s.fixtures.iter().enumerate().map(|(i, f)| (f.id, i)).collect();
        let cyan = [0, 232, 255];
        let magenta = [225, 36, 255];
        let amber = [255, 168, 28];
        let white = [245, 248, 255];
        let crimson = [255, 32, 68];

        let mut make_preset = |name: &str, kind: PresetKind, build: &dyn Fn(&Fixture, &Profile, usize) -> Program| -> u32 {
            let pid = s.id();
            let mut looks = Looks::new();
            for (idx, f) in s.fixtures.iter().enumerate() {
                let prof = &s.profiles[f.profile];
                looks.insert(f.id, build(f, prof, idx));
            }
            let uni_prog = looks.values().next().copied();
            s.presets.push(Preset {
                id: pid,
                name: name.into(),
                kind,
                looks,
                universal: uni_prog,
            });
            pid
        };

        let p_pos_fan = make_preset("Fan Out", PresetKind::Position, &|f, prof, _| {
            let target = if f.pos.y < 5.0 {
                // Floor / B-Stage upright beams shoot towering wide sky fans visible across the 100K stadium
                v(f.pos.x * 1.4, 34.0, f.pos.z + 6.0)
            } else if f.pos.z > 35.0 {
                // Delay tower beams sweep wide forward/rearward over the distant crowd & cross skyward
                v(f.pos.x * 0.75, 3.0, f.pos.z + 18.0)
            } else {
                v(f.pos.x * 0.94, 3.0, (f.pos.z * 0.5).clamp(-8.0, 20.0))
            };
            let (pan, tilt) = aim_fixture(f, prof, target);
            Program { pan, tilt, ..Default::default() }
        });
        let p_pos_cross = make_preset("Cross Center", PresetKind::Position, &|f, prof, _| {
            let target = if f.pos.y < 5.0 {
                v(-f.pos.x * 0.6, 26.0, if f.pos.z > 25.0 { 22.0 } else { 2.0 })
            } else if f.pos.z > 35.0 {
                v(0.0, 4.0, 44.0)
            } else {
                v(-f.pos.x * 0.4, 3.5, 6.0)
            };
            let (pan, tilt) = aim_fixture(f, prof, target);
            Program { pan, tilt, ..Default::default() }
        });
        let p_pos_crown = make_preset("Sky Crown", PresetKind::Position, &|f, prof, _| {
            let target = if f.pos.y < 5.0 {
                v(f.pos.x * 0.85, 42.0, f.pos.z * 0.85)
            } else if f.pos.z > 35.0 {
                v(f.pos.x * 0.9, 36.0, f.pos.z - 22.0)
            } else {
                v(f.pos.x * 1.15, 6.0, 44.0)
            };
            let (pan, tilt) = aim_fixture(f, prof, target);
            Program { pan, tilt, ..Default::default() }
        });
        let p_pos_crowd = make_preset("Crowd Sweep", PresetKind::Position, &|f, prof, _| {
            let target = if f.pos.z > 70.0 {
                v(f.pos.x * 0.85, 2.0, 96.0)
            } else if f.pos.z > 35.0 {
                v(f.pos.x * 0.85, 2.0, 74.0)
            } else {
                v(f.pos.x * 0.9, 2.0, 46.0)
            };
            let (pan, tilt) = aim_fixture(f, prof, target);
            Program { pan, tilt, ..Default::default() }
        });

        let p_col_cyan = make_preset("Electric Cyan", PresetKind::Color, &|_, _, idx| Program {
            rgb: if idx % 3 == 0 { [80, 245, 255] } else { cyan },
            ..Default::default()
        });
        let p_col_mag = make_preset("Cyber Magenta", PresetKind::Color, &|_, _, idx| Program {
            rgb: if idx % 3 == 0 { [145, 65, 255] } else { magenta },
            ..Default::default()
        });
        let p_col_gold = make_preset("Gold Amber", PresetKind::Color, &|_, _, _| Program {
            rgb: amber,
            amber: 180,
            ..Default::default()
        });
        let p_col_red = make_preset("Crimson Red", PresetKind::Color, &|_, _, _| Program {
            rgb: crimson,
            ..Default::default()
        });
        let p_col_white = make_preset("Ice White", PresetKind::Color, &|_, _, _| Program {
            rgb: white,
            white: 220,
            ..Default::default()
        });

        let p_beam_sharp = make_preset("Sharp Gobo", PresetKind::Beam, &|_, _, _| Program {
            gobo: 28,
            prism: 0,
            frost: 0,
            zoom: 0.05,
            focus: 180,
            ..Default::default()
        });
        let p_beam_prism = make_preset("Prism 8-Facet", PresetKind::Beam, &|_, _, _| Program {
            prism: 210,
            prism_rays: Some(8),
            prism_spread: Some(18.),
            prism_rot: 42,
            frost: 0,
            ..Default::default()
        });
        let p_beam_soft = make_preset("Soft Wash", PresetKind::Beam, &|_, _, _| Program {
            gobo: 0,
            prism: 0,
            frost: 140,
            zoom: 0.65,
            ..Default::default()
        });

        let is_beam: BTreeSet<u32> = all_beams.iter().copied().collect();
        let is_wash: BTreeSet<u32> = washes.iter().copied().collect();
        let is_spot: BTreeSet<u32> = spots.iter().copied().collect();
        let is_pixel: BTreeSet<u32> = pixels.iter().copied().collect();
        let is_strobe: BTreeSet<u32> = strobes.iter().copied().collect();
        let is_blinder: BTreeSet<u32> = blinders.iter().copied().collect();
        let is_laser: BTreeSet<u32> = lasers.iter().copied().collect();
        let is_co2: BTreeSet<u32> = co2s.iter().copied().collect();
        let is_spark: BTreeSet<u32> = sparks.iter().copied().collect();
        let is_flame: BTreeSet<u32> = flames.iter().copied().collect();
        let is_hazer: BTreeSet<u32> = hazers.iter().copied().collect();

        for &id in &all_beams {
            let idx = id_to_idx[&id];
            let f = &s.fixtures[idx];
            let (pan, tilt) = aim_fixture(f, &s.profiles[f.profile], v(f.pos.x * 0.9, 3.0, 4.0));
            s.fixtures[idx].home = Program {
                rgb: if idx % 2 == 0 { cyan } else { magenta },
                dim: 0.9,
                pan,
                tilt,
                gobo: 28,
                ..Default::default()
            };
        }
        for &id in washes.iter().chain(spots.iter()) {
            let idx = id_to_idx[&id];
            let f = &s.fixtures[idx];
            let target = if f.pos.z > 35.0 {
                v(0.0, 3.0, 44.0)
            } else if is_spot.contains(&id) {
                v(f.pos.x * 0.5, 3.0, 8.0)
            } else {
                v(f.pos.x * 0.9, 3.0, 2.0)
            };
            let (pan, tilt) = aim_fixture(f, &s.profiles[f.profile], target);
            s.fixtures[idx].home.pan = pan;
            s.fixtures[idx].home.tilt = tilt;
        }

        // --- 10 Mega-Festival Scenes ---
        let mut build_scene = |name: &str, color: [u8; 3], page: usize, flash: bool, fade: f32, merge: MergeMode, f_prog: &dyn Fn(u32, usize, &Fixture, &Profile) -> Option<Program>| -> u32 {
            let id = s.id();
            let mut looks = Looks::new();
            for (idx, f) in s.fixtures.iter().enumerate() {
                let prof = &s.profiles[f.profile];
                if let Some(p) = f_prog(f.id, idx, f, prof) {
                    looks.insert(f.id, p);
                }
            }
            s.scenes.push(Scene {
                id,
                name: name.into(),
                color,
                page,
                flash,
                fade,
                looks,
                level: 1.0,
                chase: Default::default(),
                merge,
                source_fx: None,
                ..Default::default()
            });
            id
        };

        let sc_open = build_scene("01 · Arena Opening", cyan, 0, false, 1.2, MergeMode::Ltp, &|id, idx, f, _| {
            let mut p = f.home;
            if is_beam.contains(&id) {
                p.dim = 0.88;
                p.preset_pos = Some(p_pos_fan);
                p.preset_color = Some(if idx % 2 == 0 { p_col_cyan } else { p_col_mag });
                p.preset_beam = Some(if idx % 4 == 0 { p_beam_prism } else { p_beam_sharp });
                return Some(p);
            }
            if is_wash.contains(&id) || is_pixel.contains(&id) {
                p.dim = 0.72;
                p.rgb = if idx % 2 == 0 { [24, 150, 255] } else { [140, 40, 240] };
                return Some(p);
            }
            if is_spot.contains(&id) {
                p.dim = 0.65;
                p.rgb = white;
                return Some(p);
            }
            if is_hazer.contains(&id) {
                p.dim = 0.65;
                return Some(p);
            }
            None
        });

        let sc_crown = build_scene("02 · Sky Crown", amber, 0, false, 1.5, MergeMode::Ltp, &|id, idx, f, _| {
            let mut p = f.home;
            if is_beam.contains(&id) {
                p.dim = 0.92;
                p.preset_pos = Some(p_pos_crown);
                p.preset_color = Some(if idx % 3 == 0 { p_col_white } else { p_col_gold });
                p.preset_beam = Some(p_beam_prism);
                return Some(p);
            }
            if is_wash.contains(&id) || is_spot.contains(&id) {
                p.dim = 0.65;
                p.preset_color = Some(p_col_gold);
                return Some(p);
            }
            if is_pixel.contains(&id) {
                p.dim = 0.85;
                p.rgb = amber;
                return Some(p);
            }
            None
        });

        let sc_cyber = build_scene("03 · Cyber Matrix", magenta, 0, false, 0.8, MergeMode::Ltp, &|id, idx, f, _| {
            let mut p = f.home;
            if is_beam.contains(&id) {
                p.dim = 0.95;
                p.preset_pos = Some(p_pos_cross);
                p.preset_color = Some(if idx % 2 == 0 { p_col_mag } else { p_col_cyan });
                p.preset_beam = Some(p_beam_sharp);
                return Some(p);
            }
            if is_laser.contains(&id) {
                p.dim = 0.9;
                p.rgb = [40, 255, 130];
                return Some(p);
            }
            if is_pixel.contains(&id) {
                p.dim = 1.0;
                p.set_fx(6);
                p.spread = 0.85;
                return Some(p);
            }
            if is_wash.contains(&id) {
                p.dim = 0.6;
                p.preset_color = Some(p_col_mag);
                return Some(p);
            }
            None
        });

        let sc_drop = build_scene("04 · Drop Impact", crimson, 0, false, 0.3, MergeMode::Ltp, &|id, idx, f, _| {
            let mut p = f.home;
            if is_beam.contains(&id) {
                p.dim = 1.0;
                p.preset_pos = Some(p_pos_crowd);
                p.preset_color = Some(if idx % 2 == 0 { p_col_red } else { p_col_white });
                p.preset_beam = Some(p_beam_sharp);
                p.set_fx(8);
                p.beats = 1.0;
                return Some(p);
            }
            if is_strobe.contains(&id) {
                p.dim = 0.9;
                p.strobe = 0.85;
                p.rgb = white;
                return Some(p);
            }
            if is_co2.contains(&id) || is_spark.contains(&id) || is_flame.contains(&id) {
                p.dim = 0.95;
                return Some(p);
            }
            if is_laser.contains(&id) || is_wash.contains(&id) {
                p.dim = 0.9;
                p.rgb = crimson;
                return Some(p);
            }
            None
        });

        let sc_wings = build_scene("05 · Wings Wave", [90, 175, 255], 0, false, 1.0, MergeMode::Ltp, &|id, idx, f, _| {
            let mut p = f.home;
            if is_beam.contains(&id) {
                p.dim = 0.92;
                p.preset_pos = Some(p_pos_fan);
                p.preset_color = Some(if idx % 4 < 2 { p_col_cyan } else { p_col_white });
                p.preset_beam = Some(p_beam_sharp);
                p.set_fx(3);
                p.beats = 4.0;
                p.size = 0.45;
                p.spread = 0.7;
                p.matricks = Some(Matricks { groups: 4, blocks: 2, wings: 2, form: 0, phase: 0. });
                return Some(p);
            }
            if is_wash.contains(&id) {
                p.dim = 0.75;
                p.preset_color = Some(p_col_cyan);
                p.preset_beam = Some(p_beam_soft);
                return Some(p);
            }
            None
        });

        let sc_acoustic = build_scene("06 · Intimate Ballad", [255, 204, 145], 0, false, 2.0, MergeMode::Ltp, &|id, idx, f, _| {
            let mut p = f.home;
            if is_spot.contains(&id) {
                p.dim = 0.85;
                p.rgb = [255, 214, 165];
                p.zoom = 0.35;
                return Some(p);
            }
            if is_wash.contains(&id) {
                p.dim = 0.38;
                p.rgb = [255, 155, 72];
                p.preset_beam = Some(p_beam_soft);
                return Some(p);
            }
            if is_beam.contains(&id) {
                p.dim = if idx % 6 == 0 { 0.42 } else { 0.0 };
                p.preset_pos = Some(p_pos_cross);
                p.preset_color = Some(p_col_gold);
                return Some(p);
            }
            None
        });

        let sc_rainbow = build_scene("07 · Rainbow Prism", [120, 240, 170], 0, false, 1.0, MergeMode::Ltp, &|id, _, f, _| {
            let mut p = f.home;
            if is_beam.contains(&id) {
                p.dim = 0.94;
                p.preset_pos = Some(p_pos_crown);
                p.preset_beam = Some(p_beam_prism);
                p.set_fx(6);
                p.beats = 8.0;
                p.spread = 1.0;
                p.matricks = Some(Matricks { groups: 8, blocks: 1, wings: 2, form: 0, phase: 0. });
                return Some(p);
            }
            if is_wash.contains(&id) || is_pixel.contains(&id) {
                p.dim = 0.85;
                p.set_fx(6);
                p.beats = 8.0;
                p.spread = 1.0;
                return Some(p);
            }
            None
        });

        let sc_blackout = build_scene("08 · Blackout Reset", [32, 34, 44], 0, false, 0.4, MergeMode::Ltp, &|id, _, f, prof| {
            let _ = (id, f, prof);
            Some(Program { dim: 0., ..Default::default() })
        });

        // Page 2: Bumps & FX Overlays (HTP / Flash)
        let _sc_blinder_flash = build_scene("Flash · Crowd Blinders", [255, 224, 160], 1, true, 0.1, MergeMode::Htp, &|id, _, _, _| {
            if is_blinder.contains(&id) || is_spot.contains(&id) {
                Some(Program { dim: 1.0, rgb: [255, 210, 140], ..Default::default() })
            } else {
                None
            }
        });
        let sc_pyro_fx = build_scene("FX · Full Pyro + CO2", [255, 110, 40], 1, false, 0.15, MergeMode::Htp, &|id, _, _, _| {
            if is_co2.contains(&id) || is_spark.contains(&id) || is_flame.contains(&id) {
                Some(Program { dim: 1.0, ..Default::default() })
            } else {
                None
            }
        });

        // --- 8-Cue List ---
        let cues_spec = [
            (sc_open, "Arena Opening", 0.0, 0.0, 1.2, 6.0, false, 0),
            (sc_crown, "Sky Crown Build", 6.0, 0.0, 1.5, 6.0, false, 0),
            (sc_wings, "MAtricks Wings Wave", 12.0, 0.0, 1.0, 6.0, false, 0),
            (sc_blackout, "Suspense Dark", 18.0, 0.0, 0.4, 2.0, false, 0),
            (sc_drop, "Main Drop Impact (MIB)", 20.0, 0.2, 0.3, 6.0, true, 0),
            (sc_cyber, "Cyber Matrix", 26.0, 0.0, 0.8, 6.0, false, 0),
            (sc_acoustic, "Intimate Solo", 32.0, 0.0, 2.0, 6.0, false, 0),
            (sc_rainbow, "Finale Rainbow (MIB)", 38.0, 0.0, 1.0, 8.0, true, 0),
        ];
        for (scene, name, at, delay, fade, hold, mib, track) in cues_spec {
            s.cues.push(Cue {
                scene,
                name: name.into(),
                at,
                fade,
                hold,
                follow: false,
                track,
                timed: true,
                action: CueAction::Look,
                delay,
                pos_fade: None,
                color_fade: None,
                out_fade: None,
                mib,
                ..Default::default()
            });
        }
        let _ = sc_pyro_fx;

        s.on_air.push(sc_open);
        for f in &mut s.fixtures {
            f.home.dim = 0.;
        }
        s
    }
}
