<p align="right"><strong>English</strong> · <a href="README.zh-CN.md" lang="zh-CN">简体中文</a> · <a href="README.ja.md" lang="ja">日本語</a> · <a href="README.ko.md" lang="ko">한국어</a></p>

<p align="center">
  <img src="assets/model-quicklook.png" width="80" height="80" alt="Model Quicklook icon">
</p>

<h1 align="center">Model Quicklook</h1>

<p align="center">
  <strong>Fast, native 3D previews for Windows</strong><br>
  Open a folder of models and flip through them with the arrow keys.<br>
  <a href="#performance"><strong>288 ms</strong> median to the first frame</a> for an 80,640-triangle PLY, including graphics initialization.
</p>

<p align="center">
  <a href="https://github.com/Nyderlandai/model-quicklook/releases/download/v1.6.2/Model-Quicklook-1.6.2-Setup-x64.exe"><img src="docs/download-setup-en.svg" width="208" height="48" alt="Download installer"></a>
  &nbsp;
  <a href="https://github.com/Nyderlandai/model-quicklook/releases/download/v1.6.2/Model-Quicklook-1.6.2-Portable-x64.exe"><img src="docs/download-portable-en.svg" width="174" height="48" alt="Download portable EXE"></a>
</p>

<p align="center">
  Windows 10 / 11 x64　·　<a href="https://github.com/Nyderlandai/model-quicklook/releases/tag/v1.6.2">v1.6.2 release notes</a>　·　<a href="https://github.com/Nyderlandai/model-quicklook/releases/download/v1.6.2/SHA256SUMS.txt">SHA-256 checksums</a>　·　<a href="LICENSE">MIT</a>
</p>

![Browsing a folder of six models with a vertex-colored PLY selected](docs/ply-preview.png)

Open one file to browse its folder, or select several models to compare just those files. Press **← / →** to move through them. Hold **Ctrl** to keep the same camera angle and zoom across versions.

