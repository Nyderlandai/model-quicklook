<p align="right"><strong>English</strong> · <a href="README.zh-CN.md" lang="zh-CN">简体中文</a> · <a href="README.ja.md" lang="ja">日本語</a> · <a href="README.ko.md" lang="ko">한국어</a></p>

<p align="center">
  <img src="assets/model-quicklook.png" width="80" height="80" alt="Model Quicklook icon">
</p>

<h1 align="center">Model Quicklook</h1>

<p align="center">
  <strong>Fast, native 3D previews for Windows</strong><br>
  <a href="#performance"><strong>29 ms</strong></a> median from opening an 80,640-triangle STL to recording the first frame.
</p>

<p align="center">
  <a href="https://github.com/Nyderlandai/model-quicklook/releases/download/v1.5.0/Model-Quicklook-1.5.0-Setup-x64.exe"><img src="docs/download-setup-en.svg" width="208" height="48" alt="Download installer"></a>
  &nbsp;
  <a href="https://github.com/Nyderlandai/model-quicklook/releases/download/v1.5.0/Model-Quicklook-1.5.0-Portable-x64.exe"><img src="docs/download-portable-en.svg" width="174" height="48" alt="Download portable EXE"></a>
</p>

<p align="center">
  Windows 10 / 11 x64　·　<a href="https://github.com/Nyderlandai/model-quicklook/releases/tag/v1.5.0">v1.5.0 release notes</a>　·　<a href="https://github.com/Nyderlandai/model-quicklook/releases/download/v1.5.0/SHA256SUMS.txt">SHA-256 checksums</a>　·　<a href="LICENSE">MIT</a>
</p>

![A PLY mesh with vertex colors in the dark viewport](docs/ply-preview.png)

Browse models as thumbnails in File Explorer. Drag a file into Model Quicklook to inspect its materials, see the wireframe over the surface, or scrub through an animation.

