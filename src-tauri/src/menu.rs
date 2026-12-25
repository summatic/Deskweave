use tauri::menu::{Menu, MenuItemKind, PredefinedMenuItem};
use tauri::{AppHandle, Wry};

/// Tauri's own menu without "Close Window". Its ⌘W would take the whole window away, with no way
/// back until the app starts again, where the user means the tab. The page closes tabs with that key.
/// The red button still closes the window.
pub fn without_close(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::default(app)?;
    let close = PredefinedMenuItem::close_window(app, None)?.text()?;
    for entry in menu.items()? {
        let MenuItemKind::Submenu(submenu) = entry else {
            continue;
        };
        for item in submenu.items()? {
            if let MenuItemKind::Predefined(item) = item {
                if item.text()? == close {
                    submenu.remove(&item)?;
                }
            }
        }
        // It held nothing else.
        if submenu.text()? == "File" && submenu.items()?.is_empty() {
            menu.remove(&submenu)?;
        }
    }
    Ok(menu)
}
