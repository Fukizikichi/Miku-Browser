use std::sync::Mutex;
use serde::{Serialize, Deserialize};
use tauri::{AppHandle, Emitter, Manager, State, WebviewBuilder, WebviewUrl, Listener, WebviewWindowBuilder};
use tauri::window::WindowBuilder;
use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2Controller2, COREWEBVIEW2_COLOR};
use windows_core::Interface;

const CONTENT_SCRIPT: &str = include_str!("chrome_init.js");
const MAX_TABS: usize = 20;

mod miku_shield;
use miku_shield::MikuShield;

mod miku_addons;
use miku_addons::{MikuAddonEngine, get_extensions_dir, copy_dir_all};

mod miku_storage;
use miku_storage::{BookmarkEntry, HistoryEntry, MikuStorage, SessionData, SessionTab};

static MIKU_SHIELD: std::sync::LazyLock<MikuShield> = std::sync::LazyLock::new(MikuShield::new);
static MIKU_ADDONS: std::sync::LazyLock<MikuAddonEngine> = std::sync::LazyLock::new(MikuAddonEngine::new);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub folder_name: String,
    pub path: String,
    pub enabled: bool,
}

fn get_disabled_extensions() -> std::collections::HashSet<String> {
    MIKU_ADDONS.get_disabled_ids()
}

pub fn get_extensions_list() -> Vec<ExtensionInfo> {
    let mut list = Vec::new();
    let webext_dir = get_extensions_dir().join("webextensions");
    if !webext_dir.exists() {
        let _ = std::fs::create_dir_all(&webext_dir);
        return list;
    }

    let disabled_set = get_disabled_extensions();

    if let Ok(entries) = std::fs::read_dir(&webext_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let manifest_path = path.join("manifest.json");
                if manifest_path.exists() {
                    let folder_name = entry.file_name().to_string_lossy().to_string();
                    if let Ok(content) = std::fs::read_to_string(&manifest_path) {
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                            let name = json.get("name").and_then(|v| v.as_str()).unwrap_or(&folder_name).to_string();
                            let version = json.get("version").and_then(|v| v.as_str()).unwrap_or("1.0.0").to_string();
                            let description = json.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string();
                            let enabled = !disabled_set.contains(&folder_name) && !disabled_set.contains(&format!("webext_{}", folder_name));

                            list.push(ExtensionInfo {
                                id: format!("webext_{}", folder_name),
                                name,
                                version,
                                description,
                                folder_name,
                                path: path.to_string_lossy().to_string(),
                                enabled,
                            });
                        }
                    }
                }
            }
        }
    }
    list
}

pub fn load_all_extensions_into_webview(core_wv: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_13, ICoreWebView2Profile7, ICoreWebView2Settings3,
    };
    use webview2_com::ProfileAddBrowserExtensionCompletedHandler;
    use windows_core::Interface;
    use windows_core::HSTRING;

    // Disable WebView2 default browser accelerators (such as Ctrl+P print overlay)
    if let Ok(settings) = unsafe { core_wv.Settings() } {
        if let Ok(s3) = settings.cast::<ICoreWebView2Settings3>() {
            let _ = unsafe { s3.SetAreBrowserAcceleratorKeysEnabled(false) };
        }
    }

    let exts = get_extensions_list();
    if exts.is_empty() {
        return;
    }

    if let Ok(wv13) = core_wv.cast::<ICoreWebView2_13>() {
        if let Ok(profile) = unsafe { wv13.Profile() } {
            if let Ok(profile7) = profile.cast::<ICoreWebView2Profile7>() {
                for ext in exts {
                    if !ext.enabled {
                        continue;
                    }
                    let path_hstring = HSTRING::from(ext.path.as_str());
                    let name_clone = ext.name.clone();
                    let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |hr, _ext| {
                        println!("[Extension Loader] Extension '{}' loaded natively! status={:?}", name_clone, hr);
                        Ok(())
                    }));
                    let _ = unsafe { profile7.AddBrowserExtension(&path_hstring, &handler) };
                }
            }
        }
    }
}

fn is_ad_url(url: &str) -> bool {
    MIKU_SHIELD.is_blocked(url)
}

#[derive(Clone, Serialize)]
struct TabData {
    id: String,
    slot: usize,
    url: String,
    title: String,
    is_active: bool,
}

struct TabState {
    tabs: Vec<TabData>,
    next_id: usize,
    free_slots: Vec<usize>,
}

impl TabState {
    fn new() -> Self {
        TabState {
            tabs: vec![TabData {
                id: "tab-0".into(),
                slot: 0,
                url: "miku://newtab".into(),
                title: "Yeni Sekme".into(),
                is_active: true,
            }],
            next_id: 1,
            free_slots: (1..MAX_TABS).collect(),
        }
    }
}

// --- Window Controls ---
#[tauri::command]
fn minimize_window(window: tauri::Window) {
    let _ = window.minimize();
}

#[tauri::command]
fn maximize_window(window: tauri::Window) {
    if let Ok(is_maximized) = window.is_maximized() {
        if is_maximized { let _ = window.unmaximize(); }
        else { let _ = window.maximize(); }
    }
}

#[tauri::command]
fn close_window(app_handle: AppHandle) {
    app_handle.cleanup_before_exit();
    std::process::exit(0);
}

// --- Helpers ---
fn slot_label(slot: usize) -> String {
    format!("content-{}", slot)
}

fn get_active_slot(state: &TabState) -> Option<usize> {
    state.tabs.iter().find(|t| t.is_active).map(|t| t.slot)
}

// --- Tab Management ---

#[tauri::command]
fn get_tabs(state: State<'_, Mutex<TabState>>) -> Vec<TabData> {
    let st = state.lock().unwrap();
    st.tabs.clone()
}

static APP_BASE_URL: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

#[tauri::command]
fn ui_ready(app_handle: AppHandle, state: State<'_, Mutex<TabState>>, origin: Option<String>) {
    if let Some(org) = origin {
        if !org.is_empty() && org != "null" {
            *APP_BASE_URL.write().unwrap() = Some(org);
        }
    }
    let st = state.lock().unwrap();
    let tabs = st.tabs.clone();
    drop(st);
    let _ = app_handle.emit("tabs-updated", tabs.clone());
    let _ = app_handle.emit_to("ui", "tabs-updated", tabs);
}

