<p align="right"><a href="README.md" lang="en">English</a> · <strong>简体中文</strong></p>

<p align="center">
  <img src="assets/model-quicklook.png" width="80" height="80" alt="模型快览图标">
</p>

<h1 align="center">模型快览 · Model Quicklook</h1>

<p align="center">
  <strong>Windows 原生 3D 模型快速预览器</strong><br>
  80,640 个三角面的 STL，打开文件到记录首帧绘制命令的中位数为 <a href="#打开速度"><strong>35 毫秒</strong></a>。
</p>

<p align="center">
  <a href="https://github.com/Nyderlandai/model-quicklook/releases/download/v1.4.1/Model-Quicklook-1.4.1-Setup-x64.exe"><img src="docs/download-setup.svg" width="184" height="48" alt="下载安装版"></a>
  &nbsp;
  <a href="https://github.com/Nyderlandai/model-quicklook/releases/download/v1.4.1/Model-Quicklook-1.4.1-Portable-x64.exe"><img src="docs/download-portable.svg" width="184" height="48" alt="下载便携版"></a>
</p>

<p align="center">
  Windows 10 / 11 x64　·　<a href="https://github.com/Nyderlandai/model-quicklook/releases/tag/v1.4.1">v1.4.1 更新说明</a>　·　<a href="https://github.com/Nyderlandai/model-quicklook/releases/download/v1.4.1/SHA256SUMS.txt">SHA-256 校验值</a>　·　<a href="LICENSE">MIT</a>
</p>

![模型快览的暗色界面，正在显示带顶点色的 PLY 网格](docs/ply-preview.png)

