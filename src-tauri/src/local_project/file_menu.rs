use serde::{Deserialize, Serialize};
use tauri::{
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
    AppHandle, Builder, Emitter, EventTarget, Manager, State, WebviewWindow, Wry,
};

use super::{history_enabled, MAIN_WINDOW};

const EVENT: &str = "local-project-file-action";
const SETTINGS_EVENT: &str = "workspace-settings-requested";
const FLAG: &str =
    "Object.defineProperty(window, '__writersIdeNativeProjectFileMenu', { value: true });";
const NEW: &str = "local-project-file-new";
const OPEN: &str = "local-project-file-open";
const SAVE: &str = "local-project-file-save";
const CLOSE: &str = "local-project-file-close";
const SETTINGS: &str = "workspace-settings";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    New,
    Open,
    Save,
    Close,
    Settings,
}

fn action_for_id(id: &str) -> Option<Action> {
    match id {
        NEW => Some(Action::New),
        OPEN => Some(Action::Open),
        SAVE => Some(Action::Save),
        CLOSE => Some(Action::Close),
        SETTINGS => Some(Action::Settings),
        _ => None,
    }
}

pub(super) struct Items {
    new: MenuItem<Wry>,
    open: MenuItem<Wry>,
    save: MenuItem<Wry>,
    close: MenuItem<Wry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Availability {
    pick: bool,
    save: bool,
    close: bool,
}

fn file_submenu(menu: &Menu<Wry>) -> tauri::Result<Submenu<Wry>> {
    for item in menu.items()? {
        if let Some(submenu) = item.as_submenu() {
            if submenu.text()? == "File" {
                return Ok(submenu.clone());
            }
        }
    }
    Err(std::io::Error::other("Tauri's macOS menu is missing the File submenu.").into())
}

fn build_menu(app: &AppHandle<Wry>) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::default(app)?;
    let file = file_submenu(&menu)?;
    let app_menu = menu
        .items()?
        .first()
        .and_then(|item| item.as_submenu())
        .cloned()
        .ok_or_else(|| std::io::Error::other("Tauri's macOS app menu is missing."))?;
    let settings = MenuItem::with_id(app, SETTINGS, "Settings…", true, Some("CmdOrCtrl+,"))?;
    app_menu.insert(&settings, 1)?;
    let write_label = if history_enabled() {
        "Update Project Files"
    } else {
        "Save Project"
    };
    let items = Items {
        new: MenuItem::with_id(app, NEW, "New Project…", false, Some("CmdOrCtrl+N"))?,
        open: MenuItem::with_id(app, OPEN, "Open Project…", false, Some("CmdOrCtrl+O"))?,
        save: MenuItem::with_id(app, SAVE, write_label, false, Some("CmdOrCtrl+S"))?,
        close: MenuItem::with_id(app, CLOSE, "Close Project", false, Some("CmdOrCtrl+K"))?,
    };
    let separator = PredefinedMenuItem::separator(app)?;
    file.prepend_items(&[
        &items.new,
        &items.open,
        &items.save,
        &items.close,
        &separator,
    ])?;
    app.manage(items);
    Ok(menu)
}

fn forward_menu_action(app: &AppHandle<Wry>, event: MenuEvent) {
    let Some(action) = action_for_id(event.id().as_ref()) else {
        return;
    };
    let route = if action == Action::Settings {
        SETTINGS_EVENT
    } else {
        EVENT
    };
    if let Err(error) = app.emit_to(EventTarget::webview_window(MAIN_WINDOW), route, action) {
        eprintln!("Could not deliver project File menu action: {error}");
    }
}

#[tauri::command]
pub(super) fn local_project_file_menu_state(
    window: WebviewWindow,
    items: State<'_, Items>,
    availability: Availability,
) -> Result<(), String> {
    if window.label() != MAIN_WINDOW {
        return Err("Only the main window can update the project File menu.".into());
    }
    let Availability { pick, save, close } = availability;
    items
        .new
        .set_enabled(pick)
        .map_err(|error| error.to_string())?;
    items
        .open
        .set_enabled(pick)
        .map_err(|error| error.to_string())?;
    items
        .save
        .set_enabled(save)
        .map_err(|error| error.to_string())?;
    items
        .close
        .set_enabled(close)
        .map_err(|error| error.to_string())
}

pub(super) fn install(builder: Builder<Wry>) -> Builder<Wry> {
    builder
        .menu(build_menu)
        .on_menu_event(forward_menu_action)
        .append_invoke_initialization_script(FLAG)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_menu_only_forwards_project_ids_with_the_expected_payload() {
        for (id, expected) in [
            (NEW, "new"),
            (OPEN, "open"),
            (SAVE, "save"),
            (CLOSE, "close"),
            (SETTINGS, "settings"),
        ] {
            let action = action_for_id(id).unwrap();
            assert_eq!(serde_json::to_value(action).unwrap(), expected);
        }
        assert_eq!(action_for_id("close_window"), None);
        assert_eq!(action_for_id("quit"), None);
        assert_eq!(action_for_id("save"), None);
    }
}
