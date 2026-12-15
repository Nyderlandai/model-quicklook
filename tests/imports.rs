use std::{
    fs,
    path::{Path, PathBuf},
};

use model_preview::{
    import,
    model::{Filter, Pose, Sampling, Wrap},
};

const TRIANGLE: &str = concat!(
    "; FBX 7.3.0 project file\n",
    "FBXHeaderExtension: {\n\tFBXHeaderVersion: 1003\n\tFBXVersion: 7300\n}\n",
    "Objects: {\n\tGeometry: 100, \"Geometry::Triangle\", \"Mesh\" {\n",
    "\t\tVertices: *9 {\n\t\t\ta: -1,0,0,1,0,0,0,1,0\n\t\t}\n",
    "\t\tPolygonVertexIndex: *3 {\n\t\t\ta: 0,1,-3\n\t\t}\n\t}\n",
    "\tModel: 200, \"Model::Triangle\", \"Mesh\" {\n\t\tVersion: 232\n\t}\n}\n",
    "Connections: {\n\tC: \"OO\",100,200\n\tC: \"OO\",200,0\n}\n",
);

fn write_triangle_glb(path: &Path, external_indices: bool) {
    let mut json = br#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0},"material":0}]}],"materials":[{"pbrMetallicRoughness":{"metallicFactor":0}}],"buffers":[{"byteLength":36}],"bufferViews":[{"buffer":0,"byteLength":36}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[-1,0,0],"max":[1,1,0]}]}"#.to_vec();
    if external_indices {
        use serde_json::json;
        let mut scene: serde_json::Value = serde_json::from_slice(&json).unwrap();
        scene["meshes"][0]["primitives"][0]["indices"] = json!(1);
        scene["buffers"].as_array_mut().unwrap().push(json!({
            "byteLength": 6, "uri": "indices.bin"
        }));
        scene["bufferViews"].as_array_mut().unwrap().push(json!({
            "buffer": 1, "byteLength": 6
        }));
        scene["accessors"].as_array_mut().unwrap().push(json!({
            "bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR"
        }));
        json = serde_json::to_vec(&scene).unwrap();
    }
    write_triangle_with_json(path, json);
}

fn write_triangle_with_json(path: &Path, mut json: Vec<u8>) {
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    let length = (28 + json.len() + 36) as u32;
    let mut bytes = Vec::new();
    bytes.extend(b"glTF");
    bytes.extend(2_u32.to_le_bytes());
    bytes.extend(length.to_le_bytes());
    bytes.extend((json.len() as u32).to_le_bytes());
    bytes.extend(b"JSON");
    bytes.extend(json);
    bytes.extend(36_u32.to_le_bytes());
    bytes.extend(b"BIN\0");
    for position in [-1.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        bytes.extend(position.to_le_bytes());
    }
    fs::write(path, bytes).unwrap();
}

#[test]
fn neighboring_glb_must_be_self_contained() {
    let glb =
        std::env::temp_dir().join(format!("model-preview-preload-{}.glb", std::process::id()));
    write_triangle_glb(&glb, false);
    let bytes = fs::read(&glb).unwrap();
    let (mesh, images) = import::staged_neighbor_glb(&bytes).unwrap();
    assert_eq!(mesh.triangle_count(), 1);
    assert!(images.is_empty());
    write_triangle_glb(&glb, true);
    assert!(import::staged_neighbor_glb(&fs::read(&glb).unwrap()).is_err());
    let mut json: serde_json::Value =
        serde_json::from_slice(&gltf::binary::Glb::from_slice(&bytes).unwrap().json).unwrap();
    json["images"] = serde_json::json!([{"uri":"directory/image.png"}]);
    write_triangle_with_json(&glb, serde_json::to_vec(&json).unwrap());
    assert!(import::staged_neighbor_glb(&fs::read(&glb).unwrap()).is_err());
    fs::remove_file(glb).unwrap();
}

