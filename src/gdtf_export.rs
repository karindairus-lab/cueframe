//! Pure-Rust GDTF 1.2 exporter (P1.5).

use crate::model::{
    lumora_mat3x4_to_gdtf_mat4, ChannelFunction, GeometryKind, Profile, ShutterMode,
};
use crate::xml_io::XmlNode;
use crate::zip_io::ZipWriter;
use std::collections::{BTreeMap, BTreeSet};

pub fn new_uuid_v4() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::fill(&mut b);
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

pub fn sanitize_gdtf_name(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c == '.' || c == '/' || c == '\\' {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        "Node".to_string()
    } else {
        trimmed.to_string()
    }
}

fn sanitize_filename_part(raw: &str, fallback: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn suggested_gdtf_filename(profile: &Profile) -> String {
    let mfg = if profile.manufacturer.trim().is_empty() {
        "Lumora"
    } else {
        profile.manufacturer.trim()
    };
    let model = if profile.model_name.trim().is_empty() {
        profile
            .name
            .split(" · ")
            .next()
            .unwrap_or(&profile.name)
            .trim()
    } else {
        profile.model_name.trim()
    };
    format!(
        "{}@{}.gdtf",
        sanitize_filename_part(mfg, "Lumora"),
        sanitize_filename_part(model, "Fixture")
    )
}

pub fn srgb_to_cie_xyy(rgb: [u8; 3]) -> [f32; 3] {
    let lin = |c: u8| -> f32 {
        let s = c as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    let r = lin(rgb[0]);
    let g = lin(rgb[1]);
    let b = lin(rgb[2]);
    let x = 0.4124 * r + 0.3576 * g + 0.1805 * b;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = 0.0193 * r + 0.1192 * g + 0.9505 * b;
    let sum = x + y + z;
    if sum <= 1e-6 {
        [0.3127, 0.3290, 0.0]
    } else {
        [x / sum, y / sum, (y * 100.0).clamp(0.0, 100.0)]
    }
}

fn format_mat4(m: [f32; 16]) -> String {
    format!(
        "{{{:.6},{:.6},{:.6},{:.6}}}{{{:.6},{:.6},{:.6},{:.6}}}{{{:.6},{:.6},{:.6},{:.6}}}{{{:.6},{:.6},{:.6},{:.6}}}",
        m[0], m[1], m[2], m[3],
        m[4], m[5], m[6], m[7],
        m[8], m[9], m[10], m[11],
        m[12], m[13], m[14], m[15]
    )
}

fn gdtf_attr_for_lumora(attr: &str) -> (&'static str, &'static str, &'static str) {
    // Returns (GDTF Attribute, Feature, ActivationGroup)
    match attr {
        "pan" | "panFine" => ("Pan", "Position.PanTilt", "PanTilt"),
        "tilt" | "tiltFine" => ("Tilt", "Position.PanTilt", "PanTilt"),
        "dimmer" | "dimmerFine" => ("Dimmer", "Dimmer.Dimmer", "Dimmer"),
        "strobe" => ("Shutter1", "Beam.Beam", "Shutter"),
        "red" | "redFine" => ("ColorAdd_R", "Color.RGB", "ColorRGB"),
        "green" | "greenFine" => ("ColorAdd_G", "Color.RGB", "ColorRGB"),
        "blue" | "blueFine" => ("ColorAdd_B", "Color.RGB", "ColorRGB"),
        "white" => ("ColorAdd_W", "Color.RGB", "ColorRGB"),
        "amber" => ("ColorAdd_A", "Color.RGB", "ColorRGB"),
        "uv" => ("ColorAdd_UV", "Color.RGB", "ColorRGB"),
        "cyan" | "cyanFine" => ("ColorSub_C", "Color.CMY", "ColorCMY"),
        "magenta" | "magentaFine" => ("ColorSub_M", "Color.CMY", "ColorCMY"),
        "yellow" | "yellowFine" => ("ColorSub_Y", "Color.CMY", "ColorCMY"),
        "cto" => ("CTO", "Color.ColorCorrection", "Color"),
        "ctb" => ("CTB", "Color.ColorCorrection", "Color"),
        "ctc" => ("CTC", "Color.ColorCorrection", "Color"),
        "colorWheel" => ("Color1", "Color.Color", "Color"),
        "gobo" => ("Gobo1", "Gobo.Gobo", "Gobo1"),
        "gobo2" => ("Gobo2", "Gobo.Gobo", "Gobo2"),
        "goboRotation" | "goboRotationFine" => ("Gobo1PosRotate", "Gobo.Gobo", "Gobo1"),
        "prism" => ("Prism1", "Beam.Beam", "Prism1"),
        "prismRotation" | "prismRotationFine" => ("Prism1PosRotate", "Beam.Beam", "Prism1"),
        "zoom" | "zoomFine" => ("Zoom", "Focus.Focus", "Focus"),
        "focus" | "focusFine" => ("Focus", "Focus.Focus", "Focus"),
        "iris" => ("Iris", "Beam.Beam", "Beam"),
        "frost" => ("Frost1", "Beam.Beam", "Beam"),
        "animation" => ("AnimationWheel1", "Gobo.Gobo", "Gobo"),
        "speed" => ("PositionMSpeed", "Control.Control", "Control"),
        "blade1" => ("Shaper1", "Shapers.Shapers", "Shapers"),
        "blade2" => ("Shaper2", "Shapers.Shapers", "Shapers"),
        "blade3" => ("Shaper3", "Shapers.Shapers", "Shapers"),
        "blade4" => ("Shaper4", "Shapers.Shapers", "Shapers"),
        "bladeRot" => ("ShaperRot", "Shapers.Shapers", "Shapers"),
        "lamp" => ("LampOn", "Control.Control", "Control"),
        "reset" => ("FixtureGlobalReset", "Control.Control", "Control"),
        "fog" | "haze" => ("Fog1", "Control.Control", "Control"),
        _ => ("NoFeature", "Control.Control", "Control"),
    }
}

pub fn export_profile_gdtf(profile: &Profile) -> Result<Vec<u8>, String> {
    export_profiles_gdtf(&[profile])
}

pub fn export_profiles_gdtf(profiles: &[&Profile]) -> Result<Vec<u8>, String> {
    let primary = profiles
        .first()
        .copied()
        .ok_or_else(|| "No profile provided for GDTF export.".to_string())?;

    let mfg = if primary.manufacturer.trim().is_empty() {
        "Lumora"
    } else {
        primary.manufacturer.trim()
    };
    let model = if primary.model_name.trim().is_empty() {
        primary
            .name
            .split(" · ")
            .next()
            .unwrap_or(&primary.name)
            .trim()
    } else {
        primary.model_name.trim()
    };
    let ft_id = if primary.fixture_type_id.trim().is_empty() {
        new_uuid_v4()
    } else {
        primary.fixture_type_id.trim().to_string()
    };

    let mut zip = ZipWriter::new();
    let mut used_attrs: BTreeMap<String, (&'static str, &'static str)> = BTreeMap::new();
    let mut wheel_pngs: BTreeMap<String, Vec<u8>> = BTreeMap::new();

    // Build <Wheels>
    let mut wheels_node = XmlNode::new("Wheels");
    if !primary.wheels.is_empty() {
        for wh in &primary.wheels {
            let mut wh_node = XmlNode::new("Wheel").with_attr("Name", sanitize_gdtf_name(&wh.name));
            for sl in &wh.slots {
                let mut sl_node =
                    XmlNode::new("Slot").with_attr("Name", sanitize_gdtf_name(&sl.name));
                if let Some(xyy) = sl.color_xyy {
                    sl_node.set_attr("Color", format!("{:.4},{:.4},{:.4}", xyy[0], xyy[1], xyy[2]));
                } else if let Some(rgb) = sl.rgb {
                    let xyy = srgb_to_cie_xyy(rgb);
                    sl_node.set_attr("Color", format!("{:.4},{:.4},{:.4}", xyy[0], xyy[1], xyy[2]));
                }
                if let Some(ref img) = sl.image {
                    if let Some(png) = img.png_bytes() {
                        let base = if sl.media_name.trim().is_empty() {
                            sanitize_filename_part(&sl.name, "slot")
                        } else {
                            sanitize_filename_part(
                                sl.media_name.trim_end_matches(".png"),
                                "slot",
                            )
                        };
                        sl_node.set_attr("MediaFileName", &base);
                        wheel_pngs.insert(format!("wheels/{base}.png"), png);
                    }
                }
                for fi in 0..sl.facets {
                    sl_node
                        .children
                        .push(XmlNode::new("Facet").with_attr("Color", "0.3127,0.3290,100.0")
                            .with_attr("Rotation", format!("{{1,0,0}}{{0,1,0}}{{0,0,1}}")));
                    let _ = fi;
                }
                wh_node.children.push(sl_node);
            }
            wheels_node.children.push(wh_node);
        }
    } else {
        if !primary.wheel.is_empty() {
            let mut cw = XmlNode::new("Wheel").with_attr("Name", "ColorWheel");
            for (idx, (_, rgb)) in primary.wheel.iter().enumerate() {
                let xyy = srgb_to_cie_xyy(*rgb);
                cw.children.push(
                    XmlNode::new("Slot")
                        .with_attr("Name", format!("Color {}", idx + 1))
                        .with_attr("Color", format!("{:.4},{:.4},{:.4}", xyy[0], xyy[1], xyy[2])),
                );
            }
            wheels_node.children.push(cw);
        }
        if !primary.gobos.is_empty() {
            let mut gw = XmlNode::new("Wheel").with_attr("Name", "GoboWheel");
            for (idx, g) in primary.gobos.iter().enumerate() {
                let mut sl = XmlNode::new("Slot").with_attr("Name", sanitize_gdtf_name(&g.gobo));
                if let Some(ref img) = g.image {
                    if let Some(png) = img.png_bytes() {
                        let base = format!("gobo_{}_{}", idx + 1, sanitize_filename_part(&g.gobo, "slot"));
                        sl.set_attr("MediaFileName", &base);
                        wheel_pngs.insert(format!("wheels/{base}.png"), png);
                    }
                }
                gw.children.push(sl);
            }
            wheels_node.children.push(gw);
        }
    }

    // Build <Geometries>
    let mut geometries_node = XmlNode::new("Geometries");
    if !primary.geometries.is_empty() {
        // Reconstruct tree from flat arena
        fn build_geom_xml(
            nodes: &[crate::model::GeometryNode],
            idx: usize,
        ) -> XmlNode {
            let g = &nodes[idx];
            let tag = match g.kind {
                GeometryKind::Normal => "Geometry",
                GeometryKind::Axis => "Axis",
                GeometryKind::Head => "Head",
                GeometryKind::Beam => "Beam",
                GeometryKind::Filter | GeometryKind::FilterBeam => "FilterBeam",
                GeometryKind::FilterColor => "FilterColor",
                GeometryKind::FilterGobo => "FilterGobo",
                GeometryKind::FilterShaper => "FilterShaper",
                GeometryKind::Reference => "GeometryReference",
                GeometryKind::Media => "MediaServerLayer",
                GeometryKind::Display => "Display",
                GeometryKind::Laser => "Laser",
                GeometryKind::Other => "Geometry",
            };
            let mut x = XmlNode::new(tag)
                .with_attr("Name", sanitize_gdtf_name(&g.name))
                .with_attr("Position", format_mat4(lumora_mat3x4_to_gdtf_mat4(g.matrix)));
            if g.kind == GeometryKind::Reference && !g.ref_geometry.is_empty() {
                x.set_attr("Geometry", sanitize_gdtf_name(&g.ref_geometry));
                for br in &g.breaks {
                    x.children.push(
                        XmlNode::new("Break")
                            .with_attr("DMXBreak", br.dmx_break.to_string())
                            .with_attr("DMXOffset", br.dmx_offset.to_string()),
                    );
                }
            }
            if let Some(ref b) = g.beam {
                if b.luminous_flux_lm > 0.0 {
                    x.set_attr("LuminousFlux", format!("{:.1}", b.luminous_flux_lm));
                }
                if b.beam_angle_deg > 0.0 {
                    x.set_attr("BeamAngle", format!("{:.2}", b.beam_angle_deg));
                }
                if b.field_angle_deg > 0.0 {
                    x.set_attr("FieldAngle", format!("{:.2}", b.field_angle_deg));
                }
                if b.color_temp_k > 0.0 {
                    x.set_attr("ColorTemperature", format!("{:.0}", b.color_temp_k));
                }
            }
            for (ci, child) in nodes.iter().enumerate() {
                if child.parent == Some(idx) {
                    x.children.push(build_geom_xml(nodes, ci));
                }
            }
            x
        }
        for (i, g) in primary.geometries.iter().enumerate() {
            if g.parent.is_none() {
                geometries_node
                    .children
                    .push(build_geom_xml(&primary.geometries, i));
            }
        }
    } else {
        let mut beam = XmlNode::new("Beam").with_attr("Name", "Beam");
        let (bf, ff) = primary.effective_beam_field_deg();
        beam.set_attr("LuminousFlux", format!("{:.1}", primary.effective_lumens()));
        beam.set_attr("BeamAngle", format!("{:.2}", bf));
        beam.set_attr("FieldAngle", format!("{:.2}", ff));
        if primary.color_temp_k > 0.0 {
            beam.set_attr("ColorTemperature", format!("{:.0}", primary.color_temp_k));
        }
        let mut head = XmlNode::new("Head").with_attr("Name", "Head");
        head.children.push(beam);
        let mut body = XmlNode::new("Geometry").with_attr("Name", "Body");
        body.children.push(head);
        geometries_node.children.push(body);
    }

    let root_geom_name = geometries_node
        .children
        .first()
        .and_then(|g| g.attr("Name"))
        .unwrap_or("Body")
        .to_string();

    // Build <DMXModes>
    let mut modes_node = XmlNode::new("DMXModes");
    for (mi, prof) in profiles.iter().enumerate() {
        let mode_label = if !prof.gdtf_mode.trim().is_empty() {
            prof.gdtf_mode.trim().to_string()
        } else if let Some((_, m)) = prof.name.split_once(" · ") {
            m.trim().to_string()
        } else if profiles.len() == 1 {
            "Standard".to_string()
        } else {
            format!("Mode {}", mi + 1)
        };
        let mut mode_node = XmlNode::new("DMXMode")
            .with_attr("Name", sanitize_gdtf_name(&mode_label))
            .with_attr("Geometry", &root_geom_name);
        let mut dmx_channels_node = XmlNode::new("DMXChannels");

        if !prof.channel_functions.is_empty() {
            // Group ChannelFunctions by (geometry, offsets)
            let mut groups: BTreeMap<(Vec<u16>, String), Vec<&ChannelFunction>> = BTreeMap::new();
            for cf in &prof.channel_functions {
                if cf.offsets.is_empty() {
                    continue;
                }
                groups
                    .entry((cf.offsets.clone(), cf.geometry.clone()))
                    .or_default()
                    .push(cf);
            }
            for ((offsets, geom), cfs) in groups {
                let width = offsets.len().clamp(1, 4);
                let off_str: Vec<String> = offsets.iter().map(|o| (o + 1).to_string()).collect();
                let first_cf = cfs[0];
                let (g_attr, feat, act) = gdtf_attr_for_lumora(
                    crate::interchange::attr(&first_cf.attribute),
                );
                let attr_name = if g_attr == "NoFeature" && !first_cf.attribute.is_empty() {
                    sanitize_gdtf_name(&first_cf.attribute)
                } else {
                    g_attr.to_string()
                };
                used_attrs.insert(attr_name.clone(), (feat, act));

                let ch_geom = if geom.is_empty() {
                    root_geom_name.clone()
                } else {
                    sanitize_gdtf_name(&geom)
                };
                let mut dmx_ch = XmlNode::new("DMXChannel")
                    .with_attr("DMXBreak", prof.dmx_break.max(1).to_string())
                    .with_attr("Offset", off_str.join(","))
                    .with_attr("Default", format!("{}/{}", first_cf.default_dmx, width))
                    .with_attr("Geometry", &ch_geom);
                let mut lc = XmlNode::new("LogicalChannel").with_attr("Attribute", &attr_name);
                for cf in cfs {
                    let (cf_ga, cf_feat, cf_act) =
                        gdtf_attr_for_lumora(crate::interchange::attr(&cf.attribute));
                    let cf_attr_name = if cf_ga == "NoFeature" && !cf.attribute.is_empty() {
                        sanitize_gdtf_name(&cf.attribute)
                    } else {
                        cf_ga.to_string()
                    };
                    used_attrs.insert(cf_attr_name.clone(), (cf_feat, cf_act));

                    let mut cf_node = XmlNode::new("ChannelFunction")
                        .with_attr("Name", sanitize_gdtf_name(&cf.name))
                        .with_attr("Attribute", &cf_attr_name)
                        .with_attr("DMXFrom", format!("{}/{}", cf.dmx_from, width))
                        .with_attr("Default", format!("{}/{}", cf.default_dmx, width));
                    if let Some(pf) = cf.phys_from {
                        cf_node.set_attr("PhysicalFrom", format!("{pf:.4}"));
                    }
                    if let Some(pt) = cf.phys_to {
                        cf_node.set_attr("PhysicalTo", format!("{pt:.4}"));
                    }
                    if let Some(rf) = cf.real_fade {
                        cf_node.set_attr("RealFade", format!("{rf:.4}"));
                    }
                    if let Some(ra) = cf.real_accel {
                        cf_node.set_attr("RealAcceleration", format!("{ra:.4}"));
                    }
                    if !cf.wheel.is_empty() {
                        cf_node.set_attr("Wheel", sanitize_gdtf_name(&cf.wheel));
                    }
                    for cs in &cf.sets {
                        let mut cs_node = XmlNode::new("ChannelSet")
                            .with_attr("Name", sanitize_gdtf_name(&cs.name))
                            .with_attr("DMXFrom", format!("{}/{}", cs.dmx_from, width));
                        if let Some(si) = cs.wheel_slot_index {
                            cs_node.set_attr("WheelSlotIndex", si.to_string());
                        }
                        cf_node.children.push(cs_node);
                    }
                    lc.children.push(cf_node);
                }
                dmx_ch.children.push(lc);
                dmx_channels_node.children.push(dmx_ch);
            }
        } else {
            // Synthesize DMXChannels from Profile.channels, merging adjacent coarse+fine pairs
            let mut i = 0usize;
            while i < prof.channels.len() {
                let ch_attr = &prof.channels[i];
                let fine_name = format!("{ch_attr}Fine");
                let has_fine = prof.channels.get(i + 1).is_some_and(|n| n == &fine_name);
                let width = if has_fine { 2 } else { 1 };
                let offset_str = if has_fine {
                    format!("{},{}", i + 1, i + 2)
                } else {
                    format!("{}", i + 1)
                };
                let def_coarse = prof.defaults.get(i).copied().unwrap_or(
                    if matches!(ch_attr.as_str(), "pan" | "tilt") {
                        128
                    } else {
                        0
                    },
                );
                let def_val = if has_fine {
                    let def_fine = prof.defaults.get(i + 1).copied().unwrap_or(0);
                    ((def_coarse as u32) << 8) | (def_fine as u32)
                } else {
                    def_coarse as u32
                };
                let (g_attr, feat, act) = gdtf_attr_for_lumora(ch_attr);
                used_attrs.insert(g_attr.to_string(), (feat, act));

                let mut dmx_ch = XmlNode::new("DMXChannel")
                    .with_attr("DMXBreak", prof.dmx_break.max(1).to_string())
                    .with_attr("Offset", offset_str)
                    .with_attr("Default", format!("{def_val}/{width}"))
                    .with_attr("Geometry", &root_geom_name);

                let mut lc = XmlNode::new("LogicalChannel").with_attr("Attribute", g_attr);
                let mut cf = XmlNode::new("ChannelFunction")
                    .with_attr("Name", sanitize_gdtf_name(ch_attr))
                    .with_attr("Attribute", g_attr)
                    .with_attr("DMXFrom", format!("0/{width}"))
                    .with_attr("Default", format!("{def_val}/{width}"));
                if ch_attr == "pan" {
                    cf.set_attr("PhysicalFrom", format!("{:.2}", -prof.pan * 0.5));
                    cf.set_attr("PhysicalTo", format!("{:.2}", prof.pan * 0.5));
                } else if ch_attr == "tilt" {
                    cf.set_attr("PhysicalFrom", format!("{:.2}", -prof.tilt * 0.5));
                    cf.set_attr("PhysicalTo", format!("{:.2}", prof.tilt * 0.5));
                } else if ch_attr == "zoom" && prof.zoom_max_deg > prof.zoom_min_deg {
                    cf.set_attr("PhysicalFrom", format!("{:.2}", prof.zoom_min_deg));
                    cf.set_attr("PhysicalTo", format!("{:.2}", prof.zoom_max_deg));
                }
                if ch_attr == "colorWheel" && !prof.wheel.is_empty() {
                    cf.set_attr("Wheel", "ColorWheel");
                    for (si, (dmx_v, _)) in prof.wheel.iter().enumerate() {
                        cf.children.push(
                            XmlNode::new("ChannelSet")
                                .with_attr("Name", format!("Color {}", si + 1))
                                .with_attr("DMXFrom", format!("{dmx_v}/1"))
                                .with_attr("WheelSlotIndex", (si + 1).to_string()),
                        );
                    }
                } else if ch_attr == "gobo" && !prof.gobos.is_empty() {
                    cf.set_attr("Wheel", "GoboWheel");
                    for (si, g) in prof.gobos.iter().enumerate() {
                        cf.children.push(
                            XmlNode::new("ChannelSet")
                                .with_attr("Name", sanitize_gdtf_name(&g.gobo))
                                .with_attr("DMXFrom", format!("{}/1", g.from))
                                .with_attr("WheelSlotIndex", (si + 1).to_string()),
                        );
                    }
                } else if ch_attr == "strobe" && !prof.shutter.is_empty() {
                    for sr in &prof.shutter {
                        let sname = match sr.kind {
                            ShutterMode::Open => "Open",
                            ShutterMode::Closed => "Closed",
                            ShutterMode::Strobe => "Strobe",
                            ShutterMode::PulseUp => "PulseUp",
                            ShutterMode::PulseDown => "PulseDown",
                            ShutterMode::Random => "Random",
                        };
                        cf.children.push(
                            XmlNode::new("ChannelSet")
                                .with_attr("Name", sname)
                                .with_attr("DMXFrom", format!("{}/1", sr.from)),
                        );
                    }
                }
                lc.children.push(cf);
                dmx_ch.children.push(lc);
                dmx_channels_node.children.push(dmx_ch);
                i += if has_fine { 2 } else { 1 };
            }
        }

        mode_node.children.push(dmx_channels_node);
        modes_node.children.push(mode_node);
    }

    // Build <AttributeDefinitions>
    let mut act_groups: BTreeSet<&'static str> = BTreeSet::new();
    let mut feat_groups: BTreeMap<&'static str, BTreeSet<&'static str>> = BTreeMap::new();
    for &(feat, act) in used_attrs.values() {
        act_groups.insert(act);
        if let Some((fg, ft)) = feat.split_once('.') {
            feat_groups.entry(fg).or_default().insert(ft);
        }
    }
    let mut act_node = XmlNode::new("ActivationGroups");
    for ag in act_groups {
        act_node
            .children
            .push(XmlNode::new("ActivationGroup").with_attr("Name", ag));
    }
    let mut fg_node = XmlNode::new("FeatureGroups");
    for (fg, fts) in feat_groups {
        let mut fg_el = XmlNode::new("FeatureGroup")
            .with_attr("Name", fg)
            .with_attr("Pretty", fg);
        for ft in fts {
            fg_el
                .children
                .push(XmlNode::new("Feature").with_attr("Name", ft));
        }
        fg_node.children.push(fg_el);
    }
    let mut attrs_node = XmlNode::new("Attributes");
    for (aname, (feat, act)) in &used_attrs {
        attrs_node.children.push(
            XmlNode::new("Attribute")
                .with_attr("Name", aname)
                .with_attr("Pretty", aname)
                .with_attr("ActivationGroup", *act)
                .with_attr("Feature", *feat),
        );
    }
    let mut attr_defs = XmlNode::new("AttributeDefinitions");
    attr_defs.children.push(act_node);
    attr_defs.children.push(fg_node);
    attr_defs.children.push(attrs_node);

    // Assemble <FixtureType>
    let mut ft_node = XmlNode::new("FixtureType")
        .with_attr("Name", sanitize_gdtf_name(model))
        .with_attr("ShortName", sanitize_gdtf_name(model))
        .with_attr("LongName", format!("{mfg} {model}"))
        .with_attr("Manufacturer", mfg)
        .with_attr("FixtureTypeID", ft_id)
        .with_attr("Description", "Exported by Lumora")
        .with_attr("Creator", "Lumora");
    ft_node.children.push(attr_defs);
    ft_node.children.push(wheels_node);
    ft_node.children.push(XmlNode::new("Models"));
    ft_node.children.push(geometries_node);
    ft_node.children.push(modes_node);

    let mut root = XmlNode::new("GDTF").with_attr("DataVersion", "1.2");
    root.children.push(ft_node);

    let desc_xml = root.to_xml_document();
    zip.add_stored("description.xml", desc_xml.as_bytes())?;
    for (path, png) in wheel_pngs {
        zip.add_stored(&path, &png)?;
    }
    Ok(zip.finish())
}

pub fn validate_gdtf_bytes(bytes: &[u8]) -> Result<(), String> {
    let modes = crate::interchange::parse_gdtf(bytes)?;
    if modes.is_empty() {
        return Err("Exported GDTF contains no DMX modes.".to_string());
    }
    Ok(())
}
