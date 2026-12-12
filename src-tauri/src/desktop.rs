use crate::store::Result;
use std::path::Path;
use tauri::{AppHandle, Emitter, Manager};
use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{ToastNotification, ToastNotificationManager},
    Win32::{
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems},
    },
    core::{HSTRING, PCWSTR},
};

struct Apartment;
impl Apartment {
    fn enter() -> windows::core::Result<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

pub fn reveal(path: &Path) -> Result<()> {
    let _apartment = Apartment::enter()?;
    let wide = HSTRING::from(path.as_os_str());
    unsafe {
        let item = ILCreateFromPathW(PCWSTR(wide.as_ptr()));
        if item.is_null() {
            return Err("Ce fichier a été déplacé ou supprimé.".into());
        }
        let selected = SHOpenFolderAndSelectItems(item, None, 0);
        ILFree(Some(item));
        selected?;
    }
    Ok(())
}

pub fn notify(app: AppHandle, id: String, title: &str, body: &str) -> Result<()> {
    let Some(window) = app.get_webview_window("main") else {
        return Ok(());
    };
    if window.is_focused()? && !window.is_minimized()? {
        return Ok(());
    }
    let _apartment = Apartment::enter()?;
    let document = XmlDocument::new()?;
    document.LoadXml(&HSTRING::from(
        "<toast><visual><binding template='ToastGeneric'><text/><text/></binding></visual></toast>",
    ))?;
    let nodes = document.GetElementsByTagName(&HSTRING::from("text"))?;
    for (index, value) in [title, body].iter().enumerate() {
        let node = document.CreateTextNode(&HSTRING::from(*value))?;
        nodes.Item(index as u32)?.AppendChild(&node)?;
    }
    let toast = ToastNotification::CreateToastNotification(&document)?;
    let activate = TypedEventHandler::new(move |_, _| {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        let _ = window.emit("notification-result", &id);
        Ok(())
    });
    toast.Activated(&activate)?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(
        app.config().identifier.as_str(),
    ))?;
    notifier.Show(&toast)?;
    Ok(())
}
