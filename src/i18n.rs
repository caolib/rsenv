//! 界面文案本地化：语言包为 Fluent `.ftl` 文件，编译时嵌入。
//!
//! 文案以消息 id 引用：`t!("id")` 返回 `&'static str`，`t!("id", name = value)` 代入参数。
//! 当前语言由设置决定，切换后调用 [`set_locale`] 立即生效。

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentResource};

pub use fluent_bundle::FluentArgs;

use crate::core::model::{Language, Scope, UpdateFrequency};

mod catalog {
    use crate::core::model::Language;

    macro_rules! catalog {
        ($($file:literal),+ $(,)?) => {
            pub const FILES: &[&str] = &[$($file),+];
            const ZH_CN: &[&str] = &[$(include_str!(concat!("../locales/zh-CN/", $file, ".ftl"))),+];
            const EN_US: &[&str] = &[$(include_str!(concat!("../locales/en-US/", $file, ".ftl"))),+];
        };
    }

    catalog!["common", "app", "home", "groups", "config", "core"];

    pub(crate) fn sources(lang: Language) -> impl Iterator<Item = (&'static str, &'static str)> {
        let sources = match lang {
            Language::ZhCn => ZH_CN,
            Language::En => EN_US,
        };
        FILES.iter().copied().zip(sources.iter().copied())
    }
}

type Bundle = FluentBundle<FluentResource>;

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// 设置当前界面语言。
pub fn set_locale(lang: Language) {
    CURRENT.store(lang.index() as u8, Ordering::Relaxed);
}

/// 返回当前界面语言。
pub fn locale() -> Language {
    Language::ALL[usize::from(CURRENT.load(Ordering::Relaxed))]
}

fn langid(lang: Language) -> unic_langid::LanguageIdentifier {
    lang.tag().parse().expect("内置语言标签合法")
}

fn bundle(lang: Language) -> &'static Bundle {
    static BUNDLES: [OnceLock<Bundle>; Language::COUNT] = [const { OnceLock::new() }; Language::COUNT];
    BUNDLES[lang.index()].get_or_init(|| {
        let mut bundle = Bundle::new_concurrent(vec![langid(lang)]);
        bundle.set_use_isolating(false);
        for (file, source) in catalog::sources(lang) {
            let resource = FluentResource::try_new((*source).to_owned())
                .unwrap_or_else(|(_, errors)| panic!("{}/{file}.ftl: {errors:?}", lang.tag()));
            bundle
                .add_resource(resource)
                .unwrap_or_else(|errors| panic!("{}/{file}.ftl: {errors:?}", lang.tag()));
        }
        bundle
    })
}

fn lookup(lang: Language, id: &str, args: Option<&FluentArgs>) -> String {
    for lang in [lang, Language::ZhCn] {
        let bundle = bundle(lang);
        if let Some(pattern) = bundle.get_message(id).and_then(|message| message.value()) {
            let mut errors = Vec::new();
            let text = bundle.format_pattern(pattern, args, &mut errors);
            debug_assert!(errors.is_empty(), "{}: {id}: {errors:?}", lang.tag());
            return text.into_owned();
        }
    }
    debug_assert!(false, "语言包中没有消息 {id}");
    id.to_owned()
}

/// 供 [`t!`] 带参数形式调用。
#[doc(hidden)]
pub fn format(id: &str, args: &FluentArgs) -> String {
    lookup(locale(), id, Some(args))
}

/// 无参数消息的缓存槽位（每种语言一个）。
#[doc(hidden)]
pub struct Slot([OnceLock<&'static str>; Language::COUNT]);

impl Slot {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Slot([const { OnceLock::new() }; Language::COUNT])
    }

    pub fn get(&self, id: &'static str) -> &'static str {
        let lang = locale();
        self.0[lang.index()].get_or_init(|| lookup(lang, id, None).leak())
    }
}

/// 按消息 id 取当前语言的界面文案。
///
/// - `t!("id")`：返回 `&'static str`
/// - `t!("id", name = value)`：代入参数，返回 `String`
#[macro_export]
macro_rules! t {
    ($id:literal) => {{
        static SLOT: $crate::i18n::Slot = $crate::i18n::Slot::new();
        SLOT.get($id)
    }};
    ($id:literal, $($name:ident = $value:expr),+ $(,)?) => {{
        let mut args = $crate::i18n::FluentArgs::new();
        $(args.set(stringify!($name), $value);)+
        $crate::i18n::format($id, &args)
    }};
}

/// 框架内置控件文本（按钮、文件选择等）。
pub fn locale_for_cpui(lang: Language) -> cpui::Locale {
    match lang {
        Language::ZhCn => cpui::Locale::zh_cn(),
        Language::En => cpui::Locale::en(),
    }
}

pub fn scope_label(scope: Scope) -> &'static str {
    match scope {
        Scope::System => crate::t!("common-system"),
        Scope::User => crate::t!("common-user"),
    }
}

pub fn update_frequency_label(freq: UpdateFrequency) -> &'static str {
    match freq {
        UpdateFrequency::EveryStart => crate::t!("config-update-every-start"),
        UpdateFrequency::Daily => crate::t!("config-update-daily"),
        UpdateFrequency::Weekly => crate::t!("config-update-weekly"),
        UpdateFrequency::Off => crate::t!("config-update-off"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundles_load_for_all_languages() {
        for lang in Language::ALL {
            let b = bundle(lang);
            assert!(b.get_message("app-nav-env").is_some());
            assert!(b.get_message("config-language").is_some());
        }
        let mut args = FluentArgs::new();
        args.set("total", "3");
        args.set("system", "2");
        args.set("user", "1");
        assert!(lookup(Language::ZhCn, "app-stat-vars", Some(&args)).contains('3'));
        assert!(lookup(Language::En, "app-stat-vars", Some(&args)).contains("3 items"));
    }
}