#[test]
fn missing_glb_image_keeps_both_material_maps_and_their_sampling() {
    use serde_json::json;

    let dir = std::env::temp_dir().join(format!("model-preview-glb-maps-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let glb = dir.join("triangle.glb");
    let rgba = [233, 11, 13, 255];
    let renamed = dir.join("my-replacement.png");
    write_triangle_glb(&glb, false);
    let bytes = fs::read(&glb).unwrap();
    let glb_json = gltf::binary::Glb::from_slice(&bytes).unwrap();
    let mut scene: serde_json::Value = serde_json::from_slice(&glb_json.json).unwrap();
    scene["images"] = json!([
        {"name": "Author label", "uri": "unavailable.png"},
        {"uri": "unused.png"}
    ]);
    scene["samplers"] = json!([
        {"wrapS": 33071, "wrapT": 33648, "magFilter": 9728, "minFilter": 9986},
        {"wrapS": 10497, "wrapT": 33071, "minFilter": 9728}
    ]);
    scene["textures"] = json!([
        {"source": 0, "sampler": 0},
        {"source": 0, "sampler": 1}
    ]);
    scene["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index": 0});
    scene["materials"][0]["normalTexture"] = json!({"index": 1, "texCoord": 1});
    write_triangle_with_json(&glb, serde_json::to_vec(&scene).unwrap());

    let model = import::load(&glb, &[]).unwrap();
    assert_eq!(
        model.missing_textures.len(),
        1,
        "unused images do not need repair"
    );
    let missing = &model.missing_textures[0];
    assert_eq!(missing.name, "unavailable.png");
    assert!(model.textures[missing.image].is_none());
    let material = &model.materials[model.meshes[0].material];
    let albedo = material.maps[0].unwrap();
    let normal = material.maps[2].unwrap();
    assert_eq!(albedo.image, missing.image);
    assert_eq!(normal.image, missing.image);
    assert_eq!(normal.uv_set, 1);
    assert_eq!(
        albedo.sampling,
        Sampling {
            u: Wrap::Clamp,
            v: Wrap::Mirror,
            mag: Filter::Nearest,
            min: Filter::Nearest,
            mip: Some(Filter::Linear)
        }
    );
    assert_eq!(
        normal.sampling,
        Sampling {
            u: Wrap::Repeat,
            v: Wrap::Clamp,
            mag: Filter::Linear,
            min: Filter::Nearest,
            mip: None
        }
    );

    fs::write(&renamed, b"not an image").unwrap();
    assert!(import::load_texture(&renamed).is_err());
    image::save_buffer(&renamed, &rgba, 1, 1, image::ColorType::Rgba8).unwrap();
    assert_eq!(import::load_texture(&renamed).unwrap().rgba, rgba);
    fs::remove_file(renamed).unwrap();
    fs::remove_file(glb).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn missing_fbx_diffuse_map_keeps_the_slot_and_fbx_wrap_mode() {
    let dir = std::env::temp_dir().join(format!("model-preview-fbx-map-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let fbx = dir.join("triangle.fbx");
    let texture = r#"
    Material: 300, "Material::Lambert", "" {
        Version: 102
        ShadingModel: "lambert"
    }
    Texture: 400, "Texture::Diffuse", "TextureVideoClip" {
        Type: "TextureVideoClip"
        Version: 202
        FileName: "checker.png"
        RelativeFilename: "maps/checker.png"
        Properties70: {
            P: "WrapModeU", "enum", "", "",1
            P: "WrapModeV", "enum", "", "",0
        }
    }
"#;
    let scene = TRIANGLE
        .replace("\n}\nConnections:", &format!("{texture}}}\nConnections:"))
        .replace(
            "C: \"OO\",200,0",
            "C: \"OO\",200,0\nC: \"OO\",300,200\nC: \"OP\",400,300,\"DiffuseColor\"",
        );
    fs::write(&fbx, scene).unwrap();
    let model = import::load(&fbx, &[]).unwrap();
    let map = model.materials[model.meshes[0].material].maps[0].unwrap();
    assert_eq!(model.missing_textures.len(), 1);
    assert_eq!(model.missing_textures[0].image, map.image);
    assert_eq!(model.missing_textures[0].name, "maps/checker.png");
    assert!(model.textures[map.image].is_none());
    assert_eq!(map.sampling.u, Wrap::Clamp);
    assert_eq!(map.sampling.v, Wrap::Repeat);
    fs::remove_file(fbx).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn loads_binary_gltf_and_ascii_fbx_with_bounds() {
    let dir = std::env::temp_dir().join(format!("model-preview-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let glb = dir.join("triangle.glb");
    let fbx = dir.join("triangle.fbx");
    write_triangle_glb(&glb, false);
    fs::write(&fbx, TRIANGLE).unwrap();
    let malformed = dir.join("malformed.glb");
    fs::write(&malformed, b"invalid").unwrap();
    for path in [&glb, &fbx] {
        let model =
            import::load(path, &[]).unwrap_or_else(|err| panic!("{}: {err:#}", path.display()));
        assert_eq!(model.triangle_count(), 1, "{}", path.display());
        assert!(model.bounds.valid());
        assert!(model.clips.is_empty());
    }
    assert!(import::load(&malformed, &[]).is_err());
}

#[test]
fn declared_glb_indices_require_their_buffer() {
    let dir = std::env::temp_dir().join(format!("model-preview-indices-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let glb = dir.join("triangle.glb");
    write_triangle_glb(&glb, true);
    let missing = import::load(&glb, &[]);

    let indices = dir.join("indices.bin");
    fs::write(&indices, [0, 0, 2, 0, 1, 0]).unwrap();
    let present = import::load(&glb, &[]);
    fs::remove_file(&indices).unwrap();
    fs::remove_file(&glb).unwrap();
    fs::remove_dir(&dir).unwrap();

    assert!(missing.is_err(), "declared indices must never be invented");
    assert_eq!(present.unwrap().meshes[0].indices, [0, 2, 1]);
}

#[test]
fn real_world_formats_and_animated_joint_matrices() {
    let Some(directory) = std::env::var_os("MODEL_PREVIEW_SAMPLE_DIR").map(PathBuf::from) else {
        eprintln!("Set MODEL_PREVIEW_SAMPLE_DIR to run the real model regressions");
        return;
    };
    for (file, triangles, animated, skinned, textures) in [
        ("CesiumMan.glb", 4672, true, true, true),
        ("Samba Dancing.fbx", 55320, true, true, false),
        ("LittlestTokyo.glb", 141802, true, false, true),
        ("coffeemat.glb", 332258, false, false, true),
    ] {
        let start = std::time::Instant::now();
        let path = directory.join(file);
        let model = import::load(&path, &[])
            .unwrap_or_else(|error| panic!("{}: {error:#}", path.display()));
        println!(
            "{file} {} ms, {} images, {} tracks, warnings: {:?}",
            start.elapsed().as_millis(),
            model.textures.iter().flatten().count(),
            model.clips.first().map_or(0, |clip| clip.tracks.len()),
            model.warnings
        );
        assert_eq!(model.triangle_count(), triangles, "{file}");
        assert_eq!(!model.clips.is_empty(), animated, "{file}");
        if textures {
            assert!(model.textures.iter().any(Option::is_some), "{file}");
        }
        if file.ends_with(".glb") {
            let (neighbor, images) =
                import::staged_neighbor_glb(&fs::read(&path).unwrap()).unwrap();
            assert_eq!(neighbor.triangle_count(), triangles);
            assert_eq!(neighbor.clips.len(), model.clips.len());
            assert!(!images.is_empty() && neighbor.textures.iter().all(Option::is_none));
            assert_eq!(images.len(), model.textures.iter().flatten().count());
        }
        if file.ends_with(".fbx") {
            assert!(
                model
                    .meshes
                    .iter()
                    .all(|mesh| model.materials[mesh.material].color[3] > 0.99),
                "opaque FBX meshes must remain visible, alphas: {:?}",
                model
                    .meshes
                    .iter()
                    .map(|mesh| model.materials[mesh.material].color[3])
                    .collect::<Vec<_>>()
            );
        }
        if file == "coffeemat.glb" {
            let [base, _, normal, occlusion, _] = model.materials[0].maps;
            let (base, normal, occlusion) = (base.unwrap(), normal.unwrap(), occlusion.unwrap());
            assert_eq!(normal.scale, base.scale);
            assert_eq!(occlusion.offset, base.offset);
        }
        if animated {
            let mut first = Pose::default();
            let mut second = Pose::default();
            model.sample(Some(0), 0.0, &mut first);
            model.sample(Some(0), model.clips[0].duration * 0.29, &mut second);
            assert!(second.world.iter().all(|m| m.is_finite()), "{file}");
            if skinned {
                assert!(
                    model
                        .meshes
                        .iter()
                        .flat_map(|mesh| &mesh.joints)
                        .any(|(joint, _)| {
                            !first.world[*joint].abs_diff_eq(second.world[*joint], 1e-6)
                        }),
                    "{file}"
                );
            } else {
                assert!(
                    first
                        .world
                        .iter()
                        .zip(&second.world)
                        .any(|(a, b)| !a.abs_diff_eq(*b, 1e-6)),
                    "{file}"
                );
            }
        }
    }
}
