use std::{
    io,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use model_preview::{
    i18n::{Language, text},
    import::MODEL_EXTENSIONS,
};
use windows::{
    Win32::UI::{
        Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, ShellExecuteW},
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
    core::w,
};
use winreg::{RegKey, enums::*, transaction::Transaction};

const APP: &str = "ModelQuicklook";
const PREFS: &str = r"Software\ModelQuicklook";
const REGISTERED: &str = r"Software\RegisteredApplications";
const CAPABILITIES: &str = r"Software\ModelQuicklook\Capabilities";
const FILES: &str = r"Software\ModelQuicklook\Capabilities\FileAssociations";
const THUMBNAIL: &str = "{EB7151C4-239F-4590-9FA4-6878E2EF1AE3}";
const HANDLER: &str = r"ShellEx\{E357FCCD-A995-4576-B01F-234630154E96}";
const SERVER: &str =
    r"Software\Classes\CLSID\{EB7151C4-239F-4590-9FA4-6878E2EF1AE3}\InprocServer32";

pub const CACHE_OPTIONS: [u32; 5] = [0, 64, 128, 256, 512];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Browsing {
    pub preload: bool,
    pub watch: bool,
    pub resident: bool,
    pub peek: bool,
}

impl Default for Browsing {
    fn default() -> Self {
        Self {
            preload: true,
            watch: true,
            resident: false,
            peek: false,
        }
    }
}
impl Browsing {
    fn from_bits(n: u32) -> Self {
        Self {
            preload: n & 1 != 0,
            watch: n & 2 != 0,
            resident: n & 4 != 0,
            peek: n & 8 != 0,
        }
    }
    fn bits(self) -> u32 {
        self.preload as u32
            | (self.watch as u32) << 1
            | (self.resident as u32) << 2
            | (self.peek as u32) << 3
    }
    pub fn save(self) -> Result<()> {
        RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(PREFS)?
            .0
            .set_value("Browsing", &self.bits())?;
        Ok(())
    }
}

pub struct Settings {
    pub gpu_acceleration: bool,
    pub browsing: Browsing,
    pub language: LanguageChoice,
    pub installed: bool,
    pub thumbnails: bool,
    pub preview_count: usize,
    pub formats: Vec<bool>,
    pub cache_mb: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageChoice {
    Auto,
    Manual(Language),
}

impl LanguageChoice {
    pub fn from_code(code: &str) -> Self {
        if code.eq_ignore_ascii_case("auto") {
            Self::Auto
        } else {
            Self::Manual(Language::from_code(code))
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Manual(lang) => lang.code(),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => text().auto,
            Self::Manual(lang) => lang.name(),
        }
    }

    pub fn resolve(self) -> Language {
        match self {
            Self::Manual(lang) => lang,
            Self::Auto => windows_language(unsafe {
                windows::Win32::Globalization::GetUserDefaultUILanguage()
            }),
        }
    }
}

fn windows_language(id: u16) -> Language {
    // PRIMARYLANGID removes the region bits. All Chinese regions use our zh-CN catalog.
    match id & 0x03ff {
        0x04 => Language::Chinese,
        0x11 => Language::Japanese,
        0x12 => Language::Korean,
        _ => Language::English,
    }
}

struct Registry {
    user: RegKey,
    classes: RegKey,
}

fn read(key: &RegKey, path: &str, name: &str) -> Option<String> {
    key.open_subkey(path).ok()?.get_value(name).ok()
}

fn preview_key(ext: &str) -> String {
    format!(r"Software\Classes\SystemFileAssociations\.{ext}\{HANDLER}")
}

fn handler_dll(exe: &Path) -> PathBuf {
    exe.with_file_name("thumbnail").join(format!(
        "model-preview-thumbnail-{}.dll",
        env!("CARGO_PKG_VERSION")
    ))
}

impl Registry {
    fn current() -> Self {
        Self {
            user: RegKey::predef(HKEY_CURRENT_USER),
            classes: RegKey::predef(HKEY_CLASSES_ROOT),
        }
    }

    fn language(&self) -> LanguageChoice {
        LanguageChoice::from_code(&read(&self.user, PREFS, "Language").unwrap_or_default())
    }

    fn save_language(&self, lang: LanguageChoice) -> Result<()> {
        self.user
            .create_subkey(PREFS)?
            .0
            .set_value("Language", &lang.code())?;
        Ok(())
    }

    fn preference(&self, name: &str) -> Option<u32> {
        self.user.open_subkey(PREFS).ok()?.get_value(name).ok()
    }

    fn gpu_acceleration(&self) -> bool {
        // A missing value includes upgrades from releases before the switch.
        self.preference("GpuAcceleration") != Some(0)
    }

    fn set_gpu_acceleration(&self, enabled: bool) -> Result<()> {
        self.user
            .create_subkey(PREFS)?
            .0
            .set_value("GpuAcceleration", &u32::from(enabled))?;
        Ok(())
    }

    fn read_settings(&self) -> Settings {
        let installed = read(&self.user, SERVER, "").is_some_and(|path| {
            let path = Path::new(&path);
            path.is_file()
                && path.file_name() == handler_dll(Path::new("model-preview.exe")).file_name()
        });
        let formats = MODEL_EXTENSIONS
            .iter()
            .map(|ext| read(&self.user, FILES, &format!(".{ext}")) == Some(format!("{APP}.{ext}")))
            .collect();
        let preview_count = MODEL_EXTENSIONS
            .iter()
            .filter(|ext| read(&self.user, &preview_key(ext), "").as_deref() == Some(THUMBNAIL))
            .count();
        Settings {
            gpu_acceleration: self.gpu_acceleration(),
            language: self.language(),
            browsing: self
                .preference("Browsing")
                .map(Browsing::from_bits)
                .unwrap_or_default(),
            installed,
            thumbnails: installed && self.preference("Thumbnails").unwrap_or(1) != 0,
            preview_count,
            formats,
            cache_mb: self
                .preference("TextureCacheMiB")
                .filter(|v| CACHE_OPTIONS.contains(v))
                .unwrap_or(128),
        }
    }

    fn default_program(&self, ext: &str) -> Option<String> {
        let choice = format!(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{ext}\UserChoice"
        );
        read(&self.user, &choice, "ProgId").or_else(|| read(&self.classes, &format!(".{ext}"), ""))
    }

    fn configure_previews(&self, tx: &Transaction, enable: bool) -> Result<()> {
        for ext in MODEL_EXTENSIONS {
            let key = preview_key(ext);
            if !enable {
                self.remove_values(tx, &key, &[("", THUMBNAIL)])?;
                continue;
            }
            let mut keys = vec![
                format!(r".{ext}\{HANDLER}"),
                format!(r"SystemFileAssociations\.{ext}\{HANDLER}"),
            ];
            if let Some(prog) = self.default_program(ext) {
                keys.push(format!(r"{prog}\{HANDLER}"));
            }
            // Keep existing providers, including a higher-priority ProgID handler.
            if keys.iter().any(|path| {
                read(&self.classes, path, "").is_some_and(|v| !v.is_empty() && v != THUMBNAIL)
            }) {
                continue;
            }
            let (entry, _) = self.user.create_subkey_transacted(&key, tx)?;
            if entry
                .get_value::<String, _>("")
                .unwrap_or_default()
                .is_empty()
            {
                entry.set_value("", &THUMBNAIL)?;
            }
        }
        Ok(())
    }

    fn configure_format(&self, tx: &Transaction, ext: &str, enable: bool) -> Result<()> {
        ensure!(MODEL_EXTENSIONS.contains(&ext), "不支持的文件格式");
        let prog = format!("{APP}.{ext}");
        let extension = format!(".{ext}");
        let candidates = format!(r"Software\Classes\{extension}\OpenWithProgids");
        if enable {
            self.user
                .create_subkey_transacted(FILES, tx)?
                .0
                .set_value(&extension, &prog)?;
            self.user
                .create_subkey_transacted(&candidates, tx)?
                .0
                .set_value(&prog, &"")?;
        } else {
            self.remove_values(tx, FILES, &[(&extension, &prog)])?;
            self.remove_values(tx, &candidates, &[(&prog, "")])?;
        }
        Ok(())
    }

    fn remove_values(&self, tx: &Transaction, path: &str, values: &[(&str, &str)]) -> Result<()> {
        let key = match self
            .user
            .open_subkey_transacted_with_flags(path, tx, KEY_READ | KEY_WRITE)
        {
            Ok(key) => key,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err.into()),
        };
        for &(name, expected) in values {
            if key
                .get_value::<String, _>(name)
                .is_ok_and(|v| v.eq_ignore_ascii_case(expected))
            {
                key.delete_value(name)?;
            }
        }
        let info = key.query_info()?;
        if info.values == 0 && info.sub_keys == 0 && path != REGISTERED {
            drop(key);
            self.user.delete_subkey_transacted(path, tx)?;
        }
        Ok(())
    }

    fn install(&self, exe: &Path) -> Result<()> {
        let dll = handler_dll(exe);
        ensure!(dll.is_file(), "缺少缩略图组件");
        let tx = Transaction::new()?;
        let set = |key: &str, name: &str, value: &str| -> io::Result<()> {
            self.user
                .create_subkey_transacted(key, &tx)?
                .0
                .set_value(name, &value)
        };
        set(SERVER, "", dll.to_str().context("缩略图组件路径无效")?)?;
        set(SERVER, "ThreadingModel", "Apartment")?;
        set(CAPABILITIES, "ApplicationName", "Model Quicklook")?;
        set(
            CAPABILITIES,
            "ApplicationDescription",
            "Preview 3D models, materials and animations",
        )?;
        set(
            CAPABILITIES,
            "ApplicationIcon",
            &format!(r#""{}",0"#, exe.display()),
        )?;
        set(REGISTERED, APP, CAPABILITIES)?;
        for ext in MODEL_EXTENSIONS {
            let prog = format!(r"Software\Classes\{APP}.{ext}");
            set(&prog, "", &format!("{} 3D model", ext.to_ascii_uppercase()))?;
            set(
                &format!(r"{prog}\DefaultIcon"),
                "",
                &format!(r#""{}",0"#, exe.display()),
            )?;
            set(
                &format!(r"{prog}\shell\open\command"),
                "",
                &format!(r#""{}" "%1""#, exe.display()),
            )?;
            let enabled = self.preference(&format!("Format.{ext}")).unwrap_or(1) != 0;
            self.configure_format(&tx, ext, enabled)?;
        }
        self.configure_previews(&tx, self.preference("Thumbnails").unwrap_or(1) != 0)?;
        tx.commit()?;
        Ok(())
    }

    fn uninstall(&self, exe: &Path) -> Result<()> {
        let icon = format!(r#""{}",0"#, exe.display());
        let command = format!(r#""{}" "%1""#, exe.display());
        let server = read(&self.user, SERVER, "");
        let owns_server = server.as_ref().is_some_and(|s| {
            let path = Path::new(s);
            let folder = exe.with_file_name("thumbnail");
            path.parent()
                .is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(folder.as_os_str()))
                && path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|file| {
                        let file = file.to_ascii_lowercase();
                        file.starts_with("model-preview-thumbnail-") && file.ends_with(".dll")
                    })
        });
        let owns_app = read(&self.user, CAPABILITIES, "ApplicationIcon")
            .map_or(owns_server, |v| v.eq_ignore_ascii_case(&icon));
        // A missing or stale COM registration must not leave a broken Open With
        // command. Conversely, an old uninstaller must not remove another copy.
        let tx = Transaction::new()?;
        if owns_server || (server.is_none() && owns_app) {
            self.configure_previews(&tx, false)?;
            self.remove_values(
                &tx,
                SERVER,
                &[
                    ("", server.as_deref().unwrap_or_default()),
                    ("ThreadingModel", "Apartment"),
                ],
            )?;
            self.remove_values(&tx, &format!(r"Software\Classes\CLSID\{THUMBNAIL}"), &[])?;
        }
        for ext in MODEL_EXTENSIONS {
            let prog = format!(r"Software\Classes\{APP}.{ext}");
            let open = format!(r"{prog}\shell\open\command");
            let ours =
                read(&self.user, &open, "").map_or(owns_app, |v| v.eq_ignore_ascii_case(&command));
            if !ours {
                continue;
            }
            self.configure_format(&tx, ext, false)?;
            self.remove_values(&tx, &open, &[("", &command)])?;
            self.remove_values(&tx, &format!(r"{prog}\shell\open"), &[])?;
            self.remove_values(&tx, &format!(r"{prog}\shell"), &[])?;
            self.remove_values(&tx, &format!(r"{prog}\DefaultIcon"), &[("", &icon)])?;
            self.remove_values(
                &tx,
                &prog,
                &[("", &format!("{} 3D model", ext.to_ascii_uppercase()))],
            )?;
        }
        if owns_app {
            self.remove_values(&tx, REGISTERED, &[(APP, CAPABILITIES)])?;
            self.remove_values(
                &tx,
                CAPABILITIES,
                &[
                    ("ApplicationName", "Model Quicklook"),
                    (
                        "ApplicationDescription",
                        "Preview 3D models, materials and animations",
                    ),
                    ("ApplicationIcon", &icon),
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn change(&self, format: Option<&str>, enabled: bool) -> Result<()> {
        let tx = Transaction::new()?;
        let preference = if let Some(ext) = format {
            if !enabled
                && self
                    .default_program(ext)
                    .is_some_and(|v| v.eq_ignore_ascii_case(&format!("{APP}.{ext}")))
            {
                anyhow::bail!("{} (.{ext})", text().change_default);
            }
            self.configure_format(&tx, ext, enabled)?;
            format!("Format.{ext}")
        } else {
            self.configure_previews(&tx, enabled)?;
            "Thumbnails".to_owned()
        };
        self.user
            .create_subkey_transacted(PREFS, &tx)?
            .0
            .set_value(&preference, &u32::from(enabled))?;
        tx.commit()?;
        Ok(())
    }
}

pub fn language() -> LanguageChoice {
    Registry::current().language()
}

pub fn set_language(lang: LanguageChoice) -> Result<()> {
    Registry::current().save_language(lang)
}

pub fn settings() -> Settings {
    Registry::current().read_settings()
}

pub fn gpu_acceleration() -> bool {
    Registry::current().gpu_acceleration()
}

pub fn set_gpu_acceleration(enabled: bool) -> Result<()> {
    Registry::current().set_gpu_acceleration(enabled)
}

pub fn configure_installation(install: bool) -> Result<()> {
    let exe = std::env::current_exe()?;
    let registry = Registry::current();
    if install {
        registry.install(&exe)?;
    } else {
        registry.uninstall(&exe)?;
    }
    associations_changed();
    Ok(())
}

pub fn set_cache_mb(mb: u32) -> Result<()> {
    ensure!(CACHE_OPTIONS.contains(&mb), "缓存容量无效");
    RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(PREFS)?
        .0
        .set_value("TextureCacheMiB", &mb)?;
    Ok(())
}

pub fn change_registration(format: Option<&str>, enabled: bool) -> Result<()> {
    let registry = Registry::current();
    ensure!(registry.read_settings().installed, text().install);
    registry.change(format, enabled)?;
    associations_changed();
    Ok(())
}

fn associations_changed() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

pub fn default_apps() -> Result<()> {
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("ms-settings:defaultapps?registeredAppUser=ModelQuicklook"),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    ensure!(result.0 as isize > 32, text().apps_hint);
    Ok(())
}

pub fn refresh_previews(paths: &[PathBuf]) -> Result<usize> {
    use windows::{
        Win32::{
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            UI::Shell::{
                IShellItem, IThumbnailCache, LocalThumbnailCache, SHCNE_UPDATEITEM, SHCNF_PATHW,
                SHCreateItemFromParsingName, WTS_FORCEEXTRACTION,
            },
        },
        core::HSTRING,
    };
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    // This function runs on a dedicated thread. Explorer owns the thumbnail database.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let _apartment = Apartment;
    let cache: IThumbnailCache =
        unsafe { CoCreateInstance(&LocalThumbnailCache, None, CLSCTX_INPROC_SERVER)? };
    let mut refreshed = 0;
    for file in paths.iter().filter(|p| model_preview::import::is_model(p)) {
        let path = HSTRING::from(file.as_os_str());
        let item: windows::core::Result<IShellItem> =
            unsafe { SHCreateItemFromParsingName(&path, None) };
        if let Ok(item) = item {
            let mut image = None;
            if unsafe {
                cache.GetThumbnail(
                    &item,
                    256,
                    WTS_FORCEEXTRACTION,
                    Some(&mut image),
                    None,
                    None,
                )
            }
            .is_ok()
            {
                unsafe {
                    SHChangeNotify(
                        SHCNE_UPDATEITEM,
                        SHCNF_PATHW,
                        Some(path.as_ptr().cast()),
                        None,
                    )
                };
                refreshed += 1;
            }
        }
    }
    Ok(refreshed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_desktop_features_require_opt_in() {
        let prefs = Browsing::default();
        assert!(prefs.preload && prefs.watch);
        assert!(!prefs.peek && !prefs.resident);
        for i in 0..16 {
            assert_eq!(Browsing::from_bits(i).bits(), i);
        }
    }

    struct TestRoot(String);
    impl Drop for TestRoot {
        fn drop(&mut self) {
            let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.0);
        }
    }

    #[test]
    fn gpu_acceleration_defaults_on_and_preserves_explicit_choices() -> Result<()> {
        let root = TestRoot(format!(
            r"Software\ModelQuicklookGpuTest-{}",
            std::process::id()
        ));
        let user = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&root.0)?.0;
        let classes = user.create_subkey(r"Software\Classes")?.0;
        let registry = Registry { user, classes };
        assert!(registry.gpu_acceleration());
        assert!(registry.read_settings().gpu_acceleration);
        assert_eq!(registry.preference("GpuAcceleration"), None);
        registry.set_gpu_acceleration(false)?;
        assert!(!registry.read_settings().gpu_acceleration);
        assert!(!registry.gpu_acceleration());
        registry.set_gpu_acceleration(true)?;
        assert!(registry.gpu_acceleration());
        assert_eq!(registry.preference("GpuAcceleration"), Some(1));
        assert_eq!(registry.preference("Browsing"), None);
        Ok(())
    }

    #[test]
    fn language_is_per_user_and_defaults_to_english() -> Result<()> {
        let root = TestRoot(format!(
            r"Software\ModelQuicklookLangTest-{}",
            std::process::id()
        ));
        let user = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&root.0)?.0;
        let classes = user.create_subkey(r"Software\Classes")?.0;
        let registry = Registry { user, classes };
        assert_eq!(
            registry.language(),
            LanguageChoice::Manual(Language::English)
        );
        registry.save_language(LanguageChoice::Auto)?;
        assert_eq!(registry.read_settings().language, LanguageChoice::Auto);
        assert_eq!(
            registry.language().resolve(),
            windows_language(unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() })
        );
        for lang in Language::ALL {
            registry.save_language(LanguageChoice::Manual(lang))?;
            assert_eq!(registry.language().resolve(), lang);
        }
        assert!(registry.preference("Thumbnails").is_none());
        Ok(())
    }

    #[test]
    fn windows_display_language_uses_region_independent_fallbacks() {
        for id in [0x0804, 0x1004, 0x0404, 0x0c04] {
            assert_eq!(windows_language(id), Language::Chinese);
        }
        assert_eq!(windows_language(0x0411), Language::Japanese);
        assert_eq!(windows_language(0x0412), Language::Korean);
        for id in [0, 0x0409, 0x0809, 0x040c] {
            assert_eq!(windows_language(id), Language::English);
        }
    }

    #[test]
    fn uninstall_cleans_our_file_associations_with_a_damaged_thumbnail_install() -> Result<()> {
        let root = TestRoot(format!(
            r"Software\ModelQuicklookRepairTest-{}",
            std::process::id()
        ));
        let user = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&root.0)?.0;
        let classes = user.create_subkey(r"Software\Classes")?.0;
        let registry = Registry { user, classes };
        let folder = std::env::temp_dir().join(format!("quicklook-repair-{}", std::process::id()));
        let exe = folder.join("model-preview.exe");
        let dll = handler_dll(&exe);
        std::fs::create_dir_all(dll.parent().unwrap())?;
        std::fs::write(&dll, b"placeholder")?;
        let other = r"C:\another\handler.dll";
        for server in [
            None,
            Some(
                dll.with_file_name("Model-Preview-Thumbnail-1.3.0.dll")
                    .to_string_lossy()
                    .into_owned(),
            ),
            Some(other.to_owned()),
        ] {
            registry.install(&exe)?;
            registry.uninstall(&folder.join("another/model-preview.exe"))?;
            assert!(registry.read_settings().formats.iter().all(|b| *b));
            if let Some(value) = &server {
                registry
                    .user
                    .create_subkey(SERVER)?
                    .0
                    .set_value("", value)?;
            } else {
                registry.user.delete_subkey(SERVER)?;
            }
            registry.uninstall(&exe)?;
            assert!(read(&registry.user, REGISTERED, APP).is_none());
            assert!(
                read(
                    &registry.user,
                    r"Software\Classes\ModelQuicklook.stl\shell\open\command",
                    ""
                )
                .is_none()
            );
            assert!(
                read(
                    &registry.user,
                    r"Software\Classes\.stl\OpenWithProgids",
                    "ModelQuicklook.stl"
                )
                .is_none()
            );
            assert_eq!(
                read(&registry.user, SERVER, ""),
                server.filter(|s| s == other)
            );
        }
        std::fs::remove_file(dll)?;
        std::fs::remove_dir(folder.join("thumbnail"))?;
        std::fs::remove_dir(folder)?;
        Ok(())
    }

    #[test]
    fn shell_settings_survive_upgrades_and_preserve_other_apps() -> Result<()> {
        let root = TestRoot(format!(
            r"Software\ModelQuicklookTest-{}",
            std::process::id()
        ));
        let user = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&root.0)?.0;
        let classes = user.create_subkey(r"Software\Classes")?.0;
        let registry = Registry { user, classes };
        let folder =
            std::env::temp_dir().join(format!("quicklook shell 测试-{}", std::process::id()));
        let exe = folder.join("model-preview.exe");
        let dll = handler_dll(&exe);
        std::fs::create_dir_all(dll.parent().unwrap())?;
        std::fs::write(&dll, b"placeholder")?;
        let foreign = preview_key("obj");
        registry
            .user
            .create_subkey(&foreign)?
            .0
            .set_value("", &"ThirdParty")?;
        let chooser = registry
            .user
            .create_subkey(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.stl\UserChoice",
            )?
            .0;
        chooser.set_value("ProgId", &"Original.App")?;
        let other = format!(r"Original.App\{HANDLER}");
        registry
            .classes
            .create_subkey(&other)?
            .0
            .set_value("", &"Existing.STL")?;
        registry.install(&exe)?;
        let settings = registry.read_settings();
        assert!(settings.installed && settings.thumbnails);
        assert!(settings.formats.iter().all(|v| *v));
        assert_eq!(settings.preview_count, MODEL_EXTENSIONS.len() - 2);
        assert_eq!(
            read(
                &registry.user,
                r"Software\Classes\ModelQuicklook.stl\shell\open\command",
                ""
            ),
            Some(format!(r#""{}" "%1""#, exe.display()))
        );
        registry.change(Some("stl"), false)?;
        registry.change(None, false)?;
        registry.install(&exe)?;
        let settings = registry.read_settings();
        assert!(!settings.thumbnails);
        assert_eq!(settings.preview_count, 0);
        assert!(read(&registry.user, FILES, ".stl").is_none());
        assert!(read(&registry.user, FILES, ".gltf").is_some());
        registry.change(Some("stl"), true)?;
        registry.change(None, true)?;
        assert_eq!(
            registry.read_settings().preview_count,
            MODEL_EXTENSIONS.len() - 2
        );
        assert_eq!(
            read(&registry.user, FILES, ".stl").as_deref(),
            Some("ModelQuicklook.stl")
        );
        chooser.set_value("ProgId", &"modelquicklook.stl")?;
        assert!(registry.change(Some("stl"), false).is_err());
        assert_eq!(
            read(&registry.user, FILES, ".stl").as_deref(),
            Some("ModelQuicklook.stl")
        );
        chooser.set_value("ProgId", &"Original.App")?;
        registry.uninstall(&exe)?;
        assert!(read(&registry.user, REGISTERED, APP).is_none());
        assert!(read(&registry.user, SERVER, "").is_none());
        assert_eq!(registry.read_settings().preview_count, 0);
        assert_eq!(
            read(&registry.user, &foreign, "").as_deref(),
            Some("ThirdParty")
        );
        assert_eq!(chooser.get_value::<String, _>("ProgId")?, "Original.App");
        assert!(registry.read_settings().formats.iter().all(|v| !v));
        std::fs::remove_file(dll)?;
        std::fs::remove_dir(folder.join("thumbnail"))?;
        std::fs::remove_dir(folder)?;
        Ok(())
    }
}
