use std::{fs, path::PathBuf};

use glam::{Vec2, Vec3};
use model_preview::{import, model::Wrap};

struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("model-preview-obj-{label}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn triangulates_a_concave_obj_face_preserving_negative_indices_and_winding() {
    let dir = Scratch::new("concave");
    let path = dir.0.join("shape.OBJ");
    fs::write(
        &path,
        b"v 0 0 0\nv 4 0 0\nv 4 4 0\nv 2 1 0\nv 0 4 0\nf -1 -2 -3 -4 -5\n",
    )
    .unwrap();
    assert!(import::is_model(&path));
    let model = import::load(&path, &[]).unwrap();
    assert_eq!(model.triangle_count(), 3);
    assert!(model.bounds.valid());
    assert!(model.clips.is_empty());
    let mesh = &model.meshes[0];
    let mut area = 0.0;
    for tri in mesh.indices.chunks_exact(3) {
        let [a, b, c] =
            [tri[0], tri[1], tri[2]].map(|i| Vec3::from_array(mesh.vertices[i as usize].position));
        let signed = (b - a).cross(c - a).z / 2.0;
        assert!(signed < 0.0);
        area += signed;
    }
    assert_eq!(area, -10.0);
    assert!(mesh.vertices.iter().all(|v| v.normal == [0.0, 0.0, -1.0]));
}

#[test]
fn loads_obj_material_relative_to_its_mtl_and_retains_missing_texture_slots() {
    let dir = Scratch::new("materials");
    let path = dir.0.join("panel.obj");
    let maps = dir.0.join("textures");
    let materials = dir.0.join("materials");
    fs::create_dir(&maps).unwrap();
    fs::create_dir(&materials).unwrap();
    fs::write(
        &path,
        concat!(
            "\tmtllib\tmaterials/test set.mtl\n",
            "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\n",
            "vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n",
            "\tusemtl\tjade\nf 1/1 2/2 3/3 4/4\n",
        ),
    )
    .unwrap();
    fs::write(
        materials.join("test set.mtl"),
        concat!(
            "newmtl jade\nKd 0.25 0.5 0.75\nTr 0.3\n",
            "map_Kd -clamp on -s 2 3 -o -0.25 0.5 ../textures/base map.png\n",
        ),
    )
    .unwrap();

    let missing = import::load(&path, &[]).unwrap();
    assert_eq!(missing.triangle_count(), 2);
    assert_eq!(missing.missing_textures.len(), 1);
    let mesh = &missing.meshes[0];
    let material = &missing.materials[mesh.material];
    let map = material.maps[0].unwrap();
    assert_eq!(material.color, [0.25, 0.5, 0.75, 0.7]);
    assert_eq!(map.image, missing.missing_textures[0].image);
    assert!(missing.textures[map.image].is_none());
    assert_eq!(map.sampling.u, Wrap::Clamp);
    assert_eq!(map.sampling.v, Wrap::Clamp);
    assert_eq!(map.scale, Vec2::new(2.0, 3.0));
    assert_eq!(map.offset, Vec2::new(-0.25, -2.5));
    assert_eq!(mesh.vertices[0].uv, [0.0, 1.0]);

    let pixels = [41, 160, 132, 255];
    image::save_buffer(
        maps.join("base map.png"),
        &pixels,
        1,
        1,
        image::ColorType::Rgba8,
    )
    .unwrap();
    let loaded = import::load(&path, &[]).unwrap();
    assert!(loaded.missing_textures.is_empty());
    let map = loaded.materials[loaded.meshes[0].material].maps[0].unwrap();
    assert_eq!(loaded.textures[map.image].as_ref().unwrap().rgba, pixels);
}

#[test]
fn obj_polylines_do_not_become_triangles() {
    let dir = Scratch::new("lines");
    let path = dir.0.join("polyline.obj");
    fs::write(
        &path,
        b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nl 1 2 3 4\nf 1 2 3 # surface\n",
    )
    .unwrap();
    assert_eq!(import::load(&path, &[]).unwrap().triangle_count(), 1);
}

#[test]
fn obj_generates_missing_normals_without_overwriting_explicit_normals_or_hard_edges() {
    let dir = Scratch::new("normals");
    let path = dir.0.join("normals.obj");
    fs::write(
        &path,
        concat!(
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\n",
            "vt 0.3 0.4\nvt 0.5 0.2\nvn -1 0 0\n",
            "s off\nf 1/1/1 2 3\nf 2 1 4\n",
            "s 1\nf 1/1 2 3\nf 2 1/2 4\n",
        ),
    )
    .unwrap();
    let model = import::load(&path, &[]).unwrap();
    let mesh = &model.meshes[0];
    let corner = |i: usize| &mesh.vertices[mesh.indices[i] as usize];
    assert_eq!(corner(0).normal, [-1.0, 0.0, 0.0]);
    assert_eq!(corner(1).normal, [0.0, 0.0, 1.0]);
    assert_eq!(corner(1).uv, [0.0, 0.0]);
    assert_eq!(corner(3).normal, [0.0, 1.0, 0.0]);
    let smooth = Vec3::new(0.0, 1.0, 1.0).normalize();
    assert!(Vec3::from_array(corner(6).normal).abs_diff_eq(smooth, 1e-6));
    assert_eq!(corner(6).normal, corner(10).normal);
    assert_ne!(corner(6).uv, corner(10).uv);
}

#[test]
fn missing_mtl_uses_a_fallback_material_but_invalid_obj_is_rejected() {
    let dir = Scratch::new("fallback");
    let path = dir.0.join("valid.obj");
    fs::write(
        &path,
        b"mtllib missing.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl jade\nf 1 2 3\n",
    )
    .unwrap();
    let model = import::load(&path, &[]).unwrap();
    assert_eq!(model.triangle_count(), 1);
    assert_eq!(model.warnings.len(), 1);
    assert!(model.warnings[0].contains("missing.mtl"));

    let malformed = dir.0.join("invalid.obj");
    for face in ["f 1 2 4", "f 1/1 2 3", "f 1//1 2 3"] {
        fs::write(&malformed, format!("v 0 0 0\nv 1 0 0\nv 0 1 0\n{face}\n")).unwrap();
        assert!(import::load(&malformed, &[]).is_err(), "{face}");
    }
}