fn navigate_webview_to_url(webview: &tauri::Webview, url: &str) {
    if url == "miku://extensions" || url == "miku:extensions" || url == "about:extensions" || url == "chrome://extensions" || url.ends_with("extensions.html") {
        let full_url = if let Some(base) = APP_BASE_URL.read().unwrap().as_ref() {
            format!("{}/extensions.html", base.trim_end_matches('/'))
        } else {
            "tauri://localhost/extensions.html".to_string()
        };
        if let Ok(parsed) = tauri::Url::parse(&full_url) {
            let _ = webview.navigate(parsed);
        }
    } else if url == "miku://newtab" || url == "about:blank" || url == "about:newtab" || url.ends_with("index.html") {
        let full_url = if let Some(base) = APP_BASE_URL.read().unwrap().as_ref() {
            format!("{}/index.html", base.trim_end_matches('/'))
        } else {
            "tauri://localhost/index.html".to_string()
        };
        if let Ok(parsed) = tauri::Url::parse(&full_url) {
            let _ = webview.navigate(parsed);
        }
    } else {
        let clean_url = if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("tauri://") || url.starts_with("about:") {
            url.to_string()
        } else {
            format!("https://{}", url)
        };
        if let Ok(parsed) = tauri::Url::parse(&clean_url) {
            let _ = webview.navigate(parsed);
        }
    }
}

fn sync_webview_bounds(app_handle: &AppHandle, webview: &tauri::Webview) {
    if let Some(main_win) = app_handle.get_window("main") {
        if let Ok(sz) = main_win.inner_size() {
            let scale = main_win.scale_factor().unwrap_or(1.0);
            let logical_sz = sz.to_logical::<f64>(scale);
            let ui_h = 82.0;
            let w = logical_sz.width;
            let h = if logical_sz.height > ui_h { logical_sz.height - ui_h } else { 0.0 };
            let _ = webview.set_bounds(tauri::Rect {
                position: tauri::Position::Logical(tauri::LogicalPosition::new(0.0, ui_h)),
                size: tauri::Size::Logical(tauri::LogicalSize::new(w, h)),
            });
        }
    }
}

fn create_slot_webview(app: &AppHandle, main_window: &tauri::Window, slot: usize, initial_page: &str) -> Result<tauri::Webview, tauri::Error> {
    let label = slot_label(slot);
    let app_nav = app.clone();
    let label_nav = label.clone();

    let (pos, size) = if let Ok(sz) = main_window.inner_size() {
        let scale = main_window.scale_factor().unwrap_or(1.0);
        let logical_sz = sz.to_logical::<f64>(scale);
        let ui_h = 82.0;
        let w = logical_sz.width;
        let h = if logical_sz.height > ui_h { logical_sz.height - ui_h } else { 0.0 };
        (
            tauri::Position::Logical(tauri::LogicalPosition::new(0.0, ui_h)),
            tauri::Size::Logical(tauri::LogicalSize::new(w, h)),
        )
    } else {
        (
            tauri::Position::Logical(tauri::LogicalPosition::new(0.0, 82.0)),
            tauri::Size::Logical(tauri::LogicalSize::new(1200.0, 718.0)),
        )
    };

    let wv = main_window.add_child(
        WebviewBuilder::new(&label, WebviewUrl::App(initial_page.into()))
            .initialization_script(CONTENT_SCRIPT)
            .on_navigation(move |url| {
                let url_str = url.to_string();
                // Block ad domains
                if is_ad_url(&url_str) {
                    return false;
                }
                // Update URL in state and notify UI from Rust
                let app2 = app_nav.clone();
                let lbl = label_nav.clone();
                let u = url_str.clone();
                let slot_idx = slot;
                let app_addon = app2.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(state) = app2.try_state::<Mutex<TabState>>() {
                        let mut st = state.lock().unwrap();
                        for tab in st.tabs.iter_mut() {
                            if slot_label(tab.slot) == lbl {
                                tab.url = u.clone();
                                break;
                            }
                        }
                        let tabs = st.tabs.clone();
                        drop(st);
                        let _ = app2.emit("tabs-updated", tabs);
                    }

                    // Dynamically inject active Miku Addons & UserScripts
                    let bundle = MIKU_ADDONS.build_injection_bundle_for_url(&u);
                    if !bundle.is_empty() {
                        if let Some(w) = app_addon.get_webview(&slot_label(slot_idx)) {
                            let _ = w.eval(&bundle);
                        }
                    }
                });
                true
            }),
        pos,
        size,
    )?;

    let _ = wv.set_bounds(tauri::Rect { position: pos, size });

    // Load extensions natively into this webview & attach shortcut message handler & set dark background
    let app_msg = app.clone();
    let _ = wv.with_webview(move |wv2| {
        let controller = wv2.controller();
        if let Ok(c2) = controller.cast::<ICoreWebView2Controller2>() {
            let dark_color = COREWEBVIEW2_COLOR { A: 255, R: 18, G: 20, B: 23 };
            let _ = unsafe { c2.SetDefaultBackgroundColor(dark_color) };
        }
        if let Ok(core_wv) = unsafe { controller.CoreWebView2() } {
            load_all_extensions_into_webview(&core_wv);
            attach_webview_message_handler(&app_msg, &core_wv);
        }
    });

    Ok(wv)
}

#[tauri::command]
fn new_tab(app_handle: AppHandle, state: State<'_, Mutex<TabState>>) {
    let mut st = state.lock().unwrap();

    if st.free_slots.is_empty() {
        return; // Max tabs reached
    }
    let slot = st.free_slots.remove(0);

    let new_id = format!("tab-{}", st.next_id);
    st.next_id += 1;

    let slots_to_hide: Vec<usize> = st.tabs.iter_mut().filter_map(|t| {
        if t.is_active { t.is_active = false; Some(t.slot) }
        else { None }
    }).collect();

    st.tabs.push(TabData {
        id: new_id.clone(),
        slot,
        url: "miku://newtab".into(),
        title: "Yeni Sekme".into(),
        is_active: true,
    });

    let tabs_clone = st.tabs.clone();
    // Save session before releasing the lock
    let session_tabs: Vec<SessionTab> = st.tabs.iter().map(|t| SessionTab {
        url: t.url.clone(),
        title: t.title.clone(),
    }).collect();
    let active_idx = st.tabs.iter().position(|t| t.is_active).unwrap_or(0);
    drop(st);

    // Persist session to disk
    if let Some(storage) = app_handle.try_state::<Mutex<MikuStorage>>() {
        let mut storage = storage.lock().unwrap();
        storage.save_session(&session_tabs, active_idx);
    }

    for s in slots_to_hide {
        if let Some(w) = app_handle.get_webview(&slot_label(s)) {
            let _ = w.hide();
        }
    }

    if let Some(w) = app_handle.get_webview(&slot_label(slot)) {
        sync_webview_bounds(&app_handle, &w);
        let cur_url = w.url().map(|u| u.to_string()).unwrap_or_default();
        if !cur_url.contains("index.html") && cur_url != "miku://newtab" {
            navigate_webview_to_url(&w, "index.html");
        }
        let _ = w.show();
        let _ = w.set_focus();
    } else if let Some(main_win) = app_handle.get_window("main") {
        if let Ok(w) = create_slot_webview(&app_handle, &main_win, slot, "index.html") {
            sync_webview_bounds(&app_handle, &w);
            let _ = w.show();
            let _ = w.set_focus();
        }
    }

    let _ = app_handle.emit("tabs-updated", tabs_clone.clone());
    let _ = app_handle.emit_to("ui", "tabs-updated", tabs_clone);
}

