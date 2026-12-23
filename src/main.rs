#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! rsenv：Windows 环境变量管理桌面应用（Rust + CPUI）。

mod app;
#[allow(dead_code)]
mod core;
mod i18n;
#[allow(dead_code)]
mod platform;

use cpui::{Bitmap, FontSpec, Options};

/// 应用窗口/任务栏图标（来自 assets/logo.png）。
fn app_icon() -> Bitmap {
    Bitmap::from_png(include_bytes!("../assets/logo.png")).expect("解析应用图标失败")
}

/// 从本地设置读取界面字体（取第一个非通用字体名）。
fn font_from_settings(data: &core::store::AppData) -> Option<FontSpec> {
    let generic = [
        "serif",
        "sans-serif",
        "monospace",
        "cursive",
        "fantasy",
        "system-ui",
    ];
    for part in data.settings.font_family.split(',') {
        let name = part.trim().trim_matches(|c| c == '"' || c == '\'');
        if name.is_empty() || generic.iter().any(|g| g.eq_ignore_ascii_case(name)) {
            continue;
        }
        return Some(FontSpec::Name(name.to_string()));
    }
    None
}

/// 设置进程级 AppUserModelID，让任务栏正确分组并显示应用标识。
fn set_app_user_model_id() {
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    let id: Vec<u16> = "caolib.rsenv\0".encode_utf16().collect();
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some(core::elevation::HELPER_FLAG) {
        if let Ok(store) = core::store::Store::default_location() {
            i18n::set_locale(store.load().settings.language);
        }
        std::process::exit(core::elevation::helper_main(&args[2..]));
    }
    set_app_user_model_id();
    let data = core::store::Store::default_location().ok().map(|s| s.load());
    let lang = data
        .as_ref()
        .map(|d| d.settings.language)
        .unwrap_or_default();
    let mut opts = Options::new("rsenv")
        .size(1100, 720)
        .min_size(800, 500)
        .centered()
        .icon(app_icon())
        .decorations(false)
        .locale(i18n::locale_for_cpui(lang))
        .keymap(app::keymap());
    i18n::set_locale(lang);
    if let Some(data) = &data {
        if let Some(f) = font_from_settings(data) {
            opts = opts.font(f);
        }
        if data.settings.remember_window_geometry {
            let w = data.ui.window;
            if let (Some(width), Some(height)) = (w.width, w.height) {
                opts = opts.size(width.max(800.0), height.max(500.0));
            }
            if let (Some(x), Some(y)) = (w.x, w.y) {
                opts = opts.position(x, y);
            }
            if w.maximized {
                opts = opts.maximized(true);
            }
        }
    }
    if let Err(e) = cpui::run(opts, app::RsenvApp::new()) {
        eprintln!("{}: {e}", crate::t!("app-start-failed"));
    }
}
