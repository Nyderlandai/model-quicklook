# 模型快览 · Rust

模型快览是一个用 Rust、egui 和 wgpu 编写的 Windows 3D 模型查看器。把 GLB、FBX 或 OBJ 拖入窗口即可预览，也可同时选择模型和独立贴图。文件读取、解析和模型缓冲区准备在后台线程执行。

![OBJ 的材质叠加网格线预览](docs/obj-preview.png)

OBJ 支持静态网格、MTL 基础颜色和透明度，以及漫反射、法线和自发光贴图。保持 OBJ、MTL 和贴图的相对路径即可自动读取，也可在窗口顶部补选缺失贴图。

安装版为 GLB、FBX 和 OBJ 注册 Windows 资源管理器缩略图。选择「查看 → 大图标」或「超大图标」即可查看模型轮廓。缩略图显示静态几何和文件内的基础色，由 Windows 缓存。外部贴图、动画和精确材质请在模型快览的主窗口查看。资源管理器会对超过 24 MiB、超出网格预算或无法渲染的文件显示普通图标。

界面自动跟随 Windows「设置 → 个性化 → 颜色」中的应用亮色／暗色模式和强调色。系统切换后，打开的窗口会自动更新。

| 操作 | 控件或快捷键 |
| --- | --- |
| 打开模型 | 顶部按钮或 `Ctrl+O` |
| 补选缺失贴图 | 顶部「补选贴图」中逐张选择，变更应用于当前预览 |
| 旋转、平移、缩放 | 左键拖动、右键拖动、滚轮 |
| 切换正交视角 | 右上角方块或下拉菜单 |
| 恢复透视 | 主页按钮或 `Home` |
| 材质、实体、线框 | 左侧按钮或 `1`、`2`、`3` |
| 材质叠加网格线 | 左侧「叠加」或 `4` |
| 构图适配、网格 | 左侧按钮或 `F`、`G` |
| 动画 | 底栏选择片段，空格播放或暂停，拖动时间轴定位 |

已验证骨骼和节点动画、Draco 几何、Meshopt 缓冲区与 Basis Universal KTX2 贴图。形态键目前显示基础网格。界面下方的首帧用时从选择文件计到记录首帧绘制命令。

## 构建与测试

需要 Rust 1.94、MSVC 与 Windows SDK。目标系统为 Windows 10 或 11 x64。

```powershell
cargo build --release --locked
cargo test --workspace --release --locked
.\target\release\model-preview.exe
```

可设置 `MODEL_PREVIEW_SAMPLE_DIR` 为含 `CesiumMan.glb`、`Samba Dancing.fbx`、`LittlestTokyo.glb` 和 `coffeemat.glb` 的目录，运行真实样本回归。

在有图形会话的 Windows 上，可用 Python 和 Pillow 运行视口像素回归。

```powershell
python tests/viewport.py target/release/model-preview.exe output/viewport-verify
```

构建安装包时还需 NSIS 3。将 `makensis.exe` 加入 PATH 后执行 `pwsh -File installer/build.ps1`，也可以通过 `-NsisCompiler` 指定其完整路径。安装包生成在 `dist/`，为当前用户创建开始菜单快捷方式并注册资源管理器缩略图。可在 Windows「设置 → 应用」中卸载。

装好缩略图处理器后，可用 `python thumbnail/tests/explorer.py output/thumbs 模型1.glb 模型2.fbx 模型3.obj` 通过 Windows Shell 实际提取和检查缩略图。

## 许可证

项目采用 [MIT 许可证](LICENSE)。第三方依赖由各自的许可证授权。
