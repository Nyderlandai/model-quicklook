use std::{fs, path::PathBuf};

use base64::{Engine, engine::general_purpose::STANDARD};
use model_preview::import;
use serde_json::json;

struct Fixture(PathBuf);

impl Fixture {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("quicklook-{name}-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }

    fn file(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const ASCII_STL: &[u8] = b"solid a\nfacet normal 0 0 0\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid a\n";

#[test]
fn ascii_and_ambiguous_binary_stl_keep_flat_normals() {
    let dir = Fixture::new("stl");
    let mut binary = vec![0; 80];
    binary[..5].copy_from_slice(b"solid");
    binary.extend(1u32.to_le_bytes());
    binary.extend([0u8; 12]);
    for value in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        binary.extend(value.to_le_bytes());
    }
    binary.extend([0, 0]);
    for data in [ASCII_STL, &binary] {
        let path = dir.file("test.STL", data);
        assert!(import::is_model(&path));
        let model = import::load(&path, &[]).unwrap();
        assert_eq!(model.triangle_count(), 1);
        assert!(
            model.meshes[0]
                .vertices
                .iter()
                .all(|v| v.normal == [0.0, 0.0, 1.0])
        );
        assert_eq!(
            import::load_thumbnail_mesh(data)
                .unwrap()
                .unwrap()
                .triangle_count(),
            1
        );
    }
    binary.pop();
    assert!(import::load(&dir.file("short.stl", binary), &[]).is_err());
    assert!(import::load(&dir.file("short-text.stl", &ASCII_STL[..63]), &[]).is_err());
}

#[test]
fn ply_text_and_both_byte_orders_preserve_vertex_colors_and_quads() {
    let dir = Fixture::new("ply");
    for format in ["ascii", "binary_little_endian", "binary_big_endian"] {
        let mut data = format!(
            "ply\r\nformat {format} 1.0\r\ncomment test\r\nelement vertex 4\r\nproperty uchar red\r\nproperty float x\r\nproperty float y\r\nproperty float z\r\nproperty uchar green\r\nproperty uchar blue\r\nelement face 1\r\nproperty list uchar int vertex_indices\r\nend_header\r\n"
        ).into_bytes();
        if format == "ascii" {
            data.extend(b"255 0 0 0 0 0\n0 1 0 0 255 0\n0 1 1 0 0 255\n255 0 1 0 0 0\n4 0 1 2 3\n");
        } else {
            let little = format == "binary_little_endian";
            for (x, y, r, g, b) in [
                (0f32, 0f32, 255, 0, 0),
                (1., 0., 0, 255, 0),
                (1., 1., 0, 0, 255),
                (0., 1., 255, 0, 0),
            ] {
                data.push(r);
                for value in [x, y, 0.] {
                    data.extend(if little {
                        value.to_le_bytes()
                    } else {
                        value.to_be_bytes()
                    });
                }
                data.extend([g, b]);
            }
            data.push(4);
            for index in 0u32..4 {
                data.extend(if little {
                    index.to_le_bytes()
                } else {
                    index.to_be_bytes()
                });
            }
        }
        let model = import::load(&dir.file("颜色.PLY", &data), &[]).unwrap();
        assert_eq!(model.triangle_count(), 2);
        assert_eq!(model.meshes[0].vertices[1].color, [0., 1., 0., 1.]);
        assert_eq!(model.meshes[0].vertices[3].normal, [0., 0., 1.]);
        assert!(import::load_thumbnail_mesh(&data).unwrap().is_ok());
        data.truncate(data.len() - 4);
        assert!(import::load(&dir.file("truncated.ply", &data), &[]).is_err());
    }
}

#[test]
fn ply_mesh_without_color_uses_the_same_tint_as_stl_and_rejects_bad_faces() {
    let dir = Fixture::new("mesh");
    let head = "ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\n";
    let positions = "0 0 0\n1 0 0\n0 1 0\n";
    let mesh = format!(
        "{head}element face 1\nproperty list uchar int vertex_indices\nend_header\n{positions}"
    );
    let path = dir.file("mesh.ply", format!("{mesh}3 0 1 2\n"));
    let ply = import::load(&path, &[]).unwrap();
    let stl = import::load(&dir.file("mesh.stl", ASCII_STL), &[]).unwrap();
    assert_eq!(
        ply.meshes[0].vertices[0].color,
        stl.meshes[0].vertices[0].color
    );
    for broken in [
        format!("{mesh}3 0 1 3\n"),
        format!("{mesh}3 0 -1 2\n"),
        format!("{head}end_header\n{positions}"),
    ] {
        assert!(import::load(&dir.file("bad.ply", &broken), &[]).is_err());
        assert!(
            import::load_thumbnail_mesh(broken.as_bytes())
                .unwrap()
                .is_err()
        );
    }
}

#[test]
fn gltf_resolves_companions_and_data_uris_while_shell_uses_only_the_stream() {
    let dir = Fixture::new("gltf");
    let positions = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    let bytes: &[u8] = bytemuck::cast_slice(&positions);
    let mut json = json!({
        "asset":{"version":"2.0"},"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
        "buffers":[{"byteLength":36,"uri":"mesh%20data.bin"}],
        "bufferViews":[{"buffer":0,"byteLength":36}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}]
    });
    let path = dir.file("测试.gltf", json.to_string());
    assert!(import::is_model(&path));
    let missing = import::load(&path, &[]).err().expect("missing buffer");
    assert!(missing.to_string().contains("mesh data.bin"));
    fs::create_dir(dir.0.join("assets")).unwrap();
    let companion = dir.file("assets/mesh data.bin", bytes);
    assert_eq!(
        import::load(&path, &[companion]).unwrap().triangle_count(),
        1
    );
    dir.file("mesh data.bin", bytes);
    assert_eq!(import::load(&path, &[]).unwrap().triangle_count(), 1);
    assert!(
        import::load_thumbnail_mesh(json.to_string().as_bytes())
            .unwrap()
            .is_err()
    );
    json["buffers"][0]["uri"] = json!(format!(
        "data:application/octet-stream;base64,{}",
        STANDARD.encode(bytes)
    ));
    let text = format!("\u{feff}  {json}");
    assert_eq!(
        import::load(&dir.file("内嵌.gLtF", &text), &[])
            .unwrap()
            .triangle_count(),
        1
    );
    assert_eq!(
        import::load_thumbnail_mesh(text.as_bytes())
            .unwrap()
            .unwrap()
            .triangle_count(),
        1
    );
}

fn check_both(
    dir: &Fixture,
    filename: &str,
    bytes: &[u8],
    triangles: usize,
) -> model_preview::model::Model {
    let file = dir.file(filename, bytes);
    assert!(import::is_model(&file));
    let model = import::load(&file, &[]).unwrap();
    let thumbnail = import::load_thumbnail_mesh(bytes).unwrap().unwrap();
    for mesh in [&model, &thumbnail] {
        assert_eq!(mesh.triangle_count(), triangles);
        assert!(mesh.bounds.valid());
    }
    assert!(import::load(&dir.file(filename, &bytes[..bytes.len() / 2]), &[]).is_err());
    model
}

#[test]
fn off_accepts_comments_color_normals_and_concave_faces() {
    let dir = Fixture::new("off");
    let data = b"\xef\xbb\xbf# test\nCNOFF 5 1 0\n0 0 0 0 0 2 255 0 0 255\n2 0 0 0 0 2 0 1 0\n2 2 0 0 0 2 1 1 1\n1 1 0 0 0 2 0 1 1\n0 2 0 0 0 2 1 1 0\n5 0 1 2 3 4 # face\n";
    let model = check_both(&dir, "colors.OfF", data, 3);
    assert_eq!(model.meshes[0].vertices[0].color, [1., 0., 0., 1.]);
    assert_eq!(model.meshes[0].vertices[1].normal, [0., 0., 1.]);
    let bad = b"OFF\n3 1 0\n0 0 0\n0 1 0\n1 1 0\n3 0 1 3\n";
    assert!(import::load_thumbnail_mesh(bad).unwrap().is_err());
}

fn chunk(id: u16, body: &[u8]) -> Vec<u8> {
    [
        id.to_le_bytes().as_slice(),
        &(body.len() as u32 + 6).to_le_bytes(),
        body,
    ]
    .concat()
}

#[test]
fn studio_reads_materials_after_geometry_and_keeps_thumbnails_self_contained() {
    let dir = Fixture::new("3ds");
    let mut points = 3u16.to_le_bytes().to_vec();
    for n in [0f32, 0., 0., 1., 0., 0., 0., 0., 2.] {
        points.extend(n.to_le_bytes());
    }
    let mut face = vec![1, 0, 0, 0, 1, 0, 2, 0, 7, 0];
    face.extend(chunk(0x4130, b"red\0\x01\0\0\0"));
    let mesh = chunk(
        0x4100,
        &[chunk(0x4110, &points), chunk(0x4120, &face)].concat(),
    );
    let object = chunk(0x4000, &[b"part\0".as_slice(), &mesh].concat());
    let material = chunk(
        0xafff,
        &[
            chunk(0xa000, b"red\0"),
            chunk(0xa020, &chunk(0x11, &[255, 0, 0])),
            chunk(0xa200, &chunk(0xa300, b"missing.png\0")),
        ]
        .concat(),
    );
    let data = chunk(0x4d4d, &chunk(0x3d3d, &[object, material].concat()));
    let model = check_both(&dir, "mesh.3DS", &data, 1);
    assert_eq!(
        model.materials[model.meshes[0].material].color,
        [1., 0., 0., 1.]
    );
    assert!((model.bounds.max.y - 2.).abs() < 1e-5);
    assert_eq!(model.missing_textures[0].name, "missing.png");
    assert!(
        import::load_thumbnail_mesh(&data)
            .unwrap()
            .unwrap()
            .textures
            .is_empty()
    );
    assert!(
        import::load_thumbnail_mesh(b"MM\x01\0\0\0")
            .unwrap()
            .is_err()
    );
}

#[test]
fn collada_resolves_offsets_uvs_materials_and_nested_node_transforms() {
    let dir = Fixture::new("dae");
    let dae = r##"<?xml version="1.0"?><COLLADA xmlns="http://www.collada.org/2005/11/COLLADASchema">
    <asset><up_axis>Z_UP</up_axis></asset>
    <library_geometries><geometry id="g"><mesh>
    <source id="p"><float_array count="12">0 0 0 1 0 0 1 1 0 0 1 0</float_array>
    <technique_common><accessor count="4" stride="3"/></technique_common></source>
    <source id="t"><float_array count="8">0 0 1 0 1 1 0 1</float_array>
    <technique_common><accessor count="4" stride="2"/></technique_common></source>
    <vertices id="v"><input semantic="POSITION" source="#p"/></vertices>
    <polylist count="1" material="paint"><input semantic="VERTEX" offset="1" source="#v"/>
    <input semantic="TEXCOORD" source="#t" offset="0"/><vcount>4</vcount><p>3 0 2 1 1 2 0 3</p></polylist>
    </mesh></geometry></library_geometries>
    <library_images><image id="im"><init_from>test.png</init_from></image></library_images>
    <library_effects><effect id="e"><profile_COMMON><technique><lambert><diffuse>
    <texture texture="im"/></diffuse></lambert></technique></profile_COMMON></effect></library_effects>
    <library_materials><material id="mat"><instance_effect url="#e"/></material></library_materials>
    <library_visual_scenes><visual_scene id="s"><node><translate>1 0 2</translate><node>
    <matrix>1 0 0 3 0 1 0 0 0 0 1 0 0 0 0 1</matrix>
    <instance_geometry url="#g"><bind_material><technique_common><instance_material symbol="paint" target="#mat"/>
    </technique_common></bind_material></instance_geometry></node></node></visual_scene></library_visual_scenes>
    <scene><instance_visual_scene url="#s"/></scene></COLLADA>"##;
    dir.file("test.png", include_bytes!("../assets/model-quicklook.png"));
    let model = check_both(&dir, "model.DAE", dae.as_bytes(), 2);
    assert_eq!(model.textures.len(), 1);
    assert!(model.missing_textures.is_empty());
    let cache = import::TextureCache::default();
    let (geometry, mut pending) =
        import::staged(&dir.0.join("model.DAE"), &[], &cache, dae.as_bytes()).unwrap();
    assert_eq!(geometry.triangle_count(), model.triangle_count());
    assert!(geometry.textures[0].is_none() && geometry.missing_textures.is_empty());
    assert_eq!(pending.len(), 1);
    let image = pending.pop().unwrap();
    assert_eq!(image.index, 0);
    let decoded = cache.load(&image.bytes, &image.name).unwrap();
    assert_eq!(decoded.rgba, model.textures[0].as_ref().unwrap().rgba);
    assert_eq!(model.meshes[0].vertices[0].uv, [0., 0.]);
    assert!((model.bounds.min.x - 4.).abs() < 1e-5 && (model.bounds.min.y - 2.).abs() < 1e-5);
    assert!(
        import::load_thumbnail_mesh(dae.as_bytes())
            .unwrap()
            .unwrap()
            .textures
            .is_empty()
    );
    for invalid in [
        dae.replace("3 0 2 1", "3 8 2 1"),
        dae.replace("offset=\"1\"", "offset=\"9999999999999\""),
    ] {
        assert!(
            import::load_thumbnail_mesh(invalid.as_bytes())
                .unwrap()
                .is_err()
        );
    }
}

fn package(parts: &[(&str, &str)]) -> Vec<u8> {
    use std::io::{Cursor, Write};
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for &(name, body) in parts {
        zip.start_file(
            name,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn three_mf_resolves_package_components_colors_and_only_build_items() {
    let dir = Fixture::new("3mf");
    let rels = r#"<Relationships><Relationship Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel" Target="/3D/start.model"/></Relationships>"#;
    let top = r#"<model xmlns:p="http://schemas.microsoft.com/3dmanufacturing/production/2015/06"><resources>
        <object id="1"><components><component objectid="2" p:path="/3D/parts/detail.model"
        transform="1 0 0 0 1 0 0 0 1 5 0 0"/></components></object>
        </resources><build><item objectid="1" transform="1 0 0 0 1 0 0 0 1 0 0 4"/></build></model>"#;
    let detail = r##"<model><resources><basematerials id="3"><base name="red" displaycolor="#ff0000"/></basematerials>
        <object id="2" pid="3" pindex="0"><mesh><vertices>
        <vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/>
        </vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object>
        <object id="4"><components><component objectid="2"/></components></object></resources></model>"##;
    let data = package(&[
        ("_rels/.rels", rels),
        ("3D/parts/detail.model", detail),
        ("3D/start.model", top),
    ]);
    let model = check_both(&dir, "multi.3MF", &data, 1);
    assert_eq!(model.meshes[0].vertices[0].color, [1., 0., 0., 1.]);
    assert!((model.bounds.min.x - 5.).abs() < 1e-5 && (model.bounds.min.y - 4.).abs() < 1e-5);
    let cycle = r#"<model><resources><object id="1"><components><component objectid="1"/></components>
       </object></resources><build><item objectid="1"/></build></model>"#;
    for invalid in [
        cycle.to_owned(),
        top.replace("/3D/parts/detail.model", "../../other.model"),
        detail.replace("v3=\"2\"", "v3=\"9\""),
    ] {
        let bytes = package(&[("3D/3dmodel.model", &invalid)]);
        assert!(import::load_thumbnail_mesh(&bytes).unwrap().is_err());
    }
}