#[tauri::command]
fn switch_tab(id: String, app_handle: AppHandle, state: State<'_, Mutex<TabState>>) {
    let mut st = state.lock().unwrap();

    let mut slots_to_hide = Vec::new();
    let mut slot_to_show = None;

    for tab in st.tabs.iter_mut() {
        if tab.id == id {
            if !tab.is_active {
                tab.is_active = true;
                slot_to_show = Some(tab.slot);
            }
        } else if tab.is_active {
            tab.is_active = false;
            slots_to_hide.push(tab.slot);
        }
    }

    let tabs_clone = st.tabs.clone();
    // Save session before releasing the lock
    let session_tabs: Vec<SessionTab> = st.tabs.iter().map(|t| SessionTab {
        url: t.url.clone(),
        title: t.title.clone(),
    }).collect();
    let active_idx = st.tabs.iter().position(|t| t.is_active).unwrap_or(0);
    drop(st);

    // Persist session to disk
    if let Some(storage) = app_handle.try_state::<Mutex<MikuStorage>>() {
        let mut storage = storage.lock().unwrap();
        storage.save_session(&session_tabs, active_idx);
    }

    for s in slots_to_hide {
        if let Some(w) = app_handle.get_webview(&slot_label(s)) {
            let _ = w.hide();
        }
    }
    if let Some(s) = slot_to_show {
        if let Some(w) = app_handle.get_webview(&slot_label(s)) {
            sync_webview_bounds(&app_handle, &w);
            let _ = w.show();
            let _ = w.set_focus();
        }
    }

    let _ = app_handle.emit("tabs-updated", tabs_clone.clone());
    let _ = app_handle.emit_to("ui", "tabs-updated", tabs_clone);
}

#[tauri::command]
fn close_tab(id: String, app_handle: AppHandle, state: State<'_, Mutex<TabState>>) {
    let mut st = state.lock().unwrap();

    // If closing the last tab, open a fresh new tab instead of exiting the app
    if st.tabs.len() <= 1 {
        drop(st);
        if let Some(storage) = app_handle.try_state::<Mutex<MikuStorage>>() {
            new_tab(app_handle, state, storage);
        }
        return;
    }

    let pos = match st.tabs.iter().position(|t| t.id == id) {
        Some(p) => p,
        None => return,
    };

    let closed_tab = st.tabs.remove(pos);
    let was_active = closed_tab.is_active;
    let freed_slot = closed_tab.slot;
    st.free_slots.push(freed_slot);

    let mut slot_to_show = None;
    if was_active {
        let new_idx = if pos > 0 { pos - 1 } else { 0 };
        if let Some(t) = st.tabs.get_mut(new_idx) {
            t.is_active = true;
            slot_to_show = Some(t.slot);
        }
    }

    let tabs_clone = st.tabs.clone();
    // Save session before releasing the lock
    let session_tabs: Vec<SessionTab> = st.tabs.iter().map(|t| SessionTab {
        url: t.url.clone(),
        title: t.title.clone(),
    }).collect();
    let active_idx = st.tabs.iter().position(|t| t.is_active).unwrap_or(0);
    drop(st);

    // Persist session to disk
    if let Some(storage) = app_handle.try_state::<Mutex<MikuStorage>>() {
        let mut storage = storage.lock().unwrap();
        storage.save_session(&session_tabs, active_idx);
    }

    if let Some(w) = app_handle.get_webview(&slot_label(freed_slot)) {
        let _ = w.hide();
        navigate_webview_to_url(&w, "index.html");
    }

    if let Some(s) = slot_to_show {
        if let Some(w) = app_handle.get_webview(&slot_label(s)) {
            sync_webview_bounds(&app_handle, &w);
            let _ = w.show();
            let _ = w.set_focus();
        }
    }

    let _ = app_handle.emit("tabs-updated", tabs_clone.clone());
    let _ = app_handle.emit_to("ui", "tabs-updated", tabs_clone);
}

#[tauri::command]
fn open_extensions_tab(app_handle: AppHandle, state: State<'_, Mutex<TabState>>) {
    let mut st = state.lock().unwrap();

    let existing_id = st.tabs.iter().find(|t| t.url.contains("extensions.html") || t.url == "miku://extensions").map(|t| t.id.clone());
    if let Some(tid) = existing_id {
        drop(st);
        switch_tab(tid, app_handle, state);
        return;
    }

    let is_active_newtab = st.tabs.iter().find(|t| t.is_active).map(|t| (t.slot, t.url.contains("index.html") || t.url == "miku://newtab"));
    if let Some((slot, true)) = is_active_newtab {
        for tab in st.tabs.iter_mut() {
            if tab.slot == slot {
                tab.url = "miku://extensions".into();
                tab.title = "🧩 Eklentiler".into();
                break;
            }
        }
        let tabs_clone = st.tabs.clone();
        drop(st);
        let _ = app_handle.emit("tabs-updated", tabs_clone.clone());
        let _ = app_handle.emit_to("ui", "tabs-updated", tabs_clone);

        if let Some(w) = app_handle.get_webview(&slot_label(slot)) {
            navigate_webview_to_url(&w, "extensions.html");
        }
        return;
    }

    let slot = match st.free_slots.pop() {
        Some(s) => s,
        None => {
            if st.tabs.len() >= MAX_TABS {
                return;
            }
            st.tabs.len()
        }
    };

    let id = format!("tab-{}", st.next_id);
    st.next_id += 1;

    let mut slots_to_hide = Vec::new();
    for tab in st.tabs.iter_mut() {
        if tab.is_active {
            tab.is_active = false;
            slots_to_hide.push(tab.slot);
        }
    }

    st.tabs.push(TabData {
        id: id.clone(),
        slot,
        url: "miku://extensions".into(),
        title: "🧩 Eklentiler".into(),
        is_active: true,
    });

    let tabs_clone = st.tabs.clone();
    drop(st);

    for s in slots_to_hide {
        if let Some(w) = app_handle.get_webview(&slot_label(s)) {
            let _ = w.hide();
        }
    }

    let wv = if let Some(w) = app_handle.get_webview(&slot_label(slot)) {
        navigate_webview_to_url(&w, "extensions.html");
        Some(w)
    } else if let Some(main_win) = app_handle.get_window("main") {
        create_slot_webview(&app_handle, &main_win, slot, "extensions.html").ok()
    } else {
        None
    };

    if let Some(w) = wv {
        let _ = w.show();
        let _ = w.set_focus();
    }

    let _ = app_handle.emit("tabs-updated", tabs_clone.clone());
    let _ = app_handle.emit_to("ui", "tabs-updated", tabs_clone);
}

