<p align="right"><a href="README.md" lang="en">English</a> · <strong>简体中文</strong> · <a href="README.ja.md" lang="ja">日本語</a> · <a href="README.ko.md" lang="ko">한국어</a></p>

<p align="center">
  <img src="assets/model-quicklook.png" width="80" height="80" alt="模型快览图标">
</p>

<h1 align="center">模型快览 · Model Quicklook</h1>

<p align="center">
  <strong>Windows 原生 3D 模型快速预览器</strong><br>
  像看图片一样，用左右方向键翻看整个文件夹的模型。<br>
  打开 80,640 个三角面的 PLY，首帧中位数为 <a href="#打开速度"><strong>288 毫秒</strong></a>，含图形设备初始化。
</p>

<p align="center">
  <a href="https://github.com/Nyderlandai/model-quicklook/releases/download/v1.6.2/Model-Quicklook-1.6.2-Setup-x64.exe"><img src="docs/download-setup.svg" width="184" height="48" alt="下载安装版"></a>
  &nbsp;
  <a href="https://github.com/Nyderlandai/model-quicklook/releases/download/v1.6.2/Model-Quicklook-1.6.2-Portable-x64.exe"><img src="docs/download-portable.svg" width="184" height="48" alt="下载便携版"></a>
</p>

<p align="center">
  Windows 10 / 11 x64　·　<a href="https://github.com/Nyderlandai/model-quicklook/releases/tag/v1.6.2">v1.6.2 更新说明</a>　·　<a href="https://github.com/Nyderlandai/model-quicklook/releases/download/v1.6.2/SHA256SUMS.txt">SHA-256 校验值</a>　·　<a href="LICENSE">MIT</a>
</p>

![用底部缩略图条浏览六个模型，当前选中了带顶点色的 PLY](docs/ply-preview-zh.png)

