use crate::store::Result;

#[cfg(windows)]
pub fn read_text() -> Result<String> {
    use windows_sys::Win32::System::{
        DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard},
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
    };
    const CF_UNICODETEXT: u32 = 13;
    struct Opened;
    impl Drop for Opened {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }
    // The clipboard owns the HGLOBAL. Hold the clipboard open until the copy
    // is complete and never free or modify the handle supplied by the owner.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err("Le presse-papiers est occupé. Réessayez ou utilisez Ctrl + V.".into());
        }
        let _opened = Opened;
        let handle = GetClipboardData(CF_UNICODETEXT);
        if handle.is_null() {
            return Ok(String::new());
        }
        let size = GlobalSize(handle);
        if size > 4 * 1024 * 1024 {
            return Err(
                "Le texte à coller est trop long. Sélectionnez uniquement les liens.".into(),
            );
        }
        let data = GlobalLock(handle).cast::<u16>();
        if data.is_null() {
            return Err("Le texte du presse-papiers est indisponible.".into());
        }
        let units = std::slice::from_raw_parts(data, size / 2);
        let end = units.iter().position(|&n| n == 0).unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..end]);
        GlobalUnlock(handle);
        Ok(text)
    }
}

#[cfg(not(windows))]
pub fn read_text() -> Result<String> {
    Err("Utilisez le raccourci de collage du système.".into())
}
