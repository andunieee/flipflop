//! Chinese, Japanese and Korean text on Android. Skia finds the phone's fonts by reading
//! /system/etc/fonts.xml, which newer Androids and some vendors' ones no longer describe faithfully,
//! and then Han characters come out as boxes or wrong glyphs. So ask Android itself (AFontMatcher,
//! API 29) which font it draws them with, and hand that one to the text layout as a fallback.

use std::ffi::{CStr, CString, c_char, c_void};

use freya::engine::prelude::{Data, FontMgr, TypefaceFontProvider, register_font_typeface};
use freya_winit::plugins::{FreyaPlugin, PluginEvent, PluginHandle};

/// The family name the system's font goes by, in `LaunchConfig::with_fallback_font`.
pub const CJK_FAMILY: &str = "flipflop-cjk";

pub struct CjkFontPlugin {
    /// The device's language, such as `zh-CN`, so that Han characters take its shapes.
    pub locale: Option<String>,
}

impl FreyaPlugin for CjkFontPlugin {
    fn plugin_id(&self) -> &'static str {
        "cjk-font"
    }

    fn on_event(&mut self, event: &mut PluginEvent, _handle: PluginHandle) {
        let PluginEvent::WindowCreated {
            font_collection, ..
        } = event
        else {
            return;
        };
        let Some((path, index)) = system_font_for('中', self.locale.as_deref()) else {
            return;
        };
        // Mapped, not read: the CJK fonts are some 20 MB.
        let Some(typeface) = Data::from_filename(&path)
            .and_then(|data| FontMgr::custom_empty()?.new_from_data(data, index))
        else {
            log::warn!("could not load the font {path}");
            return;
        };
        if typeface.unichar_to_glyph('中' as i32) == 0 {
            return;
        }
        log::info!("Han characters fall back to {path} #{index}");
        let mut provider = TypefaceFontProvider::new();
        register_font_typeface(&mut provider, CJK_FAMILY, typeface);
        // The collection is reference counted: this sets it on the one the windows lay text out with.
        let mut font_collection = font_collection.clone();
        font_collection.set_asset_font_manager(FontMgr::from(provider));
        font_collection.clear_caches();
    }
}

/// The file and the index in it of the font Android draws `c` with, by the NDK's font matcher.
fn system_font_for(c: char, locale: Option<&str>) -> Option<(String, u32)> {
    type Create = unsafe extern "C" fn() -> *mut c_void;
    type Destroy = unsafe extern "C" fn(*mut c_void);
    type SetLocales = unsafe extern "C" fn(*mut c_void, *const c_char);
    type Match = unsafe extern "C" fn(
        *const c_void,
        *const c_char,
        *const u16,
        u32,
        *mut u32,
    ) -> *mut c_void;
    type FilePath = unsafe extern "C" fn(*const c_void) -> *const c_char;
    type CollectionIndex = unsafe extern "C" fn(*const c_void) -> usize;
    type Close = unsafe extern "C" fn(*mut c_void);

    unsafe {
        let lib = libloading::Library::new("libandroid.so").ok()?;
        // Missing before Android 10, where Skia's reading of fonts.xml is the system's own anyway.
        let create = lib.get::<Create>(b"AFontMatcher_create\0").ok()?;
        let destroy = lib.get::<Destroy>(b"AFontMatcher_destroy\0").ok()?;
        let set_locales = lib.get::<SetLocales>(b"AFontMatcher_setLocales\0").ok()?;
        let matches = lib.get::<Match>(b"AFontMatcher_match\0").ok()?;
        let file_path = lib.get::<FilePath>(b"AFont_getFontFilePath\0").ok()?;
        let collection_index = lib
            .get::<CollectionIndex>(b"AFont_getCollectionIndex\0")
            .ok()?;
        let close = lib.get::<Close>(b"AFont_close\0").ok()?;

        let matcher = create();
        if let Some(locale) = locale.and_then(|l| CString::new(l).ok()) {
            set_locales(matcher, locale.as_ptr());
        }
        let mut text = [0u16; 2];
        let text = c.encode_utf16(&mut text);
        let mut run = 0;
        let font = matches(
            matcher,
            c"sans-serif".as_ptr(),
            text.as_ptr(),
            text.len() as u32,
            &mut run,
        );
        destroy(matcher);
        if font.is_null() {
            return None;
        }
        let path = CStr::from_ptr(file_path(font))
            .to_string_lossy()
            .into_owned();
        let index = collection_index(font) as u32;
        close(font);
        Some((path, index))
    }
}
