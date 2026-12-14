use std::{fs, path::PathBuf};

use model_preview_thumbnail::{MAX_FILE_BYTES, render};

const OBJ: &[u8] =
    b"mtllib missing.mtl\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nusemtl fallback\nf -4 -3 -2 -1\n";

#[test]
fn obj_renders_a_premultiplied_bitmap_and_clamps_the_requested_size() {
    let image = render(OBJ, 1024).unwrap();
    assert_eq!(image.edge, 256);
    assert_eq!(image.bgra.len(), 256 * 256 * 4);
    let pixels: Vec<_> = image.bgra.chunks_exact(4).collect();
    assert_eq!(pixels[0], [0; 4]);
    assert!(pixels.iter().filter(|p| p[3] == 255).count() > 15_000);
    assert!(pixels.iter().any(|p| (1..255).contains(&p[3])));
    assert!(pixels.iter().all(|p| p[..3].iter().all(|&c| c <= p[3])));
}

#[test]
fn self_contained_gltf_stl_and_ply_render_from_bytes() {
    let gltf = br#"{
        "asset":{"version":"2.0"},"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
        "buffers":[{"byteLength":36,"uri":"data:application/octet-stream;base64,AACAvwAAgL8AAAAAAACAPwAAgL8AAAAAAAAAAAAAgD8AAAAA"}],
        "bufferViews":[{"buffer":0,"byteLength":36}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}]
    }"#;
    let stl = b"solid model\nfacet normal 0 0 1\nouter loop\nvertex -1 -1 0\nvertex 1 -1 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid model\n";
    let ply = b"ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n-1 -1 0\n1 -1 0\n0 1 0\n3 0 1 2\n";
    for bytes in [gltf.as_slice(), stl, ply] {
        let image = render(bytes, 128).unwrap();
        assert!(image.bgra.chunks_exact(4).filter(|p| p[3] == 255).count() > 900);
        assert!(render(&bytes[..bytes.len() / 2], 128).is_err());
    }
}

#[test]
fn invalid_files_and_oversize_streams_fail_cleanly() {
    assert!(render(b"glTF corrupt", 64).is_err());
    assert!(render(b"v 0 0 0\n", 64).is_err());
    assert!(render(OBJ, 0).is_err());
    assert!(render(&vec![0; MAX_FILE_BYTES + 1], 64).is_err());
}

#[test]
fn an_opaque_glb_uses_geometry_even_when_base_color_alpha_is_zero() {
    let json = br#"{
        "asset":{"version":"2.0"},
        "scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0},"material":0}]}],
        "materials":[{"alphaMode":"OPAQUE","pbrMetallicRoughness":{"baseColorFactor":[1,0,0,0]}}],
        "buffers":[{"byteLength":36}],"bufferViews":[{"buffer":0,"byteLength":36}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}]
    }"#;
    let mut json = json.to_vec();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut glb = b"glTF\x02\0\0\0".to_vec();
    let len = json.len() as u32;
    glb.extend_from_slice(&(12 + 8 + len + 8 + 36).to_le_bytes());
    glb.extend_from_slice(&len.to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&json);
    glb.extend_from_slice(&36u32.to_le_bytes());
    glb.extend_from_slice(b"BIN\0");
    for coordinate in [-1.0f32, -1.0, 0.0, 1.0, -1.0, 0.0, 0.0, 1.0, 0.0] {
        glb.extend_from_slice(&coordinate.to_le_bytes());
    }
    let image = render(&glb, 64).unwrap();
    assert!(
        image
            .bgra
            .chunks_exact(4)
            .any(|p| p[2] > 100 && p[3] == 255)
    );
}

#[test]
fn production_glb_and_fbx_yield_distinct_nonempty_thumbnails() {
    let Some(samples) = std::env::var_os("MODEL_PREVIEW_SAMPLE_DIR") else {
        return;
    };
    let folder = PathBuf::from(samples);
    let images = [
        "CesiumMan.glb",
        "Samba Dancing.fbx",
        "coffeemat.glb",
        "LittlestTokyo.glb",
    ]
    .map(|file| {
        let bytes = fs::read(folder.join(file)).unwrap();
        let image = render(&bytes, 128).unwrap_or_else(|error| panic!("{file}: {error:#}"));
        assert!(
            image.bgra.chunks_exact(4).filter(|p| p[3] > 0).count() > 500,
            "{file}"
        );
        image.bgra
    });
    assert_ne!(images[0], images[1]);
    assert_ne!(images[0], images[2]);
    assert_ne!(images[0], images[3]);
}
