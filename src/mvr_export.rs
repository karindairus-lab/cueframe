//! Pure-Rust MVR 1.6 exporter (P2.2).

use crate::gdtf_export::{export_profiles_gdtf, new_uuid_v4, suggested_gdtf_filename};
use crate::model::{Fixture, Object, Profile, Show, V};
use crate::xml_io::XmlNode;
use crate::zip_io::ZipWriter;
use std::collections::{BTreeMap, BTreeSet};

pub fn export_mvr(show: &mut Show) -> Result<Vec<u8>, String> {
    // Ensure every fixture and object has a persistent UUIDv4
    for f in &mut show.fixtures {
        if f.mvr_uuid.trim().is_empty() {
            f.mvr_uuid = new_uuid_v4();
        }
    }
    for o in &mut show.stage.objects {
        if o.mvr_uuid.trim().is_empty() {
            o.mvr_uuid = new_uuid_v4();
        }
    }

    let mut zip = ZipWriter::new();
    let mut gdtf_files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut profile_to_gdtf: BTreeMap<usize, String> = BTreeMap::new();

    for (p_idx, prof) in show.profiles.iter().enumerate() {
        let fname = if !prof.gdtf_spec.trim().is_empty() {
            let s = prof.gdtf_spec.trim();
            if s.to_ascii_lowercase().ends_with(".gdtf") {
                s.to_string()
            } else {
                format!("{s}.gdtf")
            }
        } else {
            suggested_gdtf_filename(prof)
        };
        if !gdtf_files.contains_key(&fname) {
            // Collect all profiles sharing this gdtf_spec / filename so multi-break/mode GDTFs stay together
            let group: Vec<&Profile> = show
                .profiles
                .iter()
                .filter(|p| {
                    let pf = if !p.gdtf_spec.trim().is_empty() {
                        let s = p.gdtf_spec.trim();
                        if s.to_ascii_lowercase().ends_with(".gdtf") {
                            s.to_string()
                        } else {
                            format!("{s}.gdtf")
                        }
                    } else {
                        suggested_gdtf_filename(p)
                    };
                    pf == fname
                })
                .collect();
            let bytes = export_profiles_gdtf(&group)?;
            gdtf_files.insert(fname.clone(), bytes);
        }
        profile_to_gdtf.insert(p_idx, fname);
    }

    // Regroup multi-break fixtures sharing mvr_uuid
    let mut by_uuid: BTreeMap<String, Vec<&Fixture>> = BTreeMap::new();
    let mut uuid_order: Vec<String> = Vec::new();
    for f in &show.fixtures {
        if !by_uuid.contains_key(&f.mvr_uuid) {
            uuid_order.push(f.mvr_uuid.clone());
        }
        by_uuid.entry(f.mvr_uuid.clone()).or_default().push(f);
    }

    // Group by layer name
    let mut layers_fixtures: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for u in &uuid_order {
        let group = &by_uuid[u];
        let layer = group
            .first()
            .map(|f| f.mvr_layer.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("Default")
            .to_string();
        layers_fixtures.entry(layer).or_default().push(u.clone());
    }

    let mut layers_objects: BTreeMap<String, Vec<&Object>> = BTreeMap::new();
    for o in &show.stage.objects {
        if o.triangles.is_empty() {
            continue;
        }
        let layer = if o.mvr_layer.trim().is_empty() {
            "Scenery".to_string()
        } else {
            o.mvr_layer.trim().to_string()
        };
        layers_objects.entry(layer).or_default().push(o);
    }

    let mut all_layers: BTreeSet<String> = BTreeSet::new();
    all_layers.extend(layers_fixtures.keys().cloned());
    all_layers.extend(layers_objects.keys().cloned());
    if all_layers.is_empty() {
        all_layers.insert("Default".to_string());
    }

    let mut classes_set: BTreeSet<String> = BTreeSet::new();
    for f in &show.fixtures {
        if !f.mvr_class.trim().is_empty() {
            classes_set.insert(f.mvr_class.trim().to_string());
        }
    }
    for o in &show.stage.objects {
        if !o.mvr_class.trim().is_empty() {
            classes_set.insert(o.mvr_class.trim().to_string());
        }
    }

    let mut layers_node = XmlNode::new("Layers");
    let mut mesh_counter = 0usize;

    for layer_name in &all_layers {
        let mut layer_node = XmlNode::new("Layer")
            .with_attr("name", layer_name)
            .with_attr("uuid", new_uuid_v4());
        let mut child_list = XmlNode::new("ChildList");

        if let Some(f_uuids) = layers_fixtures.get(layer_name) {
            for u in f_uuids {
                let group = &by_uuid[u];
                let primary = group[0];
                let prof = show
                    .profiles
                    .get(primary.profile)
                    .ok_or_else(|| "Missing profile during MVR export.".to_string())?;
                let gdtf_spec = &profile_to_gdtf[&primary.profile];
                let mode_name = if !prof.gdtf_mode.trim().is_empty() {
                    prof.gdtf_mode.trim().to_string()
                } else if let Some((_, m)) = prof.name.split_once(" · ") {
                    m.trim().to_string()
                } else {
                    "Standard".to_string()
                };

                let clean_name = primary
                    .name
                    .split(" · Break ")
                    .next()
                    .unwrap_or(&primary.name)
                    .trim();
                let mut fx_node = XmlNode::new("Fixture")
                    .with_attr("name", clean_name)
                    .with_attr("uuid", &primary.mvr_uuid);
                fx_node.children.push(XmlNode {
                    tag: "Matrix".into(),
                    attrs: vec![],
                    text: format_mvr_matrix(primary.pos, primary.rot),
                    children: vec![],
                });
                fx_node.children.push(XmlNode {
                    tag: "GDTFSpec".into(),
                    attrs: vec![],
                    text: gdtf_spec.clone(),
                    children: vec![],
                });
                fx_node.children.push(XmlNode {
                    tag: "GDTFMode".into(),
                    attrs: vec![],
                    text: mode_name,
                    children: vec![],
                });
                if !primary.fixture_id.trim().is_empty() {
                    fx_node.children.push(XmlNode {
                        tag: "FixtureID".into(),
                        attrs: vec![],
                        text: primary.fixture_id.trim().to_string(),
                        children: vec![],
                    });
                }
                if !primary.mvr_class.trim().is_empty() {
                    fx_node.children.push(XmlNode {
                        tag: "Classing".into(),
                        attrs: vec![],
                        text: primary.mvr_class.trim().to_string(),
                        children: vec![],
                    });
                }

                let mut addrs_node = XmlNode::new("Addresses");
                for f in group {
                    if f.is_unpatched() {
                        continue;
                    }
                    let br_idx = show
                        .profiles
                        .get(f.profile)
                        .map(|p| p.dmx_break.max(1) - 1)
                        .unwrap_or(0);
                    addrs_node.children.push(XmlNode {
                        tag: "Address".into(),
                        attrs: vec![("break".into(), br_idx.to_string())],
                        text: format!("{}.{}", f.universe, f.address),
                        children: vec![],
                    });
                }
                fx_node.children.push(addrs_node);
                child_list.children.push(fx_node);
            }
        }

        if let Some(objs) = layers_objects.get(layer_name) {
            for o in objs {
                mesh_counter += 1;
                let mesh_file = format!("mesh_{mesh_counter}.3ds");
                let bytes_3ds = write_3ds_mesh(&o.name, &o.triangles, o.size)?;
                zip.add_stored(&mesh_file, &bytes_3ds)?;

                let tag = match o.kind.as_str() {
                    "Truss" | "Truss ring" | "Goalpost truss" | "Arched roof truss"
                    | "Gable roof truss" | "Tower" | "Corner" => "Truss",
                    "LED wall" | "LED floor" | "LED dance floor" => "VideoScreen",
                    _ => "SceneObject",
                };
                let mut obj_node = XmlNode::new(tag)
                    .with_attr("name", &o.name)
                    .with_attr("uuid", &o.mvr_uuid);
                obj_node.children.push(XmlNode {
                    tag: "Matrix".into(),
                    attrs: vec![],
                    text: format_mvr_matrix(o.pos, o.rot),
                    children: vec![],
                });
                if !o.mvr_class.trim().is_empty() {
                    obj_node.children.push(XmlNode {
                        tag: "Classing".into(),
                        attrs: vec![],
                        text: o.mvr_class.trim().to_string(),
                        children: vec![],
                    });
                }
                let mut geos = XmlNode::new("Geometries");
                geos.children
                    .push(XmlNode::new("Geometry3D").with_attr("fileName", &mesh_file));
                obj_node.children.push(geos);
                child_list.children.push(obj_node);
            }
        }

        layer_node.children.push(child_list);
        layers_node.children.push(layer_node);
    }

    let mut scene_node = XmlNode::new("Scene");
    if !classes_set.is_empty() {
        let mut aux = XmlNode::new("AUXData");
        let mut classes = XmlNode::new("Classes");
        for cname in &classes_set {
            classes.children.push(
                XmlNode::new("Class")
                    .with_attr("name", cname)
                    .with_attr("uuid", new_uuid_v4()),
            );
        }
        aux.children.push(classes);
        scene_node.children.push(aux);
    }
    scene_node.children.push(layers_node);

    let mut root = XmlNode::new("GeneralSceneDescription")
        .with_attr("verMajor", "1")
        .with_attr("verMinor", "6")
        .with_attr("provider", "Lumora");
    root.children.push(scene_node);

    let xml_doc = root.to_xml_document();
    zip.add_stored("GeneralSceneDescription.xml", xml_doc.as_bytes())?;
    for (gname, gbytes) in gdtf_files {
        zip.add_stored(&gname, &gbytes)?;
    }
    Ok(zip.finish())
}

/// Exact inverse of `interchange::mvr_pose`:
/// `t_mvr = (x*1000, -z*1000, y*1000)` and `M_mvr = R_z(rot.y) * R_y(-rot.z) * R_x(rot.x)`.
pub fn format_mvr_matrix(pos: V, rot: V) -> String {
    let (sx, cx) = rot.x.to_radians().sin_cos();
    let (sy, cy) = rot.y.to_radians().sin_cos();
    let (sz, cz) = rot.z.to_radians().sin_cos();

    let c0 = [cy * cz, sy * cz, sz];
    let c1 = [-cy * sz * sx - sy * cx, -sy * sz * sx + cy * cx, cz * sx];
    let c2 = [-cy * sz * cx + sy * sx, -sy * sz * cx - cy * sx, cz * cx];
    let t = [pos.x * 1000.0, -pos.z * 1000.0, pos.y * 1000.0];

    format!(
        "{{{:.6},{:.6},{:.6}}}{{{:.6},{:.6},{:.6}}}{{{:.6},{:.6},{:.6}}}{{{:.6},{:.6},{:.6}}}",
        c0[0], c0[1], c0[2],
        c1[0], c1[1], c1[2],
        c2[0], c2[1], c2[2],
        t[0], t[1], t[2]
    )
}

fn write_3ds_mesh(name: &str, tris: &[[V; 3]], size: V) -> Result<Vec<u8>, String> {
    if tris.is_empty() || tris.len() > 21845 {
        return Err("3DS mesh triangle count out of u16 vertex range.".to_string());
    }
    let v_count = (tris.len() * 3) as u16;
    let f_count = tris.len() as u16;

    let mut vert_chunk = Vec::with_capacity(8 + v_count as usize * 12);
    vert_chunk.extend_from_slice(&0x4110u16.to_le_bytes());
    vert_chunk.extend_from_slice(&(8u32 + v_count as u32 * 12).to_le_bytes());
    vert_chunk.extend_from_slice(&v_count.to_le_bytes());
    for tri in tris {
        for v in tri {
            let mx = v.x * size.x * 1000.0;
            let my = -v.z * size.z * 1000.0;
            let mz = v.y * size.y * 1000.0;
            vert_chunk.extend_from_slice(&mx.to_le_bytes());
            vert_chunk.extend_from_slice(&my.to_le_bytes());
            vert_chunk.extend_from_slice(&mz.to_le_bytes());
        }
    }

    let mut face_chunk = Vec::with_capacity(8 + f_count as usize * 8);
    face_chunk.extend_from_slice(&0x4120u16.to_le_bytes());
    face_chunk.extend_from_slice(&(8u32 + f_count as u32 * 8).to_le_bytes());
    face_chunk.extend_from_slice(&f_count.to_le_bytes());
    for i in 0..f_count {
        let base = i * 3;
        face_chunk.extend_from_slice(&base.to_le_bytes());
        face_chunk.extend_from_slice(&(base + 1).to_le_bytes());
        face_chunk.extend_from_slice(&(base + 2).to_le_bytes());
        face_chunk.extend_from_slice(&0x0007u16.to_le_bytes());
    }

    let mut trimesh = Vec::with_capacity(6 + vert_chunk.len() + face_chunk.len());
    trimesh.extend_from_slice(&0x4100u16.to_le_bytes());
    trimesh.extend_from_slice(&(6u32 + vert_chunk.len() as u32 + face_chunk.len() as u32).to_le_bytes());
    trimesh.extend_from_slice(&vert_chunk);
    trimesh.extend_from_slice(&face_chunk);

    let obj_name = name.as_bytes();
    let mut obj_chunk = Vec::with_capacity(7 + obj_name.len() + trimesh.len());
    obj_chunk.extend_from_slice(&0x4000u16.to_le_bytes());
    obj_chunk.extend_from_slice(&(7u32 + obj_name.len() as u32 + trimesh.len() as u32).to_le_bytes());
    obj_chunk.extend_from_slice(obj_name);
    obj_chunk.push(0);
    obj_chunk.extend_from_slice(&trimesh);

    let mut edit3ds = Vec::with_capacity(6 + obj_chunk.len());
    edit3ds.extend_from_slice(&0x3D3Du16.to_le_bytes());
    edit3ds.extend_from_slice(&(6u32 + obj_chunk.len() as u32).to_le_bytes());
    edit3ds.extend_from_slice(&obj_chunk);

    let mut main3ds = Vec::with_capacity(6 + edit3ds.len());
    main3ds.extend_from_slice(&0x4D4Du16.to_le_bytes());
    main3ds.extend_from_slice(&(6u32 + edit3ds.len() as u32).to_le_bytes());
    main3ds.extend_from_slice(&edit3ds);
    Ok(main3ds)
}