Choose the **[installer](https://github.com/Nyderlandai/model-quicklook/releases/download/v1.5.0/Model-Quicklook-1.5.0-Setup-x64.exe)** for Explorer thumbnails and file associations. The **[portable EXE](https://github.com/Nyderlandai/model-quicklook/releases/download/v1.5.0/Model-Quicklook-1.5.0-Portable-x64.exe)** opens all ten formats from a single file.

**New in 1.5.0** · Preview **3MF, DAE, 3DS and OFF** files, including Explorer thumbnails. The viewer starts in **English**. Use the top-right gear → **Language** to switch to **简体中文**, **日本語** or **한국어**. Select **Auto (Windows)** to match your Windows display language at startup. Other languages fall back to English. Both editions remember your choice for your Windows account.

## Performance

| Sample | Triangles | Median time to first frame | Range over 10 runs |
| --- | ---: | ---: | ---: |
| Trefoil.stl · binary mesh | 80,640 | **29 ms** | 28–33 ms |
| Spectrum.ply · vertex colors | 80,640 | **30 ms** | 29–34 ms |
| Trefoil.3mf · compressed 3D print package | 80,640 | **44 ms** | 41–64 ms |
| Trefoil.dae · COLLADA scene | 80,640 | **36 ms** | 33–43 ms |
| Trefoil.3ds · two meshes | 80,640 | **34 ms** | 32–48 ms |
| Trefoil.off · text mesh | 80,640 | **33 ms** | 31–38 ms |
| LittlestTokyo.glb · 4 textures, 1 animation | 141,802 | **192 ms** | 187–222 ms |

We tested the v1.5.0 portable build on Windows 11 with a Ryzen 7 9700X and a GeForce RTX 5080, using Vulkan at 1280 × 800. After one warm-up per file, we opened each file in ten fresh processes. Times are rounded to the nearest millisecond.

The timer starts when the viewer [requests a model](src/ui.rs#L189) and stops when it [records the first frame’s draw commands](src/render.rs#L937-L944). It excludes application startup and display latency. Results vary with hardware, storage, textures and mesh complexity. Look for **First frame** in the status bar to check your own files.

The viewer reads files, parses models and prepares geometry buffers on a background thread. When you open several models in one session, the texture cache can reuse decoded images they share.

## Quick start

1. **Open a model.** Click **Open model** in the upper-left corner, drop a file into the window, or press <kbd>Ctrl</kbd> + <kbd>O</kbd>. You can select the model and its companion files together. If a texture is missing, use **Relink** in the top bar to locate it for the current preview.
2. **Inspect the mesh.** Press <kbd>4</kbd> to overlay triangle edges on the material. Click a face of the view cube to look straight at that side. Press <kbd>Home</kbd> to return to perspective.
3. **Preview motion.** For animated models, choose a clip in the bottom bar. Press <kbd>Space</kbd> to play or pause. Drag the timeline to scrub, change the speed or turn on looping.

| Wireframe over a textured OBJ | File associations, thumbnails and cache |
| :---: | :---: |
| [![Wireframe overlay in the light theme](docs/obj-preview.png)](docs/obj-preview.png) | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/settings-dark.png"><img src="docs/settings-light.png" alt="Settings for file types, Explorer thumbnails and texture memory"></picture> |

The viewer follows the Windows app theme and accent color. Change them in **Settings → Personalization → Colors**.

## File Explorer previews

<p align="center">
  <img src="docs/thumb-obj.png" width="112" alt="OBJ ring thumbnail">
  &emsp;
  <img src="docs/thumb-stl.png" width="112" alt="STL trefoil thumbnail">
  &emsp;
  <img src="docs/thumb-ply.png" width="112" alt="PLY trefoil thumbnail with vertex colors">
  <br>
  <sub>Thumbnails generated by Model Quicklook for OBJ, STL and PLY files</sub>
</p>

After installation, click the gear in the top-right corner or press <kbd>Ctrl</kbd> + <kbd>,</kbd> to open settings.

- **Explorer thumbnails** — Turn previews on and choose **Large icons** or **Extra large icons** in File Explorer. To refresh an outdated thumbnail, click **Refresh files…** and select the file. Windows may keep previously cached images after you turn previews off.
- **File associations** — Select the formats that should list Model Quicklook under **Open with**. Click **Default apps** to choose the default app in Windows. Before removing a format that opens in Model Quicklook by default, pick another default app.
- **Texture cache** — Both builds let you clear the cache, disable it, or set a 64, 128, 256 or 512 MiB limit. The default is 128 MiB. Clearing the cache leaves the current model visible. Closing the app frees the cache.

<details>
<summary>Why do some files still show a generic icon?</summary>

Check that you installed the thumbnail component and that File Explorer allows thumbnails. Model Quicklook preserves existing thumbnail providers from other apps.

Thumbnails use static geometry and base colors from the file itself. Open glTF models that reference external mesh buffers in the viewer. The thumbnail provider skips files over 24 MiB, meshes over 450,000 triangles and scenes that exceed its other resource limits. These limits apply only to Explorer previews.

</details>

## Supported formats

| Format | What you can inspect | File tips |
| --- | --- | --- |
| **GLB** | Meshes, materials, skeletal and node animation | Supports Draco, Meshopt and Basis Universal KTX2 |
| **glTF 2.0** | Embedded or external geometry, materials and animation | Keep relative paths to `.bin` files and textures, or select them with the model |
| **FBX** | Static and skinned meshes, textures and animation | Switch clips in the bottom bar |
| **OBJ** | Static meshes, MTL colors, opacity, diffuse, normal and emissive maps | Keep the OBJ, MTL and texture directory structure intact |
| **STL** | ASCII and binary triangle meshes | Recomputes normals from winding and skips degenerate triangles |
| **PLY** | Polygon meshes, vertex colors and normals | Supports ASCII and both binary byte orders. Point clouds without faces are unsupported |
| **3MF** | Build items, components, transforms and basic colors | Mesh preview only. Slicer settings and toolpaths are not shown |
| **DAE** | Static COLLADA scenes, polygons, UVs and diffuse materials | Keep texture files nearby. Animation and skin deformation are not evaluated |
| **3DS** | Static 3D Studio meshes, diffuse colors and texture maps | Supports `.3ds` files. Export proprietary `.max` scenes to a supported format |
| **OFF** | ASCII polygon meshes with optional colors and normals | Includes COFF and NOFF data in `.off` files |

Morph targets currently display the base mesh. If a file fails to open, [report an issue](https://github.com/Nyderlandai/model-quicklook/issues) with the viewer version, file format and error message.

## Controls

| Action | Mouse or keyboard |
| --- | --- |
| Orbit, pan, zoom | Left drag, right drag, scroll wheel |
| Material, solid, wireframe, overlay | <kbd>1</kbd>　<kbd>2</kbd>　<kbd>3</kbd>　<kbd>4</kbd> |
| Fit model to view | <kbd>F</kbd> |
| Toggle ground grid | <kbd>G</kbd> |
| Choose an orthographic view | View cube or view menu |
| Restore perspective | <kbd>Home</kbd> |
| Play or pause | <kbd>Space</kbd> |
| Open settings / close settings | <kbd>Ctrl</kbd> + <kbd>,</kbd> / <kbd>Esc</kbd> |

## Build from source

Model Quicklook uses Rust, egui and wgpu. Install Rust 1.94 or later, MSVC and the Windows SDK on Windows x64. Run these commands from the repository root.

```powershell
cargo build --release --locked
cargo test --workspace --release --locked
.\target\release\model-preview.exe
```

<details>
<summary>Sample files, GPU regression tests and packaging</summary>

To include real-world import tests, set `MODEL_PREVIEW_SAMPLE_DIR` to a folder containing `CesiumMan.glb`, `Samba Dancing.fbx`, `LittlestTokyo.glb` and `coffeemat.glb` before running the test command above.

Run the viewport pixel checks in a Windows desktop session with Python and Pillow installed.

```powershell
python tests/viewport.py target/release/model-preview.exe output/viewport-verify
```

To package the installer, install NSIS 3. Add `makensis.exe` to PATH or pass its full path with `-NsisCompiler`.

```powershell
pwsh -File installer/build.ps1
```

The installer is written to `dist/`. Once installed, use models with different silhouettes to test thumbnail extraction through the Windows Shell.

```powershell
python thumbnail/tests/explorer.py output/thumbs a.glb b.fbx c.obj d.stl e.ply embedded.gltf f.3mf g.dae h.3ds i.off
```

</details>

---

Released under the [MIT License](LICENSE). Third-party dependencies retain their respective licenses. The bundled [UI font subsets](assets/fonts) are derived from [Noto Sans CJK](https://github.com/notofonts/noto-cjk/tree/main/Sans) under the [SIL Open Font License 1.1](assets/fonts/OFL.txt).
