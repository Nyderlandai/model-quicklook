"""Run the native Release viewport on Windows and check rendered pixels with Pillow."""
import argparse
import json
import os
from pathlib import Path
import struct
import subprocess

from PIL import Image, ImageChops, ImageStat


def scene(path, panels, image=None, samplers=None, animated=False, joint_scale=None, mask=False):
    data = bytearray()
    scene_data = {
        "asset": {"version": "2.0"},
        "extensionsUsed": ["KHR_materials_unlit"],
        "scene": 0,
        "scenes": [{"nodes": list(range(len(panels)))}],
        "nodes": [],
        "meshes": [],
        "materials": [],
        "bufferViews": [],
        "accessors": [],
    }

    def accessor(values, kind, width, integer=False):
        offset = len(data)
        data.extend(struct.pack("<" + ("H" if integer else "f") * len(values), *values))
        view = len(scene_data["bufferViews"])
        scene_data["bufferViews"].append(
            {"buffer": 0, "byteOffset": offset, "byteLength": len(data) - offset}
        )
        data.extend(b"\0" * (-len(data) % 4))
        item = {
            "bufferView": view,
            "componentType": 5123 if integer else 5126,
            "type": kind,
            "count": len(values) // width,
        }
        if kind in ("VEC3", "SCALAR"):
            item["min"] = [min(values[i::width]) for i in range(width)]
            item["max"] = [max(values[i::width]) for i in range(width)]
        index = len(scene_data["accessors"])
        scene_data["accessors"].append(item)
        return index

    if image:
        scene_data.update(
            images=[{"uri": image}],
            samplers=samplers,
            textures=[{"source": 0, "sampler": i} for i in range(len(samplers))],
        )
    for i, (x, reflected, back, uv) in enumerate(panels):
        scene_data["nodes"].append({
            "mesh": i, "translation": [x, 1.5, 0], "scale": [-1 if reflected else 1, 1, 1],
        })
        positions = [-0.9, -0.8, 0, 0.9, -0.8, 0, 0.9, 0.8, 0, -0.9, 0.8, 0]
        attributes = {
            "POSITION": accessor(positions, "VEC3", 3),
            "NORMAL": accessor([0, 0, 1] * 4, "VEC3", 3),
        }
        if uv:
            attributes["TEXCOORD_0"] = accessor(uv, "VEC2", 2)
        if joint_scale is not None:
            attributes["JOINTS_0"] = accessor([0, 0, 0, 0] * 4, "VEC4", 4, True)
            attributes["WEIGHTS_0"] = accessor([1, 0, 0, 0] * 4, "VEC4", 4)
            scene_data["nodes"][i]["skin"] = 0
        indices = [0, 2, 1, 0, 3, 2] if back else [0, 1, 2, 0, 2, 3]
        scene_data["meshes"].append({"primitives": [{
            "attributes": attributes, "indices": accessor(indices, "SCALAR", 1, True), "material": i,
        }]})
        pbr = {"baseColorFactor": [0.68, 0.68, 0.68, 1], "metallicFactor": 0}
        material = {"pbrMetallicRoughness": pbr}
        if mask:
            material["alphaMode"] = "MASK"
        if image:
            pbr.update(baseColorFactor=[1, 1, 1, 1], baseColorTexture={"index": i})
            material["extensions"] = {"KHR_materials_unlit": {}}
        scene_data["materials"].append(material)

    if animated:
        scene_data["animations"] = [{
            "name": "上下", "channels": [{"sampler": 0, "target": {"node": 0, "path": "translation"}}],
            "samplers": [{
                "input": accessor([0, 1], "SCALAR", 1),
                "output": accessor([0, 1.5, 0, 0, 2.4, 0], "VEC3", 3),
            }],
        }]
    if joint_scale is not None:
        joint = len(scene_data["nodes"])
        scene_data["scenes"][0]["nodes"].append(joint)
        scene_data["nodes"].append({"translation": [0, 1.5, 0], "scale": [joint_scale, 1, 1]})
        scene_data["skins"] = [{"joints": [joint]}]
    scene_data["buffers"] = [{"byteLength": len(data)}]
    if path.suffix == ".gltf":
        path.with_suffix(".bin").write_bytes(data)
        scene_data["buffers"][0]["uri"] = path.with_suffix(".bin").name
        path.write_text(json.dumps(scene_data), encoding="utf-8")
        return
    meta = json.dumps(scene_data, separators=(",", ":")).encode()
    meta += b" " * (-len(meta) % 4)
    path.write_bytes(
        struct.pack("<4sII", b"glTF", 2, 28 + len(meta) + len(data))
        + struct.pack("<I4s", len(meta), b"JSON") + meta
        + struct.pack("<I4s", len(data), b"BIN\0") + data
    )


