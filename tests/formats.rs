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