Choose the **[installer](https://github.com/Nyderlandai/model-quicklook/releases/download/v1.6.2/Model-Quicklook-1.6.2-Setup-x64.exe)** for Explorer thumbnails and file associations. The **[portable EXE](https://github.com/Nyderlandai/model-quicklook/releases/download/v1.6.2/Model-Quicklook-1.6.2-Portable-x64.exe)** opens all ten formats from a single file.

## What's new in 1.6.2

- **Browse by thumbnail.** Move the pointer to the bottom edge of the viewport or press **T** to pin the filmstrip. Click a thumbnail to jump to that model.
- **See the mesh sooner.** Model parsing starts while the graphics device initializes. Geometry appears first, then textures load in batches. By default the viewer preloads adjacent files and reloads the current model when you save it.
- **Use the GPU when available.** GPU acceleration is on by default. The viewer tries Vulkan, then DirectX 12, and can use Windows software rendering if no compatible GPU is available.
- **Preview from Explorer.** Enable **Space to preview in Explorer** in [Settings](#file-explorer-previews) to open and dismiss a preview with the space bar.

## Performance

| Sample | Triangles | Median to first frame | Range over 10 runs |
| --- | ---: | ---: | ---: |
| Spectrum.ply · vertex colors | 80,640 | **288 ms** | 282–357 ms |
| Trefoil.3mf · compressed print model | 80,640 | **295 ms** | 287–349 ms |
| Samba Dancing.fbx · 1 animation | 55,320 | **296 ms** | 288–341 ms |
| LittlestTokyo.glb · 4 textures, 1 animation | 141,802 | **319 ms** | 308–361 ms |

We tested the v1.6.2 portable EXE on Windows 11 with a Ryzen 7 9700X and a GeForce RTX 5080, using Vulkan at 1280 × 800. After one warm-up per file, we opened each sample in ten fresh processes using `--capture`. Times are rounded to the nearest millisecond.

The timer [starts after argument parsing](src/main.rs#L52) and stops when the CPU [records the first draw commands for the model](src/render.rs#L973-L979). It includes graphics initialization and model loading. Textures can still be loading at that point. Windows process creation and display latency are excluded. The v1.5.0 timer started later, so its results are not directly comparable.

Check **First frame** in the status bar for your own models. When you switch files in an existing window, the clock starts with the open request and the viewer reuses its graphics device.

## Quick start

1. **Open a model.** Click **Open model** in the upper-left corner, drop a file into the window, or press <kbd>Ctrl</kbd> + <kbd>O</kbd>. You can select the model and its companion files together. If a texture is missing, use **Relink** in the top bar to locate it for the current preview.
2. **Inspect the mesh.** Press <kbd>4</kbd> to overlay triangle edges on the material. Pick a direction on the upper-right view cube or in the menu below it. Press <kbd>Home</kbd> to return to perspective.
3. **Preview motion.** For animated models, choose a clip in the bottom bar. Press <kbd>Space</kbd> to play or pause. Drag the timeline to scrub, change the speed or turn on looping.

| Wireframe over a textured OBJ | GPU, file associations and browsing |
| :---: | :---: |
| [![Wireframe overlay in the light theme](docs/obj-preview.png)](docs/obj-preview.png) | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/settings-dark.png"><img src="docs/settings-light.png" alt="Settings for GPU acceleration, file types, thumbnails, cache and browsing"></picture> |

The interface follows the Windows theme and accent color. The first launch uses English. Click the gear → **Language** to choose **简体中文**, **日本語**, **한국어** or **Auto (Windows)**. Auto matches the Windows display language at startup and falls back to English. Both editions remember your preference for your Windows account.

### Graphics and reloading

- **GPU acceleration** supports discrete and integrated graphics. Settings shows the current device even if the viewer has fallen back to CPU rendering. Turn the switch off to request software rendering. Fully exit and reopen the app after changing this setting. If you use the tray, right-click its icon to quit.
- **CPU rendering** requires a working software renderer such as Microsoft WARP. It disables multisampling and can be slower on large meshes, high-resolution textures and animations.
- **Reload** with **F5** if you change only an external texture, MTL or BIN file. The automatic reload setting watches the main model file.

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

Open settings with the top-right gear or <kbd>Ctrl</kbd> + <kbd>,</kbd>. The installer includes file associations and Explorer thumbnails.

- **Space preview** — Enable **Space to preview in Explorer** and leave the viewer running. Select one model in the Explorer file list and tap **Space** to preview it. Tap **Space** again to return.
- **Window reuse** — Opening a model with the same executable reuses the running window. Pass `--new-window` to open a separate one. **Keep running in the tray** keeps the graphics device ready after you close the window and uses some memory. Tray mode and Space preview are off by default.

- **Explorer thumbnails** — Turn previews on and choose **Large icons** or **Extra large icons** in File Explorer. To refresh an outdated thumbnail, click **Refresh files…** and select the file. Windows may keep previously cached images after you turn previews off.
- **File associations** — Select the formats that should list Model Quicklook under **Open with**. Click **Default apps** to choose the default app in Windows. Before removing a format that opens in Model Quicklook by default, pick another default app.
- **Texture cache** — Both builds let you clear the cache, disable it, or set a 64, 128, 256 or 512 MiB limit. The default is 128 MiB. Clearing the cache leaves the current model visible. Closing the app frees the cache.

<details>
<summary>Why do some files still show a generic icon?</summary>

Check that you installed the thumbnail component and that File Explorer allows thumbnails. Model Quicklook preserves existing thumbnail providers from other apps.

Thumbnails use static geometry and base colors from the file itself. Open glTF models that reference external mesh buffers in the viewer. The thumbnail provider skips files over 24 MiB, meshes over 450,000 triangles and scenes that exceed its other resource limits. The same limits apply to the thumbnail strip. You can still try opening the full model.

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
| Orbit, pan, zoom | Left drag, right or middle drag, scroll wheel |
| Material, solid, wireframe, overlay | <kbd>1</kbd>　<kbd>2</kbd>　<kbd>3</kbd>　<kbd>4</kbd> |
| Previous / next model | <kbd>←</kbd> / <kbd>→</kbd> or mouse back / forward |
| Switch models and keep the camera | <kbd>Ctrl</kbd> + <kbd>←</kbd> / <kbd>→</kbd> |
| Pin or hide thumbnails | <kbd>T</kbd> |
| Reload current model | <kbd>F5</kbd> |
| Toggle full screen / exit full screen | <kbd>F11</kbd> / <kbd>Esc</kbd> |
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
<summary>Sample files, GPU and CPU regression tests, and packaging</summary>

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