def capture(exe, directory, name, *, source=None, at=0, overlay=False, replacements=()):
    png = directory / f"{name}.png"
    png.unlink(missing_ok=True)
    model = directory / (source or name)
    if not model.suffix:
        model = model.with_suffix(".glb")
    env = os.environ.copy()
    env["MODEL_PREVIEW_CAPTURE_MODE"] = "overlay" if overlay else ""
    env.pop("MODEL_PREVIEW_CAPTURE_RELINK", None)
    if replacements:
        env["MODEL_PREVIEW_CAPTURE_RELINK"] = os.pathsep.join(str(path) for path in replacements)
    startup = subprocess.STARTUPINFO()
    startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    startup.wShowWindow = subprocess.SW_HIDE
    command = [str(exe), "--capture", str(png), "--at", str(at)]
    if source != "":
        command.append(str(model))
    subprocess.run(
        command,
        check=True, timeout=30, env=env, startupinfo=startup,
    )
    if not png.is_file():
        raise AssertionError(png.with_suffix(".error.txt").read_text(encoding="utf-8"))
    with Image.open(png) as rendered:
        return rendered.convert("RGB")


def color_count(image, target, tolerance=3):
    return sum(count for count, pixel in image.getcolors(image.width * image.height)
               if all(abs(a - b) <= tolerance for a, b in zip(pixel, target)))


def patch(image):
    x, y = image.width // 2 + 35, image.height // 2 - 10
    return image.crop((x - 32, y - 24, x + 32, y + 24))


def verify_relink(exe, directory, colors):
    invalid = directory / "broken.png"
    invalid.write_bytes(b"not an image")
    replacement = directory / "replacement.png"
    failed = capture(exe, directory, "relink-failed", source="relink",
                     at=.42, replacements=[invalid])
    restored = capture(exe, directory, "relink-retried", source="relink",
                       at=.42, replacements=[invalid, replacement])
    before, after = [
        json.loads((directory / f"relink-{name}.json").read_text(encoding="utf-8"))
        for name in ("failed", "retried")
    ]
    assert before["textures"] == 0 and len(before["missing_textures"]) == 1
    assert "所选贴图不可用" in before["missing_textures"][0]
    assert after["textures"] == 1 and not after["missing_textures"]
    assert abs(before["time"] - .42) < 1e-6
    for field in ("time", "camera_target", "camera_position", "meshes", "triangles"):
        assert before[field] == after[field], f"relink changed {field}"
    assert all(color_count(failed, color) < 100 for color in colors)
    assert all(color_count(restored, color) > 500 for color in colors)


def verify_obj(exe, directory, colors):
    (directory / "obj-panel.obj").write_text(
        "mtllib obj-panel.mtl\n"
        "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\n"
        "vt 0 1\nvt 1 1\nvt 1 0\nvt 0 0\n"
        "vn 0 0 1\nusemtl Swatch\nf 1/1/1 2/2/1 3/3/1 4/4/1\n",
        encoding="utf-8",
    )
    (directory / "obj-panel.mtl").write_text(
        "newmtl Swatch\nillum 0\nKd 1 1 1\nmap_Kd -clamp on absent-obj-swatch.png\n",
        encoding="utf-8",
    )
    replacement = directory / "replacement.png"
    source = "obj-panel.obj"
    missing = capture(exe, directory, "obj-missing", source=source)
    restored = capture(exe, directory, "obj-restored", source=source, replacements=[replacement])
    before, after = [
        json.loads((directory / f"obj-{name}.json").read_text(encoding="utf-8"))
        for name in ("missing", "restored")
    ]
    assert before["textures"] == 0 and len(before["missing_textures"]) == 1
    assert after["textures"] == 1 and not after["missing_textures"]
    assert before["triangles"] == after["triangles"] == 2
    for field in ("camera_target", "camera_position", "meshes"):
        assert before[field] == after[field], f"OBJ relink changed {field}"
    assert all(color_count(missing, color) < 100 for color in colors)
    assert all(color_count(restored, color) > 500 for color in colors)