// --- Navigation ---

#[tauri::command]
fn navigate(app_handle: AppHandle, state: State<'_, Mutex<TabState>>, storage: State<'_, Mutex<MikuStorage>>, url: String) {
    let mut st = state.lock().unwrap();
    if let Some(slot) = get_active_slot(&st) {
        let is_home = url == "miku://newtab" || url == "about:blank" || url == "about:newtab" || url.ends_with("index.html");
        let is_ext = url == "miku://extensions" || url == "miku:extensions" || url == "about:extensions" || url == "chrome://extensions" || url.ends_with("extensions.html");

        let recordable = !is_home && !is_ext;
        let visit_title: Option<String> = None;

        for tab in st.tabs.iter_mut() {
            if tab.slot == slot {
                if is_home {
                    tab.url = "miku://newtab".into();
                    tab.title = "Yeni Sekme".into();
                } else if is_ext {
                    tab.url = "miku://extensions".into();
                    tab.title = "🧩 Eklentiler".into();
                } else {
                    tab.url = url.clone();
                }
                break;
            }
        }
        let tabs = st.tabs.clone();
        drop(st);

        // Record the visit in persistent history
        if recordable {
            if let Some(storage) = app_handle.try_state::<Mutex<MikuStorage>>() {
                let mut storage = storage.lock().unwrap();
                storage.record_visit(&url, &url);
            }
        }

        let _ = app_handle.emit("tabs-updated", tabs.clone());
        let _ = app_handle.emit_to("ui", "tabs-updated", tabs);

        if let Some(w) = app_handle.get_webview(&slot_label(slot)) {
            navigate_webview_to_url(&w, &url);
        }
    }
}

#[tauri::command]
fn go_back(app_handle: AppHandle, state: State<'_, Mutex<TabState>>) {
    let st = state.lock().unwrap();
    if let Some(slot) = get_active_slot(&st) {
        drop(st);
        if let Some(w) = app_handle.get_webview(&slot_label(slot)) {
            let _ = w.eval("history.back();");
        }
    }
}

#[tauri::command]
fn go_forward(app_handle: AppHandle, state: State<'_, Mutex<TabState>>) {
    let st = state.lock().unwrap();
    if let Some(slot) = get_active_slot(&st) {
        drop(st);
        if let Some(w) = app_handle.get_webview(&slot_label(slot)) {
            let _ = w.eval("history.forward();");
        }
    }
}

#[tauri::command]
fn reload_page(app_handle: AppHandle, state: State<'_, Mutex<TabState>>) {
    let st = state.lock().unwrap();
    if let Some(slot) = get_active_slot(&st) {
        drop(st);
        if let Some(w) = app_handle.get_webview(&slot_label(slot)) {
            let _ = w.eval("location.reload();");
        }
    }
}

#[tauri::command]
fn emit_url_changed(webview: tauri::Webview, app_handle: AppHandle, state: State<'_, Mutex<TabState>>, url: String) {
    let id = webview.label().to_string();
    let mut st = state.lock().unwrap();
    let mut updated = false;
    for tab in st.tabs.iter_mut() {
        if slot_label(tab.slot) == id {
            tab.url = url.clone();
            updated = true;
            break;
        }
    }
    if !updated {
        for tab in st.tabs.iter_mut() {
            if tab.is_active {
                tab.url = url.clone();
                break;
            }
        }
    }
    let tabs = st.tabs.clone();
    drop(st);
    let _ = app_handle.emit("tabs-updated", tabs.clone());
    let _ = app_handle.emit_to("ui", "tabs-updated", tabs);
}

#[tauri::command]
fn updateactivetab(app_handle: AppHandle, state: State<'_, Mutex<TabState>>, storage: State<'_, Mutex<MikuStorage>>, url: Option<String>, title: Option<String>) {
    let mut st = state.lock().unwrap();
    let mut changed = false;
    let mut visit_url: Option<String> = None;
    let mut visit_title: Option<String> = None;
    for tab in st.tabs.iter_mut() {
        if tab.is_active {
            if let Some(u) = &url {
                if !u.is_empty() && tab.url != *u {
                    tab.url = u.clone();
                    changed = true;
                    visit_url = Some(u.clone());
                }
            }
            if let Some(t) = &title {
                if !t.is_empty() && t != "Yeni Sekme" && tab.title != *t {
                    tab.title = t.clone();
                    changed = true;
                    visit_title = Some(t.clone());
                }
            }
            break;
        }
    }
    drop(st);
    // Record the visit in persistent history
    if let Some(u) = visit_url {
        let t = visit_title.unwrap_or_default();
        if let Some(storage) = app_handle.try_state::<Mutex<MikuStorage>>() {
            let mut storage = storage.lock().unwrap();
            storage.record_visit(&u, &t);
        }
    }
    if changed {
        let tabs = st.tabs.clone();
        let _ = app_handle.emit("tabs-updated", tabs.clone());
        let _ = app_handle.emit_to("ui", "tabs-updated", tabs);
    }
}

#[tauri::command]
fn toggle_fullscreen(app_handle: AppHandle, state: State<'_, Mutex<TabState>>, fullscreen: bool) {
    if let Some(main_win) = app_handle.get_window("main") {
        let _ = main_win.set_fullscreen(fullscreen);
        
        let scale = main_win.scale_factor().unwrap_or(1.0);
        if let Ok(size) = main_win.inner_size() {
            let logical_sz = size.to_logical::<f64>(scale);
            let ui_h = 82.0;
            let w = logical_sz.width;

            // In fullscreen, hide top UI bar
            if let Some(ui_wv) = app_handle.get_webview("ui") {
                if fullscreen {
                    let _ = ui_wv.hide();
                } else {
                    let _ = ui_wv.show();
                    let _ = ui_wv.set_bounds(tauri::Rect {
                        position: tauri::Position::Logical(tauri::LogicalPosition::new(0.0, 0.0)),
                        size: tauri::Size::Logical(tauri::LogicalSize::new(w, ui_h)),
                    });
                }
            }

            let st = state.lock().unwrap();
            for tab in st.tabs.iter() {
                if tab.is_active {
                    if let Some(wv) = app_handle.get_webview(&slot_label(tab.slot)) {
                        if fullscreen {
                            let _ = wv.set_bounds(tauri::Rect {
                                position: tauri::Position::Logical(tauri::LogicalPosition::new(0.0, 0.0)),
                                size: tauri::Size::Logical(tauri::LogicalSize::new(w, logical_sz.height)),
                            });
                        } else {
                            let h = if logical_sz.height > ui_h { logical_sz.height - ui_h } else { 0.0 };
                            let _ = wv.set_bounds(tauri::Rect {
                                position: tauri::Position::Logical(tauri::LogicalPosition::new(0.0, ui_h)),
                                size: tauri::Size::Logical(tauri::LogicalSize::new(w, h)),
                            });
                        }
                    }
                    break;
                }
            }
        }
    }
}