**日常使用选[安装版](https://github.com/Nyderlandai/model-quicklook/releases/download/v1.6.2/Model-Quicklook-1.6.2-Setup-x64.exe)**，可以在资源管理器里预览模型并设置文件关联。**临时看模型选[便携版](https://github.com/Nyderlandai/model-quicklook/releases/download/v1.6.2/Model-Quicklook-1.6.2-Portable-x64.exe)**，下载单个 EXE 就能运行。两版均支持 10 种格式。

## 1.6.2 更新亮点

- **连续看模型。** 打开一个模型就能浏览同一文件夹，多选则只看选中的模型。按 **← / →** 切换，按住 **Ctrl** 再切换可保持视角和缩放，方便比较不同版本。
- **从缩略图跳转。** 鼠标移到视口下沿，或按 **T** 固定缩略图条，点击缩略图直接打开对应模型。
- **优先显示网格。** 程序在初始化图形设备的同时解析模型，先显示几何，再分批加载贴图。默认预加载相邻模型，并在主文件保存后自动刷新。
- **GPU 加速默认开启。** 程序依次尝试 Vulkan 和 DirectX 12。找不到可用的硬件设备时，会尝试用 CPU 软件渲染。
- **按空格预览。** 在[浏览设置](#在文件夹里挑模型)中开启「资源管理器空格预览」，就能用空格键打开或收起选中模型的预览。

## 打开速度

| 测试模型 | 三角面 | 首帧中位数 | 10 次实测范围 |
| --- | ---: | ---: | ---: |
| Spectrum.ply · 顶点色 | 80,640 | **288 毫秒** | 282–357 毫秒 |
| Trefoil.3mf · 压缩打印模型 | 80,640 | **295 毫秒** | 287–349 毫秒 |
| Samba Dancing.fbx · 1 段动画 | 55,320 | **296 毫秒** | 288–341 毫秒 |
| LittlestTokyo.glb · 4 张贴图、1 段动画 | 141,802 | **319 毫秒** | 308–361 毫秒 |

测试使用 1.6.2 便携版、Windows 11、Ryzen 7 9700X 和 GeForce RTX 5080，图形后端为 Vulkan，窗口大小为 1280 × 800。每个样本先预热一次，再通过 `--capture` 分别启动 10 次新进程。结果取整到毫秒。

计时从[解析完启动参数](src/main.rs#L52)到 [CPU 记录模型首帧绘制命令](src/render.rs#L973-L979)，包含图形设备初始化和模型加载。此时贴图可能仍在加载。计时不含 Windows 创建进程和显示器呈现的时间。1.5.0 的计时起点更晚，两个版本的数据无法直接比较。

可以在状态栏查看自己模型的「首帧」时间。在已有窗口中切换文件时，程序从收到打开请求开始计时，并复用已初始化的图形设备。

## 打开第一个模型

1. **打开模型。** 点击左上角的「打开模型」或按 <kbd>Ctrl</kbd> + <kbd>O</kbd>，也可以直接将文件拖入窗口。模型、贴图和附属文件可以一起选。遇到缺失贴图，点击顶部的「补选贴图」即可在当前预览中替换。
2. **检查网格。** 按 <kbd>4</kbd> 把三角网格线叠到材质上。点击右上角视图方块或下方的菜单切换方向，按 <kbd>Home</kbd> 回到透视视图。
3. **查看动画。** 有动画时，底栏会自动显示片段选择器和时间轴。按空格播放或暂停，拖动时间轴定位，也可以变速、循环播放。

| 材质叠加线框 | GPU 加速、文件关联和浏览设置 |
| :---: | :---: |
| [![亮色界面中带三角网格线的 OBJ 模型](docs/obj-preview-zh.png)](docs/obj-preview-zh.png) | [![设置窗口中的四种界面语言、十种格式、预览图开关和贴图缓存用量](docs/settings-zh.png)](docs/settings-zh.png) |

界面的亮暗模式和强调色跟随 Windows。首次启动默认英文。点击右上角齿轮，在 **Language** 里选择 **简体中文** 即可切换。也可选日语、韩语或 **Auto (Windows)**。自动模式在启动时读取 Windows 显示语言，中文统一使用简体中文，未支持的语言回退到英文。程序会为当前 Windows 用户保存选择。

### 渲染和刷新

- **GPU 加速**　支持独显和核显。设置顶部显示当前渲染设备，自动回退到 CPU 时会保留开关状态。手动关闭开关可指定软件渲染。更改后请彻底退出并重启程序。开启常驻时，右键单击托盘图标即可退出。
- **CPU 软件渲染**　需要系统提供可用的软件渲染器，例如 Microsoft WARP。此模式会关闭多重采样，模型边缘可能有锯齿。大网格、高清贴图和动画会更慢。
- **手动刷新**　自动刷新只监测主模型文件。只改了外部贴图、MTL 或 BIN 文件时，请按 **F5** 重新加载。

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

点击右上角齿轮，或按 <kbd>Ctrl</kbd> + <kbd>,</kbd> 打开设置。文件关联和资源管理器预览图需要安装版。

- **资源管理器空格预览**　启用后让程序保持运行，在资源管理器文件列表中选中一个模型，轻按空格查看，再按一次返回。
- **复用窗口**　用同一路径的程序打开新模型时，默认复用已有窗口。需要独立窗口可加 `--new-window`。开启「关闭后常驻托盘」能让图形设备保持就绪，也会占用部分内存和显存。托盘常驻和空格预览都默认关闭。

- **资源管理器预览图**　开启后，在文件夹里选择「大图标」或「超大图标」。模型改了但图片没变时，用「选择文件刷新」指定要更新的模型。关闭后，Windows 可能仍会显示已缓存的图片。
- **文件关联**　勾选格式即可将模型快览加入「打开方式」。要用双击直接打开，点「默认应用」并在 Windows 中确认。若某个格式已默认使用模型快览，先更换默认应用再取消勾选。
- **贴图缓存**　默认最多用 128 MiB 内存复用已解码的贴图。可关闭或选择 64、128、256、512 MiB。「清空缓存」不会影响当前模型，退出程序时缓存自动释放。

<details>
<summary>为什么有的文件仍显示普通图标？</summary>

先确认已安装缩略图组件，并且资源管理器允许显示缩略图。模型快览会保留其他软件已有的缩略图处理器。

缩略图只使用当前文件中的静态几何和基础色。对于依赖外部 `.bin` 的 glTF，请在主程序里打开。超过 24 MiB、超过 45 万个三角面或超出其他网格预算时，组件会跳过缩略图生成。底部缩略图条也有相同限制。仍可尝试在主窗口打开完整模型。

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
| **3MF** | 打印清单中的模型、组合件、变换和基础色 | 可检查模型网格，不显示切片参数与打印路径 |
| **DAE** | COLLADA 静态场景、多边形、UV 和漫反射材质 | 请保留贴图，不播放动画或计算蒙皮变形 |
| **3DS** | 3D Studio 静态网格、漫反射颜色和贴图 | 支持 `.3ds`，请先将 `.max` 场景导出为支持的格式 |
| **OFF** | 文本多边形网格、顶点色和法线 | 也可读取 `.off` 文件内的 COFF、NOFF 数据 |

形态键目前显示基础网格。遇到无法打开的文件，可以[提交问题](https://github.com/Nyderlandai/model-quicklook/issues)，附上软件版本、模型格式和报错信息。

## 常用操作

| 操作 | 鼠标或快捷键 |
| --- | --- |
| 旋转、平移、缩放 | 左键拖动、右键或中键拖动、滚轮 |
| 材质、实体、线框、叠加 | <kbd>1</kbd>　<kbd>2</kbd>　<kbd>3</kbd>　<kbd>4</kbd> |
| 上一个、下一个模型 | <kbd>←</kbd> / <kbd>→</kbd> 或鼠标侧键 |
| 保持视角切换模型 | <kbd>Ctrl</kbd> + <kbd>←</kbd> / <kbd>→</kbd> |
| 固定或收起缩略图条 | <kbd>T</kbd> |
| 重新加载当前模型 | <kbd>F5</kbd> |
| 切换全屏、退出全屏 | <kbd>F11</kbd>、<kbd>Esc</kbd> |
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
<summary>真实模型测试、GPU 和 CPU 像素回归、安装包打包</summary>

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
python thumbnail/tests/explorer.py output/thumbs a.glb b.fbx c.obj d.stl e.ply embedded.gltf f.3mf g.dae h.3ds i.off
```

</details>

---

本项目采用 [MIT 许可证](LICENSE)。第三方依赖遵循各自的许可证。内置[界面字体子集](assets/fonts)来自 [Noto Sans CJK](https://github.com/notofonts/noto-cjk/tree/main/Sans)，采用 [SIL 开源字体许可证 1.1](assets/fonts/OFL.txt)。