def verify_formats(exe, directory, colors):
    corners = [(-1., -1., 0.), (1., -1., 0.), (1., 1., 0.), (-1., 1., 0.)]
    facets = bytearray(b"solid binary".ljust(80, b"\0") + struct.pack("<I", 2))
    for a, b, c in [(0, 1, 2), (0, 2, 3)]:
        facets.extend(struct.pack("<12fH", 0, 0, 0, *corners[a], *corners[b], *corners[c], 0))
    (directory / "solid.stl").write_bytes(facets)
    (directory / "tint.ply").write_text(
        "ply\nformat ascii 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\n"
        "property uchar red\nproperty uchar green\nproperty uchar blue\nelement face 1\n"
        "property list uchar int vertex_indices\nend_header\n"
        + "".join(f"{x} {y} {z} 0 255 0\n" for x, y, z in corners) + "4 0 1 2 3\n", encoding="ascii")
    scene(directory / "motion.gltf", [(0, False, False, [0, 0, 1, 0, 1, 1, 0, 1])],
          "swatch.png", [{"wrapS": 33071, "magFilter": 9728}], animated=True)
    for name, ext in [("solid", "stl"), ("tint", "ply"), ("motion", "gltf")]:
        image = capture(exe, directory, name, source=f"{name}.{ext}", at=.25)
        meta = json.loads((directory / f"{name}.json").read_text(encoding="utf-8"))
        assert meta["triangles"] == 2 and not meta["missing_textures"]
        assert meta["clips"] == meta["textures"] == int(ext == "gltf")
        r, g, b = ImageStat.Stat(patch(image)).mean
        if ext == "stl":
            assert min(r, g, b) > 120 and b > r, (r, g, b)
        elif ext == "ply":
            assert g > max(r, b) + 100, (r, g, b)
        else:
            assert abs(meta["time"] - .25) < 1e-6
            assert all(color_count(image, color) > 500 for color in colors)