// --- Global Shortcut & WebMessage IPC Dispatcher ---
fn do_new_tab(app_handle: &AppHandle) {
    if let Some(state) = app_handle.try_state::<Mutex<TabState>>() {
        if let Some(storage) = app_handle.try_state::<Mutex<MikuStorage>>() {
            new_tab(app_handle.clone(), state, storage);
        }
    }
}

fn do_close_active_tab(app_handle: &AppHandle) {
    if let Some(state) = app_handle.try_state::<Mutex<TabState>>() {
        let active_id = {
            let st = state.lock().unwrap();
            st.tabs.iter().find(|t| t.is_active).map(|t| t.id.clone())
        };
        if let Some(id) = active_id {
            close_tab(id, app_handle.clone(), state);
        }
    }
}

fn do_reload_page(app_handle: &AppHandle) {
    if let Some(state) = app_handle.try_state::<Mutex<TabState>>() {
        reload_page(app_handle.clone(), state);
    }
}

fn do_go_back(app_handle: &AppHandle) {
    if let Some(state) = app_handle.try_state::<Mutex<TabState>>() {
        go_back(app_handle.clone(), state);
    }
}

fn do_go_forward(app_handle: &AppHandle) {
    if let Some(state) = app_handle.try_state::<Mutex<TabState>>() {
        go_forward(app_handle.clone(), state);
    }
}

fn do_switch_tab_relative(app_handle: &AppHandle, direction: i32) {
    if let Some(state) = app_handle.try_state::<Mutex<TabState>>() {
        let next_id = {
            let st = state.lock().unwrap();
            if st.tabs.is_empty() {
                None
            } else {
                let cur_idx = st.tabs.iter().position(|t| t.is_active).unwrap_or(0);
                let count = st.tabs.len() as i32;
                let next_idx = (cur_idx as i32 + direction).rem_euclid(count) as usize;
                Some(st.tabs[next_idx].id.clone())
            }
        };
        if let Some(id) = next_id {
            switch_tab(id, app_handle.clone(), state);
        }
    }
}

fn do_focus_address_bar(app_handle: &AppHandle) {
    if let Some(ui_wv) = app_handle.get_webview("ui") {
        let _ = ui_wv.set_focus();
    }
    let _ = app_handle.emit_to("ui", "focus-address-bar", ());
    let _ = app_handle.emit("focus-address-bar", ());
}

fn do_update_active_tab(app_handle: &AppHandle, url: Option<String>, title: Option<String>) {
    if let Some(state) = app_handle.try_state::<Mutex<TabState>>() {
        if let Some(storage) = app_handle.try_state::<Mutex<MikuStorage>>() {
            updateactivetab(app_handle.clone(), state, storage, url, title);
        }
    }
}

fn handle_web_message(app: &AppHandle, raw: &str) {
    let parsed: serde_json::Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(_) => return,
    };

    let msg_type = parsed.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let cmd = parsed.get("cmd").or_else(|| parsed.get("command")).and_then(|v| v.as_str()).unwrap_or("");

    if msg_type == "miku-shortcut" || !cmd.is_empty() {
        match cmd {
            "new_tab" => {
                do_new_tab(app);
            }
            "close_tab" | "close_active_tab" => {
                do_close_active_tab(app);
            }
            "reload" | "reload_page" => {
                do_reload_page(app);
            }
            "go_back" => {
                do_go_back(app);
            }
            "go_forward" => {
                do_go_forward(app);
            }
            "focus_address_bar" => {
                do_focus_address_bar(app);
            }
            "next_tab" => {
                do_switch_tab_relative(app, 1);
            }
            "prev_tab" => {
                do_switch_tab_relative(app, -1);
            }
            "open_downloads" => {
                open_downloads_folder();
            }
            "toggle_fullscreen" => {
                let fs = parsed.get("fullscreen").and_then(|v| v.as_bool()).unwrap_or(false);
                if let Some(state) = app.try_state::<Mutex<TabState>>() {
                    toggle_fullscreen(app.clone(), state, fs);
                }
            }
            "updateactivetab" => {
                let u = parsed.get("url").and_then(|v| v.as_str()).map(|s| s.to_string());
                let t = parsed.get("title").and_then(|v| v.as_str()).map(|s| s.to_string());
                do_update_active_tab(app, u, t);
            }
            _ => {}
        }
    }
}

pub fn attach_webview_message_handler(app_handle: &AppHandle, core_wv: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2) {
    let app = app_handle.clone();
    let handler = webview2_com::WebMessageReceivedEventHandler::create(Box::new(move |_sender, args| {
        if let Some(args) = args {
            let mut msg = windows_core::PWSTR::null();
            if unsafe { args.TryGetWebMessageAsString(&mut msg) }.is_ok() && !msg.is_null() {
                if let Ok(s) = unsafe { msg.to_string() } {
                    handle_web_message(&app, &s);
                }
            }
        }
        Ok(())
    }));
    let mut token: i64 = 0;
    let _ = unsafe { core_wv.add_WebMessageReceived(&handler, &mut token) };
}