**日常使用选[安装版](https://github.com/Nyderlandai/model-quicklook/releases/download/v1.4.1/Model-Quicklook-1.4.1-Setup-x64.exe)**，可以在资源管理器里预览模型并设置文件关联。**临时看模型选[便携版](https://github.com/Nyderlandai/model-quicklook/releases/download/v1.4.1/Model-Quicklook-1.4.1-Portable-x64.exe)**，下载单个 EXE 就能运行。两版都支持下列六种格式。

## 打开速度

| 测试模型 | 三角面 | 首帧中位数 | 10 次实测范围 |
| --- | ---: | ---: | ---: |
| Trefoil.stl · 二进制网格 | 80,640 | **35 毫秒** | 33–36 毫秒 |
| Spectrum.ply · 顶点色 | 80,640 | **35 毫秒** | 34–40 毫秒 |
| LittlestTokyo.glb · 4 张贴图、1 段动画 | 141,802 | **188 毫秒** | 184–206 毫秒 |

测试使用 1.4.1 便携版、Windows 11、Ryzen 7 9700X 和 GeForce RTX 5080，图形后端为 Vulkan，窗口大小为 1280 × 800。每个文件先预热一次，再分别启动 10 次程序打开同一文件，结果取整到毫秒。

计时从[开始加载模型](src/ui.rs#L191)到[记录首帧绘制命令](src/render.rs#L937-L944)，不含程序冷启动及显示器呈现时间。磁盘、硬件、贴图和模型复杂度都会影响结果。可在状态栏查看自己模型的「首帧」时间。

文件读取、解析和模型缓冲区准备在后台线程完成。连续打开共用同一贴图的模型时，程序可复用已解码的贴图。

## 打开第一个模型

1. **打开模型。** 点击左上角的「打开模型」或按 <kbd>Ctrl</kbd> + <kbd>O</kbd>，也可以直接将文件拖入窗口。模型、贴图和附属文件可以一起选。遇到缺失贴图，点击顶部的「补选贴图」即可在当前预览中替换。
2. **检查网格。** 按 <kbd>4</kbd> 把三角网格线叠到材质上。点击右上角视图方块切换方向，按 <kbd>Home</kbd> 回到透视视图。
3. **查看动画。** 有动画时，底栏会自动显示片段选择器和时间轴。按空格播放或暂停，拖动时间轴定位，也可以变速、循环播放。

| 材质叠加线框 | 文件关联、预览图和缓存 |
| :---: | :---: |
| [![亮色界面中带三角网格线的 OBJ 模型](docs/obj-preview.png)](docs/obj-preview.png) | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/settings-dark.png"><img src="docs/settings-light.png" alt="设置窗口中的六种格式、预览图开关和贴图缓存用量"></picture> |

界面的亮暗模式和强调色跟随 Windows。需要调整时，打开系统「设置 → 个性化 → 颜色」。

## 在文件夹里挑模型

<p align="center">
  <img src="docs/thumb-obj.png" width="112" alt="带三角面的 OBJ 圆环缩略图">
  &emsp;
  <img src="docs/thumb-stl.png" width="112" alt="STL 三叶结缩略图">
  &emsp;
  <img src="docs/thumb-ply.png" width="112" alt="带顶点色的 PLY 三叶结缩略图">
  <br>
  <sub>缩略图组件实际输出，从左到右为 OBJ、STL、PLY</sub>
</p>

安装后点右上角齿轮，或按 <kbd>Ctrl</kbd> + <kbd>,</kbd> 打开设置。

- **资源管理器预览图**　开启后，在文件夹里选择「大图标」或「超大图标」。模型改了但图片没变时，用「选择文件刷新」指定要更新的模型。关闭后，Windows 可能仍会显示已缓存的图片。
- **文件关联**　勾选格式即可将模型快览加入「打开方式」。要用双击直接打开，点「默认应用」并在 Windows 中确认。若某个格式已默认使用模型快览，先更换默认应用再取消勾选。
- **贴图缓存**　默认最多用 128 MiB 内存复用已解码的贴图。可关闭或选择 64、128、256、512 MiB。「清空缓存」不会影响当前模型，退出程序时缓存自动释放。

<details>
<summary>为什么有的文件仍显示普通图标？</summary>

先确认已安装缩略图组件，并且资源管理器允许显示缩略图。模型快览会保留其他软件已有的缩略图处理器。

缩略图只使用当前文件中的静态几何和基础色。对于依赖外部 `.bin` 的 glTF，请在主程序里打开。超过 24 MiB、超过 45 万个三角面或超出其他网格预算时，组件会跳过缩略图生成。这些限制仅用于资源管理器预览。

</details>

## 格式支持

| 文件 | 可预览内容 | 打开提示 |
| --- | --- | --- |
| **GLB** | 网格、材质、骨骼和节点动画 | 支持 Draco、Meshopt 和 Basis Universal KTX2 |
| **glTF 2.0** | 内嵌或外部网格、材质和动画 | 保留 `.bin` 和贴图的相对路径，或与模型一同选中 |
| **FBX** | 静态网格、蒙皮、贴图和动画 | 在底栏切换动画片段 |
| **OBJ** | 静态网格、MTL 颜色和透明度、漫反射、法线和自发光贴图 | 保留 OBJ、MTL 和贴图的目录结构 |
| **STL** | 文本和二进制三角网格 | 按顶点顺序重算法线，跳过退化三角面 |
| **PLY** | 顶点色、法线和多边形网格 | 支持文本及大端、小端二进制编码，暂不支持纯点云 |

形态键目前显示基础网格。遇到无法打开的文件，可以[提交问题](https://github.com/Nyderlandai/model-quicklook/issues)，附上软件版本、模型格式和报错信息。

## 常用操作

| 操作 | 鼠标或快捷键 |
| --- | --- |
| 旋转、平移、缩放 | 左键拖动、右键拖动、滚轮 |
| 材质、实体、线框、叠加 | <kbd>1</kbd>　<kbd>2</kbd>　<kbd>3</kbd>　<kbd>4</kbd> |
| 让模型填满视口 | <kbd>F</kbd> |
| 显示或隐藏地面网格 | <kbd>G</kbd> |
| 切换正交方向、恢复透视 | 右上角视图方块或下拉菜单、<kbd>Home</kbd> |
| 播放或暂停 | <kbd>Space</kbd> |
| 打开或关闭设置 | <kbd>Ctrl</kbd> + <kbd>,</kbd>、<kbd>Esc</kbd> |

## 从源码构建

模型快览使用 Rust、egui 和 wgpu。

在 Windows x64 上准备 Rust 1.94 或更高版本、MSVC 和 Windows SDK，在仓库根目录运行以下命令。

```powershell
cargo build --release --locked
cargo test --workspace --release --locked
.\target\release\model-preview.exe
```

<details>
<summary>真实模型测试、GPU 像素回归和安装包打包</summary>

设置环境变量 `MODEL_PREVIEW_SAMPLE_DIR` 后再运行上面的测试命令，可额外验证目录中的 `CesiumMan.glb`、`Samba Dancing.fbx`、`LittlestTokyo.glb` 和 `coffeemat.glb`。

在有图形会话的 Windows 上，安装 Python 和 Pillow 后可运行视口像素回归。

```powershell
python tests/viewport.py target/release/model-preview.exe output/viewport-verify
```

打包需要 NSIS 3。将 `makensis.exe` 加入 PATH，或用 `-NsisCompiler` 指定完整路径。

```powershell
pwsh -File installer/build.ps1
```

安装包保存在 `dist/`。安装后，用外形不同的模型验证 Windows Shell 缩略图。

```powershell
python thumbnail/tests/explorer.py output/thumbs a.glb b.fbx c.obj d.stl e.ply embedded.gltf
```

</details>

---

本项目采用 [MIT 许可证](LICENSE)。第三方依赖遵循各自的许可证。
