//! The font the widget and the flyout are written in: which one is in use, and which ones are installed.
use windows::core::{w, BOOL, HSTRING};
use windows::Win32::Graphics::DirectWrite::*;

/// What the Font setting's default is called on screen.
pub const DEFAULT_LABEL: &str = "Segoe UI Variable (default)";

/// The family for body text. An empty setting means the Windows 11 system font.
pub fn text_family(setting: &str) -> HSTRING {
    HSTRING::from(if setting.is_empty() { "Segoe UI Variable Text" } else { setting })
}

/// The family for headings (the system font has a cut of its own for large sizes).
pub fn title_family(setting: &str) -> HSTRING {
    HSTRING::from(if setting.is_empty() { "Segoe UI Variable Display" } else { setting })
}

fn collection(dw: &IDWriteFactory) -> Option<IDWriteFontCollection> {
    let mut c = None;
    unsafe { dw.GetSystemFontCollection(&mut c, false).ok()? };
    c
}

fn regular(family: &IDWriteFontFamily) -> Option<IDWriteFont> {
    unsafe { family.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL).ok() }
}

fn family_name(family: &IDWriteFontFamily) -> Option<String> {
    unsafe {
        let names = family.GetFamilyNames().ok()?;
        let (mut index, mut exists) = (0u32, BOOL::default());
        if names.FindLocaleName(w!("en-us"), &mut index, &mut exists).is_err() || !exists.as_bool() {
            index = 0;
        }
        let len = names.GetStringLength(index).ok()? as usize;
        let mut buf = vec![0u16; len + 1];
        names.GetString(index, &mut buf).ok()?;
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

/// Every installed family that can write the interface, sorted by name. Symbol and icon fonts, and fonts without Latin
/// letters and digits, are left out: choosing one would leave the settings unreadable.
pub fn installed(dw: &IDWriteFactory) -> Vec<String> {
    let Some(all) = collection(dw) else { return Vec::new() };
    let mut names: Vec<String> = (0..unsafe { all.GetFontFamilyCount() })
        .filter_map(|i| {
            let family = unsafe { all.GetFontFamily(i).ok()? };
            let font = regular(&family)?;
            let has = |c: char| unsafe { font.HasCharacter(c as u32).is_ok_and(|b| b.as_bool()) };
            let readable = !unsafe { font.IsSymbolFont() }.as_bool() && ['A', 'a', 'z', '0', '9', '%'].into_iter().all(has);
            readable.then(|| family_name(&family)).flatten()
        })
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

/// Height of a capital letter as a fraction of the font size, for centering capitals and digits in a row.
pub fn cap_ratio(dw: &IDWriteFactory, setting: &str) -> f32 {
    const SYSTEM: f32 = 0.70;
    let found = || {
        let all = collection(dw)?;
        let (mut index, mut exists) = (0u32, BOOL::default());
        unsafe { all.FindFamilyName(&text_family(setting), &mut index, &mut exists).ok()? };
        if !exists.as_bool() {
            return None;
        }
        let font = regular(&unsafe { all.GetFontFamily(index).ok()? })?;
        let mut m = DWRITE_FONT_METRICS::default();
        unsafe { font.GetMetrics(&mut m) };
        (m.designUnitsPerEm > 0 && m.capHeight > 0).then(|| m.capHeight as f32 / m.designUnitsPerEm as f32)
    };
    found().unwrap_or(SYSTEM)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn factory() -> IDWriteFactory {
        unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap() }
    }

    #[test]
    fn lists_readable_fonts_only() {
        let names = installed(&factory());
        assert!(names.iter().any(|n| n == "Segoe UI"));
        assert!(!names.iter().any(|n| n == "Wingdings" || n == "Webdings" || n == "Segoe Fluent Icons" || n == "Segoe MDL2 Assets"));
    }

    #[test]
    fn a_missing_font_falls_back_to_the_system_fonts_capital_height() {
        assert_eq!(cap_ratio(&factory(), "No Such Font 123"), 0.70);
        assert!((0.55..0.85).contains(&cap_ratio(&factory(), "Arial")));
    }
}