static LAST_MENU_BLUR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[tauri::command]
fn toggle_miku_menu(app_handle: AppHandle, x: Option<f64>, y: Option<f64>) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let last_blur = LAST_MENU_BLUR.load(std::sync::atomic::Ordering::SeqCst);
    if now.saturating_sub(last_blur) < 250 {
        return;
    }

    if let (Some(main_win), Some(menu_win)) = (app_handle.get_window("main"), app_handle.get_webview_window("menu_popup")) {
        if let Ok(is_visible) = menu_win.is_visible() {
            if is_visible {
                let _ = menu_win.hide();
                let _ = app_handle.emit_to("ui", "miku-menu-state", false);
                return;
            }
        }

        let main_pos = main_win.inner_position().or_else(|_| main_win.outer_position()).unwrap_or_default();
        let scale = main_win.scale_factor().unwrap_or(1.0);

        let (menu_x, menu_y) = if let (Some(px), Some(py)) = (x, y) {
            (main_pos.x as f64 + (px * scale), main_pos.y as f64 + (py * scale))
        } else {
            let main_size = main_win.inner_size().unwrap_or_default();
            let logical_w = main_size.to_logical::<f64>(scale).width;
            (
                main_pos.x as f64 + ((logical_w - 312.0).max(0.0) * scale),
                main_pos.y as f64 + (80.0 * scale),
            )
        };

        let _ = menu_win.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(
            menu_x as i32,
            menu_y as i32,
        )));
        let _ = menu_win.show();
        let _ = menu_win.set_focus();
        let _ = app_handle.emit_to("ui", "miku-menu-state", true);
    }
}

#[tauri::command]
fn hide_miku_menu(app_handle: AppHandle) {
    if let Some(menu_win) = app_handle.get_webview_window("menu_popup") {
        let _ = menu_win.hide();
        let _ = app_handle.emit_to("ui", "miku-menu-state", false);
    }
}

#[tauri::command]
fn open_downloads_folder() {
    let _ = std::process::Command::new("explorer").arg("shell:Downloads").spawn();
}

#[tauri::command]
fn set_zoom_level(app_handle: AppHandle, state: State<'_, Mutex<TabState>>, zoom: f64) {
    let st = state.lock().unwrap();
    if let Some(slot) = get_active_slot(&st) {
        drop(st);
        if let Some(w) = app_handle.get_webview(&slot_label(slot)) {
            let script = format!("document.body.style.zoom = '{}';", zoom);
            let _ = w.eval(&script);
        }
    }
}

#[tauri::command]
fn toggle_fullscreen_action(app_handle: AppHandle, state: State<'_, Mutex<TabState>>) {
    if let Some(main_win) = app_handle.get_window("main") {
        let is_fs = main_win.is_fullscreen().unwrap_or(false);
        toggle_fullscreen(app_handle, state, !is_fs);
    }
}

#[tauri::command]
fn print_active_page(app_handle: AppHandle, state: State<'_, Mutex<TabState>>) {
    let st = state.lock().unwrap();
    if let Some(slot) = get_active_slot(&st) {
        drop(st);
        if let Some(w) = app_handle.get_webview(&slot_label(slot)) {
            let _ = w.eval("window.print();");
        }
    }
}

#[tauri::command]
fn get_installed_extensions() -> Vec<ExtensionInfo> {
    get_extensions_list()
}

#[tauri::command]
fn open_extensions_folder() {
    let exts_dir = get_extensions_dir();
    let _ = std::process::Command::new("explorer").arg(exts_dir).spawn();
}

#[tauri::command]
async fn install_extension_dialog(app_handle: AppHandle) -> Result<Vec<ExtensionInfo>, String> {
    let script = r#"
        Add-Type -AssemblyName System.Windows.Forms
        $dialog = New-Object System.Windows.Forms.FolderBrowserDialog
        $dialog.Description = "Açılmış Chrome Eklentisi Klasörünü Seçin (manifest.json içeren klasör)"
        if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
            Write-Output $dialog.SelectedPath
        }
    "#;

    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", script])
        .output()
        .map_err(|e| e.to_string())?;

    let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path_str.is_empty() {
        return Ok(get_extensions_list());
    }

    let chosen_path = std::path::PathBuf::from(&path_str);
    if !chosen_path.join("manifest.json").exists() {
        return Err("Seçilen klasörde manifest.json bulunamadı!".to_string());
    }

    let folder_name = chosen_path.file_name().unwrap_or_default().to_string_lossy().to_string();
    let target_dir = get_extensions_dir().join("webextensions").join(&folder_name);
    
    if chosen_path != target_dir {
        let _ = copy_dir_all(&chosen_path, &target_dir);
    }

    let app_clone = app_handle.clone();
    for slot in 0..MAX_TABS {
        if let Some(wv) = app_clone.get_webview(&slot_label(slot)) {
            let _ = wv.with_webview(|wv2| {
                if let Ok(core_wv) = unsafe { wv2.controller().CoreWebView2() } {
                    load_all_extensions_into_webview(&core_wv);
                }
            });
        }
    }

    Ok(get_extensions_list())
}

#[tauri::command]
fn get_all_addons() -> Vec<miku_addons::AddonInfo> {
    MIKU_ADDONS.scan_all_addons()
}

#[tauri::command]
fn toggle_addon(id: String, enabled: bool) -> Vec<miku_addons::AddonInfo> {
    MIKU_ADDONS.toggle_addon(&id, enabled)
}

#[tauri::command]
fn delete_addon(id: String) -> Result<Vec<miku_addons::AddonInfo>, String> {
    MIKU_ADDONS.delete_addon(&id)
}

#[tauri::command]
fn save_userscript(name: String, code: String) -> Result<Vec<miku_addons::AddonInfo>, String> {
    MIKU_ADDONS.save_userscript(&name, &code)
}

#[tauri::command]
fn open_addons_folder() {
    let dir = get_extensions_dir();
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
}

#[tauri::command]
async fn install_addon_folder_dialog() -> Result<Vec<miku_addons::AddonInfo>, String> {
    let script = r#"
        Add-Type -AssemblyName System.Windows.Forms
        $dialog = New-Object System.Windows.Forms.FolderBrowserDialog
        $dialog.Description = "Yüklenecek Eklenti Klasörünü Seçin"
        if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
            Write-Output $dialog.SelectedPath
        }
    "#;

    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", script])
        .output()
        .map_err(|e| e.to_string())?;

    let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path_str.is_empty() {
        return Ok(MIKU_ADDONS.scan_all_addons());
    }

    let chosen_path = std::path::PathBuf::from(&path_str);
    let folder_name = chosen_path.file_name().unwrap_or_default().to_string_lossy().to_string();

    let target_sub = if chosen_path.join("miku.json").exists() {
        "miku"
    } else if chosen_path.join("manifest.json").exists() {
        "webextensions"
    } else {
        let has_js = std::fs::read_dir(&chosen_path).map(|entries| {
            entries.flatten().any(|e| e.path().extension().map_or(false, |ext| ext == "js"))
        }).unwrap_or(false);
        if has_js { "userscripts" } else { "webextensions" }
    };

    let target_dir = get_extensions_dir()
        .join(target_sub)
        .join(&folder_name);

    if chosen_path != target_dir {
        let _ = copy_dir_all(&chosen_path, &target_dir);
    }

    Ok(MIKU_ADDONS.scan_all_addons())
}

