//! Shared by the UI and background importer. The default is independent of Windows locale.
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Language {
    #[default]
    English,
    Chinese,
    Japanese,
    Korean,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

impl Language {
    pub const ALL: [Self; 4] = [Self::English, Self::Chinese, Self::Japanese, Self::Korean];

    pub fn code(self) -> &'static str {
        ["en", "zh-CN", "ja", "ko"][self as usize]
    }
    pub fn name(self) -> &'static str {
        ["English", "简体中文", "日本語", "한국어"][self as usize]
    }
    pub fn from_code(code: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|lang| lang.code().eq_ignore_ascii_case(code))
            .unwrap_or_default()
    }
    pub fn current() -> Self {
        Self::ALL[CURRENT.load(Ordering::Relaxed) as usize]
    }
    pub fn activate(self) {
        CURRENT.store(self as u8, Ordering::Relaxed);
    }
}

pub fn text() -> &'static Labels {
    &LABELS[Language::current() as usize]
}

// One row per message. Adding a label requires translations for all four locales.
macro_rules! catalog {
    ($($key:ident: [$en:literal, $zh:literal, $ja:literal, $ko:literal]),+ $(,)?) => {
        pub struct Labels { $(pub $key: &'static str,)+ }
        static LABELS: [Labels; 4] = [
            Labels { $($key: $en,)+ }, Labels { $($key: $zh,)+ },
            Labels { $($key: $ja,)+ }, Labels { $($key: $ko,)+ },
        ];
        #[test]
        fn translations_are_complete_and_preferences_round_trip() {
            assert_eq!(Language::from_code(""), Language::English);
            assert_eq!(Language::from_code("unknown"), Language::English);
            for lang in Language::ALL {
                assert_eq!(Language::from_code(lang.code()), lang);
                let labels = &LABELS[lang as usize];
                $(assert!(!labels.$key.trim().is_empty(), "{}", stringify!($key));)+
            }
        }
    }
}

#[rustfmt::skip]
catalog! {
    previous: ["Previous model (←)", "上一个模型（←）", "前のモデル (←)", "이전 모델 (←)"],
    next_model: ["Next model (→)", "下一个模型（→）", "次のモデル (→)", "다음 모델 (→)"],
    reload: ["Reload (F5)", "重新加载（F5）", "再読み込み (F5)", "새로 고침 (F5)"],
    fullscreen: ["Full screen (F11)", "全屏（F11）", "全画面 (F11)", "전체 화면 (F11)"],
    leave_full: ["Exit full screen (Esc)", "退出全屏（Esc）", "全画面を終了 (Esc)", "전체 화면 종료 (Esc)"],
    filmstrip: ["Show thumbnails (T)", "缩略图条（T）", "サムネイル一覧 (T)", "미리 보기 목록 (T)"],
    browsing: ["Browsing", "浏览设置", "ブラウズ", "탐색"],
    preload: ["Preload nearby models", "预加载相邻模型", "前後のモデルを先読み", "이전 및 다음 모델 미리 불러오기"],
    auto_refresh: ["Reload when the file changes", "文件修改后自动刷新", "変更時に自動で再読み込み", "파일 변경 시 자동 새로 고침"],
    resident: ["Keep running in the tray", "关闭后常驻托盘", "閉じた後もトレイに常駐", "닫을 때 트레이에서 계속 실행"],
    peek: ["Space to preview in Explorer", "资源管理器空格预览", "エクスプローラーでスペースキーを使う", "탐색기에서 스페이스바로 미리 보기"],
    browse_hint: ["Space preview works while the viewer is running. Right-click the tray icon to quit.", "空格预览仅在程序运行时生效。右键点击托盘图标可彻底退出。", "起動中のみスペースキーでプレビューできます。終了するにはトレイのアイコンを右クリックしてください。", "앱 실행 중에만 스페이스바 미리 보기가 작동합니다. 트레이 아이콘을 오른쪽 클릭하여 종료하세요."],
    restore_window: ["Show Model Quicklook", "恢复模型快览", "ウィンドウを表示", "창 복원"],
    quit: ["Quit", "彻底退出", "終了", "종료"],
    tray_error: ["Tray unavailable. Closing will quit the viewer.", "托盘不可用，关闭窗口会退出程序。", "トレイを利用できないため、閉じると終了します。", "트레이를 사용할 수 없어 창을 닫으면 종료됩니다."],
    loading_textures: ["Loading textures…", "正在加载贴图…", "テクスチャを読み込み中…", "텍스처 불러오는 중…"],
    folder_keys: ["←  →   Browse", "←  →   切换模型", "←  →   モデル切替", "←  →   모델 전환"],
    control_keys: ["Ctrl + ←  →   Keep view", "Ctrl + ←  →   保持视角", "Ctrl + ←  →   視点を維持", "Ctrl + ←  →   시점 유지"],
    drop_hint: ["or drop files here", "或拖入模型文件", "またはここにドロップ", "또는 여기에 파일 놓기"],
    preview_hint: ["Space or Esc to return", "空格或 Esc 返回", "スペースまたは Esc で戻る", "스페이스바 또는 Esc로 돌아가기"],
    title: ["Model Quicklook", "模型快览", "モデルクイックルック", "모델 퀵룩"],
    settings: ["Settings", "设置", "設定", "설정"],
    language: ["Language", "语言", "言語", "언어"],
    auto: ["Auto (Windows)", "自动（跟随 Windows）", "自動 (Windows)", "자동 (Windows)"],
    language_fail: ["Could not save the language.", "无法保存语言设置。", "言語設定を保存できません。", "언어 설정을 저장할 수 없습니다."],
    settings_tip: ["Settings (Ctrl+,)", "设置（Ctrl+,）", "設定 (Ctrl+,)", "설정 (Ctrl+,)"],
    close_settings: ["Close settings (Esc)", "关闭设置（Esc）", "設定を閉じる (Esc)", "설정 닫기 (Esc)"],
    open: ["Open model", "打开模型", "モデルを開く", "모델 열기"],
    open_tip: ["Open a model and its textures (Ctrl+O)", "打开模型或同时选中贴图（Ctrl+O）", "モデルとテクスチャを開く (Ctrl+O)", "모델 및 텍스처 열기 (Ctrl+O)"],
    open_shortcut: ["Ctrl+O   Open model", "Ctrl+O   打开模型", "Ctrl+O   モデルを開く", "Ctrl+O   모델 열기"],
    choose: ["Choose a model", "选择模型文件", "モデルを選択", "모델 선택"],
    drop: ["Drop a model here or click to open", "拖入模型或点击打开", "モデルをドロップするかクリックして開く", "모델을 끌어 놓거나 클릭하여 열기"],
    release: ["Release to open the model", "松开以打开模型", "ドロップして開く", "놓아서 모델 열기"],
    files: ["3D models and companion files", "三维模型与附属文件", "3D モデルと関連ファイル", "3D 모델 및 관련 파일"],
    supported: ["Supported formats", "支持的格式", "対応形式", "지원 형식"],
    read: ["Loading", "正在读取", "読み込み中", "불러오는 중"],
    loading: ["Loading model…", "正在载入模型…", "モデルを読み込み中…", "모델을 불러오는 중…"],
    worker: ["Model loader stopped.", "模型加载线程已退出。", "モデルの読み込みが中断されました。", "모델 로더가 종료되었습니다."],
    open_error: ["Could not open", "无法打开", "開けませんでした", "열 수 없음"],
    gpu_error: ["No compatible GPU found", "找不到可用的原生 GPU 设备", "対応する GPU がありません", "호환되는 GPU를 찾을 수 없습니다"],
    cpu_error: ["No compatible software renderer found", "找不到可用的软件渲染设备", "対応するソフトウェアレンダラーがありません", "호환되는 소프트웨어 렌더러가 없습니다"],
    render_error: ["Cannot start the renderer. Check Windows and your graphics driver.", "无法启动渲染器，请检查 Windows 系统组件和显卡驱动。", "描画を開始できません。Windows とグラフィックスドライバーを確認してください。", "렌더링을 시작할 수 없습니다. Windows와 그래픽 드라이버를 확인하세요."],
    gpu_acceleration: ["GPU acceleration", "GPU 加速", "GPU アクセラレーション", "GPU 가속"],
    gpu_hint: ["Automatically use the CPU if no compatible GPU is available. Turn off to always use the CPU.", "没有可用的 GPU 时自动使用 CPU。关闭后始终使用 CPU 软件渲染。", "対応する GPU がない場合は自動で CPU を使用します。オフにすると常に CPU を使用します。", "사용 가능한 GPU가 없으면 자동으로 CPU를 사용합니다. 끄면 항상 CPU를 사용합니다."],
    gpu_restart: ["Quit the app completely and reopen it to apply this change.", "完全退出并重新打开程序后生效。", "アプリを完全に終了してから再起動すると反映されます。", "앱을 완전히 종료한 후 다시 열면 적용됩니다."],
    gpu_fallback: ["GPU unavailable. Using CPU rendering for this session.", "GPU 不可用，本次已自动切换到 CPU 软件渲染。", "GPU が使用できないため、今回は CPU で描画しています。", "GPU를 사용할 수 없어 이번에는 CPU로 렌더링합니다."],
    gpu_save_failed: ["Could not save the GPU setting.", "无法保存 GPU 加速设置。", "GPU 設定を保存できませんでした。", "GPU 설정을 저장할 수 없습니다."],
    gpu_retry: ["Software rendering is unavailable. Turn GPU acceleration back on and try again?", "软件渲染不可用。要重新开启 GPU 加速并重试吗？", "ソフトウェア描画を利用できません。GPU アクセラレーションを再度オンにして試しますか？", "소프트웨어 렌더링을 사용할 수 없습니다. GPU 가속을 다시 켜고 시도할까요?"],
    more: ["more warnings", "条其他提示", "件の追加メッセージ", "개의 추가 알림"],
    frame: ["First frame", "首帧", "初回描画", "첫 프레임"],
    meshes: ["Meshes", "网格数", "メッシュ数", "메시 수"],
    triangles: ["Triangles", "三角面", "三角形", "삼각형"],
    tex_count: ["Textures", "贴图数", "テクスチャ数", "텍스처 수"],
    navigation: ["Left drag to orbit   ·   Right drag to pan   ·   Scroll to zoom", "左键旋转   ·   右键平移   ·   滚轮缩放", "左ドラッグで回転   ·   右ドラッグで移動   ·   ホイールでズーム", "왼쪽 드래그로 회전   ·   오른쪽 드래그로 이동   ·   휠로 확대/축소"],
    clip: ["Clip", "动画", "クリップ", "클립"],
    no_animation: ["No clips", "无动画", "クリップなし", "클립 없음"],
    first: ["Go to start", "回到开头", "先頭に戻る", "처음으로"],
    pause: ["Pause", "暂停", "一時停止", "일시 정지"],
    play: ["Play", "播放", "再生", "재생"],
    pause_tip: ["Pause (Space)", "暂停（空格）", "一時停止 (Space)", "일시 정지 (Space)"],
    play_tip: ["Play (Space)", "播放（空格）", "再生 (Space)", "재생 (Space)"],
    loop_tip: ["Loop", "循环播放", "ループ再生", "반복 재생"],
    timeline: ["Timeline", "动画时间轴", "タイムライン", "타임라인"],
    material: ["Material", "材质", "マテリアル", "재질"],
    material_tip: ["Show materials (1)", "显示原始材质（1）", "マテリアルを表示 (1)", "원본 재질 표시 (1)"],
    solid: ["Solid", "实体", "ソリッド", "솔리드"],
    solid_tip: ["Show solid shading (2)", "显示纯色实体（2）", "単色で表示 (2)", "단색으로 표시 (2)"],
    wire: ["Wire", "线框", "ワイヤー", "와이어"],
    wire_tip: ["Show wireframe (3)", "显示三角线框（3）", "ワイヤーフレームを表示 (3)", "와이어프레임 표시 (3)"],
    overlay: ["Overlay", "叠加", "重ね表示", "오버레이"],
    overlay_tip: ["Overlay wireframe on materials (4)", "在材质上叠加三角线框（4）", "マテリアルにワイヤーを重ねる (4)", "재질 위에 와이어프레임 표시 (4)"],
    grid: ["Grid", "网格", "グリッド", "그리드"],
    grid_tip: ["Toggle grid (G)", "切换网格（G）", "グリッドを切り替え (G)", "그리드 전환 (G)"],
    fit: ["Fit", "适配", "全体表示", "맞춤"],
    fit_tip: ["Fit model to view (F)", "构图适配（F）", "全体を表示 (F)", "화면에 맞추기 (F)"],
    home: ["Reset perspective", "恢复透视", "透視投影に戻す", "원근 보기 복원"],
    home_tip: ["Reset perspective (Home)", "恢复透视（Home）", "透視投影に戻す (Home)", "원근 보기 복원 (Home)"],
    perspective: ["Perspective", "透视", "透視投影", "원근"],
    ortho: ["Orthographic", "正交", "平行投影", "직교"],
    front: ["Front", "前视", "正面", "정면"],
    back: ["Back", "后视", "背面", "후면"],
    right: ["Right", "右视", "右側面", "오른쪽"],
    left: ["Left", "左视", "左側面", "왼쪽"],
    top: ["Top", "顶视", "上面", "위"],
    bottom: ["Bottom", "底视", "下面", "아래"],
    cube_front: ["F", "前", "前", "앞"],
    cube_back: ["B", "后", "後", "뒤"],
    cube_right: ["R", "右", "右", "우"],
    cube_left: ["L", "左", "左", "좌"],
    cube_top: ["T", "顶", "上", "위"],
    cube_bottom: ["D", "底", "下", "밑"],
    relink: ["Relink", "补选贴图", "再リンク", "다시 연결"],
    missing: ["Missing textures", "缺失贴图", "見つからないテクスチャ", "누락된 텍스처"],
    complete: ["All textures linked", "贴图已补齐", "すべてのテクスチャをリンクしました", "모든 텍스처가 연결되었습니다"],
    reading: ["Loading…", "读取中…", "読み込み中…", "불러오는 중…"],
    pick: ["Choose texture", "选择贴图", "テクスチャを選択", "텍스처 선택"],
    texture: ["Textures", "贴图", "テクスチャ", "텍스처"],
    texture_worker: ["Texture loader stopped.", "贴图加载线程已退出。", "テクスチャの読み込みが中断されました。", "텍스처 로더가 종료되었습니다."],
    relinked: ["Texture linked", "已补选贴图", "テクスチャをリンクしました", "텍스처 연결 완료"],
    invalid_texture: ["Cannot use this texture", "所选贴图不可用", "このテクスチャは使用できません", "이 텍스처를 사용할 수 없습니다"],
    disabled_hint: ["Previews are off. Windows may still show cached thumbnails.", "已停止生成预览图。Windows 可能仍显示以前缓存的图片。", "プレビューをオフにしました。キャッシュ済みの画像は引き続き表示されることがあります。", "미리 보기가 꺼졌습니다. Windows에 캐시된 이미지가 계속 표시될 수 있습니다."],
    choose_refresh: ["Choose models to refresh", "选择需要重新生成预览图的模型", "サムネイルを更新するモデルを選択", "미리 보기를 새로 고칠 모델 선택"],
    models: ["3D models", "三维模型", "3D モデル", "3D 모델"],
    refreshed: ["Thumbnails refreshed", "已刷新预览图", "サムネイルを更新しました", "미리 보기 새로 고침 완료"],
    check_files: ["Check file sizes, dependencies and formats.", "请检查文件大小、外部依赖和格式。", "サイズ、関連ファイル、形式を確認してください。", "파일 크기, 관련 파일 및 형식을 확인하세요."],
    interrupted: ["Thumbnail refresh interrupted.", "预览图刷新任务已中断。", "サムネイルの更新が中断されました。", "미리 보기 새로 고침이 중단되었습니다."],
    install: ["Install this version to manage file associations and Explorer thumbnails.", "安装当前版本后可管理文件关联和资源管理器预览图。", "ファイルの関連付けとサムネイルの管理には、このバージョンをインストールしてください。", "파일 연결과 탐색기 미리 보기를 관리하려면 이 버전을 설치하세요."],
    associations: ["File associations", "文件关联", "ファイルの関連付け", "파일 연결"],
    defaults: ["Default apps  ↗", "默认应用  ↗", "既定のアプリ  ↗", "기본 앱  ↗"],
    defaults_tip: ["Open Windows default apps", "打开 Windows 默认应用设置", "Windows の既定のアプリを開く", "Windows 기본 앱 설정 열기"],
    association_hint: ["Choose formats to list under “Open with”. Set the default app in Windows for double-clicking.", "勾选要加入「打开方式」的格式。要设为双击打开，请在 Windows 中选择默认应用。", "「プログラムから開く」に追加する形式を選択します。ダブルクリックで開くには Windows の既定のアプリを変更してください。", "‘연결 프로그램’에 추가할 형식을 선택하세요. 두 번 클릭하여 열려면 Windows에서 기본 앱을 설정하세요."],
    previews: ["Explorer thumbnails", "资源管理器预览图", "エクスプローラーのサムネイル", "탐색기 미리 보기"],
    previews_tip: ["Preview models in large and extra large icons", "在大图标和超大图标视图中显示模型", "大アイコンと特大アイコンでモデルを表示", "큰 아이콘과 아주 큰 아이콘으로 모델 표시"],
    not_installed: ["Not installed", "未安装", "未インストール", "설치되지 않음"],
    enabled: ["On", "已开启", "オン", "켜짐"],
    disabled: ["Off", "已关闭", "オフ", "꺼짐"],
    previews_hint: ["Use large or extra large icons. glTF needs embedded geometry and PLY needs faces.", "在大图标和超大图标中显示模型。glTF 须内嵌网格，PLY 须包含多边形面。", "大アイコンまたは特大アイコンで表示します。glTF には内蔵メッシュ、PLY には面が必要です。", "큰 아이콘 또는 아주 큰 아이콘을 사용하세요. glTF에는 내장 메시가, PLY에는 면이 필요합니다."],
    refreshing: ["Refreshing…", "正在刷新…", "更新中…", "새로 고치는 중…"],
    refresh: ["Refresh files…", "选择文件刷新", "ファイルを選んで更新", "파일 선택 후 새로 고침"],
    registered: ["Registered", "已注册", "登録済み", "등록됨"],
    preserved: [" · Other providers kept", " · 其他格式保留原处理器", " · 他の設定は保持", " · 기존 설정 유지"],
    off: ["Off", "关闭", "オフ", "끄기"],
    cache: ["Texture cache", "贴图缓存", "テクスチャキャッシュ", "텍스처 캐시"],
    memory: ["Memory limit", "内存上限", "メモリ上限", "메모리 한도"],
    save_failed: ["Cannot save cache settings.", "无法保存缓存设置。", "キャッシュ設定を保存できません。", "캐시 설정을 저장할 수 없습니다."],
    cache_hint: ["Reuse decoded textures in memory. Closing the app frees the cache. Nothing is written to disk.", "重复打开模型时复用已解码的贴图。关闭程序后自动释放，不占硬盘。", "読み込み済みのテクスチャをメモリ内で再利用します。終了時に解放され、ディスクには保存されません。", "디코딩한 텍스처를 메모리에서 재사용합니다. 종료 시 해제되며 디스크에 저장되지 않습니다."],
    clear: ["Clear cache", "清空缓存", "キャッシュを消去", "캐시 지우기"],
    cleared: ["Cache cleared. The current model keeps its textures.", "贴图缓存已清空。当前模型仍会使用已载入的贴图。", "キャッシュを消去しました。現在のモデルのテクスチャは維持されます。", "캐시를 지웠습니다. 현재 모델의 텍스처는 유지됩니다."],
    change_default: ["Change the default app in Windows first", "请先在 Windows 中更改默认应用", "先に Windows の既定のアプリを変更してください", "먼저 Windows에서 기본 앱을 변경하세요"],
    apps_hint: ["Open Apps → Default apps in Windows Settings", "请在 Windows 设置中打开「应用 → 默认应用」", "Windows の設定で「アプリ → 既定のアプリ」を開いてください", "Windows 설정에서 ‘앱 → 기본 앱’을 여세요"],
    not_found: ["Texture file not found", "找不到贴图文件", "テクスチャが見つかりません", "텍스처 파일을 찾을 수 없습니다"],
    file_read: ["Cannot read the file. Check its location and permissions.", "无法读取文件，请检查路径和访问权限。", "ファイルの場所とアクセス権を確認してください。", "파일 경로와 읽기 권한을 확인하세요."],
    no_faces: ["No triangle mesh found. Point clouds are not supported.", "未找到三角网格，暂不支持纯点云。", "三角形メッシュがありません。点群のみのファイルは未対応です。", "삼각형 메시가 없습니다. 포인트 클라우드만 있는 파일은 지원하지 않습니다."],
    invalid_mesh: ["The mesh contains invalid vertices or face indices.", "网格中有无效顶点或面索引。", "頂点または面のインデックスが不正です。", "메시의 정점 또는 면 인덱스가 잘못되었습니다."],
    too_large: ["This model exceeds the preview limits.", "该模型超出预览容量限制。", "モデルがプレビューの上限を超えています。", "모델이 미리 보기 한도를 초과합니다."],
    invalid_scene: ["The scene has missing or circular references.", "场景中有缺失或循环引用。", "シーンに欠落または循環参照があります。", "장면에 누락되거나 순환하는 참조가 있습니다."],
    invalid_version: ["This viewer requires glTF 2.0.", "需要 glTF 2.0 模型。", "glTF 2.0 が必要です。", "glTF 2.0 모델이 필요합니다."],
    missing_resource: ["Missing model data. Open the companion files together with the model.", "缺少模型数据，请同时选中附属文件。", "モデルと関連ファイルを一緒に開いてください。", "모델과 관련 파일을 함께 여세요."],
    bad_data: ["Incomplete or unsupported model", "数据不完整，无法加载", "不完全または未対応のモデルです", "불완전하거나 지원되지 않는 모델입니다"],
    unknown: ["Unnamed texture", "未命名贴图", "名前のないテクスチャ", "이름 없는 텍스처"],
    embedded: ["Embedded image", "内嵌图片", "埋め込み画像", "내장 이미지"],
    morph: ["Morph targets display the base mesh. Node and skeletal animation are available.", "此模型含形态键动画，当前仅播放节点和骨骼动画", "モーフはベースメッシュで表示されます。ノードとボーンのアニメーションに対応しています。", "모프는 기본 메시로 표시됩니다. 노드 및 골격 애니메이션을 지원합니다."],
    mtl_failed: ["Cannot read OBJ material library", "无法读取 OBJ 材质库", "OBJ マテリアルを読み込めません", "OBJ 재질을 읽을 수 없습니다"],
    buffer_failed: ["Open the model together with its missing data file", "请与模型一起打开缺失的数据文件", "不足しているデータファイルと一緒に開いてください", "누락된 데이터 파일을 모델과 함께 여세요"],
}