def verify(exe, directory):
    empty = capture(exe, directory, "welcome", source="")
    assert ImageStat.Stat(patch(empty)).extrema[0][1] - ImageStat.Stat(patch(empty)).extrema[0][0] > 20
    # Open occupies the former branding slot. Only Settings remains on the right.
    scale = empty.width / 1280

    def header_contrast(left, right):
        region = empty.crop(tuple(round(p * scale) for p in (left, 15, right, 44)))
        return max(high - low for low, high in region.getextrema())

    assert header_contrast(18, 130) > 35, "missing Open button on the left"
    assert header_contrast(146, 272) < 5, "duplicate app icon or title in the toolbar"
    assert header_contrast(1106, 1216) < 5, "Open button still on the right"
    assert header_contrast(1232, 1264) > 35, "missing Settings button"
    colors = [(240, 24, 27), (18, 222, 48), (34, 82, 242), (235, 213, 20)]
    swatch = Image.new("RGB", (4, 1))
    swatch.putdata(colors)
    swatch.save(directory / "swatch.png")
    scene(directory / "wrap.glb",
          [(x, False, False, [1.3, 0.5] * 4) for x in (-2.2, 0, 2.2)],
          "swatch.png", [{"wrapS": wrap, "magFilter": 9728} for wrap in (33071, 33648, 10497)])
    checker = Image.new("L", (64, 64))
    checker.putdata([255 * ((x + y) % 2) for y in range(64) for x in range(64)])
    checker.convert("RGB").save(directory / "checker.png")
    dense_uv = [0, 0, 173, 0, 173, 173, 0, 173]
    scene(directory / "mip.glb", [(x, False, False, dense_uv) for x in (-1.1, 1.1)],
          "checker.png", [{"magFilter": 9728, "minFilter": min_filter} for min_filter in (9728, 9987)])
    odd = Image.new("RGB", (3, 1))
    odd.putdata([(255, 0, 0), (0, 255, 0), (0, 0, 255)])
    odd.save(directory / "odd.png")
    odd_uv = [0, 0, 4096, 0, 4096, 4096, 0, 4096]
    scene(directory / "odd-mip.glb", [(0, False, False, odd_uv)], "odd.png", [{"minFilter": 9987}])
    for name, reflected, back in (("front", False, False), ("mirror", True, False), ("back", True, True)):
        scene(directory / f"{name}.glb", [(0, reflected, back, None)])
    scene(directory / "skin-mesh-mirror.glb", [(0, True, False, None)], joint_scale=1)
    scene(directory / "skin-joint-mirror.glb", [(0, False, False, None)], joint_scale=-1)
    scene(directory / "relink.glb", [(0, False, False, [0, 0, 1, 0, 1, 1, 0, 1])],
          "not-present.png", [{"wrapS": 33071, "magFilter": 9728}], animated=True)
    swatch.resize((64, 64), Image.Resampling.NEAREST).save(directory / "replacement.png")
    Image.new("RGBA", (1, 1), (255, 255, 255, 0)).save(directory / "transparent-swatch.png")
    scene(directory / "cutout.glb", [(0, False, False, [0, 0, 1, 0, 1, 1, 0, 1])],
          "transparent-swatch.png", [{}], mask=True)

    wrapped = capture(exe, directory, "wrap")
    counts = [color_count(wrapped, color) for color in colors[1:]]
    assert all(count > 800 for count in counts), f"missing repeat/mirror/clamp colors: {counts}"
    overlay = capture(exe, directory, "wrap-overlay", source="wrap", overlay=True)
    assert all(color_count(overlay, color) > .9 * count for color, count in zip(colors[1:], counts))
    region = (110, 135, wrapped.width - 120, wrapped.height - 110)
    edges = ImageChops.difference(wrapped.crop(region), overlay.crop(region))
    changed = sum(count for count, pixel in edges.getcolors(edges.width * edges.height) if max(pixel) > 12)
    assert 350 < changed < edges.width * edges.height * .1, f"overlay did not add only edge pixels: {changed}"
    cutout = capture(exe, directory, "cutout")
    cutout_overlay = capture(exe, directory, "cutout-overlay", source="cutout", overlay=True)
    assert not ImageChops.difference(cutout.crop(region), cutout_overlay.crop(region)).getbbox()
    mip = capture(exe, directory, "mip")
    counts = [color_count(mip, color) for color in ((0, 0, 0), (188, 188, 188), (255, 255, 255))]
    assert all(count > 800 for count in counts), f"no distinct mip/no-mip regions: {counts}"
    odd_mip = capture(exe, directory, "odd-mip")
    assert color_count(odd_mip, (156, 156, 156)) > 800, "odd-size mip did not average all texels"
    front, mirror = [patch(capture(exe, directory, name)) for name in ("front", "mirror")]
    back_image = capture(exe, directory, "back")
    back = patch(back_image)
    if json.loads((directory / "back.json").read_text(encoding="utf-8"))["native_wire"]:
        back_overlay = capture(exe, directory, "back-overlay", source="back", overlay=True)
        assert not ImageChops.difference(back_image.crop(region), back_overlay.crop(region)).getbbox()
    for image, name in [
        (mirror, "rigid"),
        (patch(capture(exe, directory, "skin-mesh-mirror")), "mesh node with positive joint"),
        (patch(capture(exe, directory, "skin-joint-mirror")), "negative joint"),
    ]:
        difference = max(ImageStat.Stat(ImageChops.difference(front, image)).mean)
        assert difference < 3, f"mirrored {name} was lit differently: {difference:.2f}"
    assert min(ImageStat.Stat(mirror).mean) - max(ImageStat.Stat(back).mean) > 80, "mirrored back face was not culled"
    verify_relink(exe, directory, colors)
    verify_obj(exe, directory, colors)
    verify_formats(exe, directory, colors)
    print("GPU checks passed: sampling, mipmaps, mirroring, overlay, GLB/OBJ relink, STL, PLY and glTF")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("scratch", type=Path)
    args = parser.parse_args()
    args.scratch.mkdir(parents=True, exist_ok=True)
    verify(args.exe.resolve(), args.scratch.resolve())