#[tauri::command]
fn get_store_addons() -> Vec<miku_addons::StoreAddonItem> {
    MIKU_ADDONS.get_store_catalog()
}

#[tauri::command]
fn install_store_addon(id: String) -> Result<Vec<miku_addons::AddonInfo>, String> {
    MIKU_ADDONS.install_store_addon(&id)
}

#[tauri::command]
fn get_shield_stats() -> usize {
    MIKU_SHIELD.get_blocked_count()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let enabled_ext_paths: Vec<String> = get_extensions_list()
        .into_iter()
        .filter(|e| e.enabled)
        .map(|e| e.path)
        .collect();

    let mut args = vec![
        "--enable-gpu-rasterization".to_string(),
        "--enable-zero-copy".to_string(),
        "--ignore-gpu-blocklist".to_string(),
        "--autoplay-policy=no-user-gesture-required".to_string(),
        "--disable-features=PreloadMediaEngagementData".to_string(),
        "--enable-features=msWebView2BrowserExtension".to_string(),
    ];

    if !enabled_ext_paths.is_empty() {
        args.push(format!("--load-extension={}", enabled_ext_paths.join(",")));
    }

    std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", args.join(" "));

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(Mutex::new(TabState::new()))
        .invoke_handler(tauri::generate_handler![
            minimize_window,
            maximize_window,
            close_window,
            get_tabs,
            ui_ready,
            updateactivetab,
            toggle_fullscreen,
            emit_url_changed,
            new_tab,
            switch_tab,
            close_tab,
            navigate,
            go_back,
            go_forward,
            reload_page,
            get_installed_extensions,
            open_extensions_folder,
            install_extension_dialog,
            open_extensions_tab,
            get_shield_stats,
            get_all_addons,
            toggle_addon,
            delete_addon,
            save_userscript,
            open_addons_folder,
            install_addon_folder_dialog,
            get_store_addons,
            install_store_addon,
            toggle_miku_menu,
            hide_miku_menu,
            open_downloads_folder,
            set_zoom_level,
            toggle_fullscreen_action,
            print_active_page,
            // --- History & Bookmarks ---
            record_visit,
            get_history,
            delete_history_item,
            clear_history,
            get_bookmarks,
            toggle_bookmark,
            delete_bookmark,
        ])
        .setup(|app| {
            let main_window = WindowBuilder::new(app, "main")
                .title("Miku Browser")
                .inner_size(1200.0, 800.0)
                .min_inner_size(600.0, 400.0)
                .decorations(false)
                .visible(false)
                .build()?;

            if let Ok(hwnd_raw) = main_window.hwnd() {
                use windows::Win32::Foundation::{HWND, COLORREF};
                use windows::Win32::Graphics::Gdi::CreateSolidBrush;
                use windows::Win32::UI::WindowsAndMessaging::{SetClassLongPtrW, GCLP_HBRBACKGROUND};
                let hwnd = HWND(hwnd_raw.0 as *mut _);
                unsafe {
                    let brush = CreateSolidBrush(COLORREF(0x00171412));
                    let _ = SetClassLongPtrW(hwnd, GCLP_HBRBACKGROUND, brush.0 as isize);
                }
            }

            // Initialize persistent storage (history, bookmarks, session)
            let data_dir = app
                .path_resolver()
                .app_data_dir()
                .unwrap_or_else(|| std::env::temp_dir().join("miku-browser"));
            app.manage(Mutex::new(MikuStorage::with_dir(data_dir.clone())));

            // Restore previous session if available
            if let Some(storage) = app.try_state::<Mutex<MikuStorage>>() {
                let storage = storage.lock().unwrap();
                if let Some(session) = storage.load_session() {
                    for (i, tab) in session.tabs.iter().enumerate() {
                        if i >= MAX_TABS {
                            break;
                        }
                        let _ = create_slot_webview(app.handle(), &main_window, i, &tab.url);
                    }
                    let _ = app.handle().emit("session-restored", session);
                }
            }

            // Pre-create tab slot webviews FIRST so that the UI webview sits on top in Z-order
            for slot in 0..MAX_TABS {
                let wv = create_slot_webview(app.handle(), &main_window, slot, "index.html")?;
                if slot == 0 {
                    if let Ok(u) = wv.url() {
                        let u_str = u.to_string();
                        if let Ok(parsed) = tauri::Url::parse(&u_str) {
                            if parsed.host_str() == Some("127.0.0.1") || parsed.host_str() == Some("localhost") || parsed.scheme() == "tauri" {
                                let base = format!("{}://{}", parsed.scheme(), parsed.host_str().unwrap_or("localhost"))
                                    + &if let Some(port) = parsed.port() { format!(":{}", port) } else { "".to_string() };
                                *APP_BASE_URL.write().unwrap() = Some(base);
                            }
                        }
                    }
                } else {
                    let _ = wv.hide();
                }
            }

            // Top UI webview
            let ui_wv = main_window.add_child(
                WebviewBuilder::new("ui", WebviewUrl::App("ui.html".into())),
                tauri::Position::Logical(tauri::LogicalPosition::new(0.0, 0.0)),
                tauri::Size::Logical(tauri::LogicalSize::new(1200.0, 82.0)),
            )?;
            let _ = ui_wv.with_webview(|wv2| {
                let controller = wv2.controller();
                if let Ok(c2) = controller.cast::<ICoreWebView2Controller2>() {
                    let dark_color = COREWEBVIEW2_COLOR { A: 255, R: 18, G: 20, B: 23 };
                    let _ = unsafe { c2.SetDefaultBackgroundColor(dark_color) };
                }
                if let Ok(core_wv) = unsafe { controller.CoreWebView2() } {
                    if let Ok(settings) = unsafe { core_wv.Settings() } {
                        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
                        if let Ok(s3) = settings.cast::<ICoreWebView2Settings3>() {
                            let _ = unsafe { s3.SetAreBrowserAcceleratorKeysEnabled(false) };
                        }
                    }
                }
            });

            // Native Top-Level Menu Popup Window (Owned by main_window, frosted glass, zero Z-order/airspace issues)
            let menu_win = WebviewWindowBuilder::new(app, "menu_popup", WebviewUrl::App("menu.html".into()))
                .title("Miku Browser Menü")
                .inner_size(300.0, 355.0)
                .decorations(false)
                .transparent(true)
                .always_on_top(false)
                .skip_taskbar(true)
                .resizable(false)
                .visible(false)
                .shadow(false)
                .build()?;

            if let (Ok(menu_hwnd_raw), Ok(main_hwnd_raw)) = (menu_win.hwnd(), main_window.hwnd()) {
                use windows::Win32::UI::WindowsAndMessaging::{SetWindowLongPtrW, GWLP_HWNDPARENT};
                unsafe {
                    let _ = SetWindowLongPtrW(
                        windows::Win32::Foundation::HWND(menu_hwnd_raw.0 as *mut _),
                        GWLP_HWNDPARENT,
                        main_hwnd_raw.0 as isize,
                    );
                }
            }

            let menu_win_blur = menu_win.clone();
            let app_blur = app.handle().clone();
            menu_win.on_window_event(move |event| {
                if let tauri::WindowEvent::Focused(false) = event {
                    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
                    LAST_MENU_BLUR.store(now, std::sync::atomic::Ordering::SeqCst);
                    let _ = menu_win_blur.hide();
                    let _ = app_blur.emit_to("ui", "miku-menu-state", false);
                }
            });

            // Single unified Window Event Handler on main_window (Handles resize, move, blur)
            let app_handle_main_events = app.handle().clone();
            let menu_win_main_events = menu_win.clone();
            main_window.on_window_event(move |event| {
                match event {
                    tauri::WindowEvent::Focused(false) | tauri::WindowEvent::Moved(_) => {
                        let _ = menu_win_main_events.hide();
                        let _ = app_handle_main_events.emit_to("ui", "miku-menu-state", false);
                    }
                    tauri::WindowEvent::Resized(size) => {
                        let _ = menu_win_main_events.hide();
                        let _ = app_handle_main_events.emit_to("ui", "miku-menu-state", false);

                        let scale = app_handle_main_events.get_window("main").and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
                        let logical_sz = size.to_logical::<f64>(scale);
                        let ui_h = 82.0;
                        let w = logical_sz.width;
                        let h = if logical_sz.height > ui_h { logical_sz.height - ui_h } else { 0.0 };

                        if let Some(ui_wv) = app_handle_main_events.get_webview("ui") {
                            let _ = ui_wv.set_bounds(tauri::Rect {
                                position: tauri::Position::Logical(tauri::LogicalPosition::new(0.0, 0.0)),
                                size: tauri::Size::Logical(tauri::LogicalSize::new(w, ui_h)),
                            });
                        }

                        for slot in 0..MAX_TABS {
                            if let Some(wv) = app_handle_main_events.get_webview(&slot_label(slot)) {
                                let _ = wv.set_bounds(tauri::Rect {
                                    position: tauri::Position::Logical(tauri::LogicalPosition::new(0.0, ui_h)),
                                    size: tauri::Size::Logical(tauri::LogicalSize::new(w, h)),
                                });
                            }
                        }
                    }
                    _ => {}
                }
            });

            // Real-time SPA URL Sync Engine (Checks active webview.url() every 250ms)
            let app_sync = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut interval = tokio::time::interval(std::time::Duration::from_millis(250));
                loop {
                    interval.tick().await;
                    if let Some(state) = app_sync.try_state::<Mutex<TabState>>() {
                        let active_slot = {
                            let st = state.lock().unwrap();
                            st.tabs.iter().find(|t| t.is_active).map(|t| (t.slot, t.url.clone()))
                        };
                        if let Some((slot, current_url)) = active_slot {
                            if let Some(wv) = app_sync.get_webview(&slot_label(slot)) {
                                if let Ok(u) = wv.url() {
                                    let real_url = u.to_string();
                                    if !real_url.is_empty() {
                                        if real_url.contains("index.html") || real_url.contains("extensions.html") || real_url.contains("127.0.0.1") || real_url.contains("localhost") {
                                            if let Ok(parsed) = tauri::Url::parse(&real_url) {
                                                if parsed.host_str() == Some("127.0.0.1") || parsed.host_str() == Some("localhost") || parsed.scheme() == "tauri" {
                                                    let base = format!("{}://{}", parsed.scheme(), parsed.host_str().unwrap_or("localhost"))
                                                        + &if let Some(port) = parsed.port() { format!(":{}", port) } else { "".to_string() };
                                                    *APP_BASE_URL.write().unwrap() = Some(base);
                                                }
                                            }
                                        }
                                    }
                                    if !real_url.is_empty() && real_url != current_url {
                                        let (clean_url, clean_title) = if real_url.contains("extensions.html") {
                                            ("miku://extensions".to_string(), Some("🧩 Eklentiler".to_string()))
                                        } else if real_url.contains("index.html") || real_url.contains("127.0.0.1") || real_url.contains("localhost") {
                                            ("miku://newtab".to_string(), Some("Yeni Sekme".to_string()))
                                        } else {
                                            (real_url.clone(), None)
                                        };

                                        let mut st = state.lock().unwrap();
                                        for tab in st.tabs.iter_mut() {
                                            if tab.slot == slot {
                                                tab.url = clean_url;
                                                if let Some(t) = clean_title {
                                                    tab.title = t;
                                                }
                                                break;
                                            }
                                        }
                                        let tabs = st.tabs.clone();
                                        drop(st);
                                        let _ = app_sync.emit("tabs-updated", tabs.clone());
                                        let _ = app_sync.emit_to("ui", "tabs-updated", tabs);
                                    }
                                }
                            }
                        }
                    }
                }
            });

            // Listen for in-page updates
            let app_listen = app.handle().clone();
            app.listen("updateactivetab", move |event| {
                let payload_str = event.payload();
                if let Ok(payload) = serde_json::from_str::<serde_json::Value>(payload_str) {
                    let u = payload.get("url").and_then(|v| v.as_str()).unwrap_or("");
                    let t = payload.get("title").and_then(|v| v.as_str()).unwrap_or("");
                    
                    if let Some(state) = app_listen.try_state::<Mutex<TabState>>() {
                        let mut st = state.lock().unwrap();
                        let mut updated = false;
                        for tab in st.tabs.iter_mut() {
                            if tab.is_active {
                                if !u.is_empty() && tab.url != u {
                                    tab.url = u.to_string();
                                    updated = true;
                                }
                                if !t.is_empty() && t != "Yeni Sekme" && tab.title != t {
                                    tab.title = t.to_string();
                                    updated = true;
                                }
                                break;
                            }
                        }
                        if updated {
                            let tabs = st.tabs.clone();
                            drop(st);
                            let _ = app_listen.emit("tabs-updated", tabs.clone());
                            let _ = app_listen.emit_to("ui", "tabs-updated", tabs);
                        }
                    }
                }
            });

            // All webview controllers and dark backgrounds initialized, reveal main window
            let _ = main_window.show();
            let _ = main_window.set_focus();

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
