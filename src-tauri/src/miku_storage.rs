use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const HISTORY_FILE: &str = "history.json";
const BOOKMARKS_FILE: &str = "bookmarks.json";
const SESSION_FILE: &str = "session.json";
const MAX_HISTORY_ENTRIES: usize = 1000;
const HISTORY_DEDUP_WINDOW_MS: u64 = 60_000;

static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HistoryEntry {
    pub id: String,
    pub url: String,
    pub title: String,
    pub visited_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BookmarkEntry {
    pub id: String,
    pub url: String,
    pub title: String,
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionTab {
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionData {
    pub tabs: Vec<SessionTab>,
    pub active_index: usize,
}

/// Persistent JSON storage for browsing history, bookmarks, and open-tab session state.
pub struct MikuStorage {
    data_dir: PathBuf,
    history: Vec<HistoryEntry>,
    bookmarks: Vec<BookmarkEntry>,
}

impl MikuStorage {
    /// Initializes storage in `data_dir`, creating the directory if needed and
    /// loading existing `history.json` and `bookmarks.json` with safe fallbacks.
    pub fn with_dir(data_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&data_dir);
        let history = load_json_file::<Vec<HistoryEntry>>(&data_dir.join(HISTORY_FILE))
            .unwrap_or_default();
        let bookmarks = load_json_file::<Vec<BookmarkEntry>>(&data_dir.join(BOOKMARKS_FILE))
            .unwrap_or_default();

        Self {
            data_dir,
            history,
            bookmarks,
        }
    }

    /// Returns `true` only for `http://` or `https://` URLs that do not belong
    /// to the browser's own internal UI origin (`app_base_url`, `tauri.localhost`,
    /// or the local dev server on port 1430).
    pub fn is_recordable_url(url: &str, app_base_url: Option<&str>) -> bool {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return false;
        }

        let lower = trimmed.to_ascii_lowercase();
        if !lower.starts_with("http://") && !lower.starts_with("https://") {
            return false;
        }

        let parsed = match tauri::Url::parse(trimmed) {
            Ok(u) => u,
            Err(_) => return false,
        };

        let scheme = parsed.scheme();
        if scheme != "http" && scheme != "https" {
            return false;
        }

        if let Some(host) = parsed.host_str() {
            let host_lower = host.to_ascii_lowercase();
            if host_lower == "tauri.localhost" {
                return false;
            }
            if (host_lower == "127.0.0.1" || host_lower == "localhost") && parsed.port() == Some(1430) {
                return false;
            }
        }

        if let Some(base) = app_base_url {
            let base_trimmed = base.trim().trim_end_matches('/');
            if !base_trimmed.is_empty() {
                if let Ok(base_parsed) = tauri::Url::parse(base_trimmed) {
                    if base_parsed.scheme() == parsed.scheme()
                        && base_parsed.host_str() == parsed.host_str()
                        && base_parsed.port_or_known_default() == parsed.port_or_known_default()
                    {
                        return false;
                    }
                } else {
                    let base_lower = base_trimmed.to_ascii_lowercase();
                    if lower == base_lower
                        || lower.starts_with(&format!("{}/", base_lower))
                        || lower.starts_with(&format!("{}?", base_lower))
                    {
                        return false;
                    }
                }
            }
        }

        true
    }

    /// Records a visited page, updating the latest entry's title if the URL matches,
    /// deduplicating visits to the same URL within 60 seconds, capping at 1000 entries.
    pub fn record_visit(&mut self, url: &str, title: &str) {
        let url_trimmed = url.trim();
        if url_trimmed.is_empty() {
            return;
        }

        let now = now_millis();
        let clean_title = title.trim();
        let has_meaningful_title = !clean_title.is_empty() && clean_title != "Yeni Sekme";

        if let Some(first) = self.history.first_mut() {
            if first.url == url_trimmed {
                first.visited_at = now;
                if has_meaningful_title && first.title != clean_title {
                    first.title = clean_title.to_string();
                }
                let _ = self.save_history();
                return;
            }
        }

        if let Some(pos) = self.history.iter().position(|entry| {
            entry.url == url_trimmed && now.saturating_sub(entry.visited_at) <= HISTORY_DEDUP_WINDOW_MS
        }) {
            let mut entry = self.history.remove(pos);
            entry.visited_at = now;
            if has_meaningful_title {
                entry.title = clean_title.to_string();
            }
            self.history.insert(0, entry);
            let _ = self.save_history();
            return;
        }

        let effective_title = if has_meaningful_title {
            clean_title.to_string()
        } else {
            url_trimmed.to_string()
        };

        self.history.insert(
            0,
            HistoryEntry {
                id: next_id("hist", now),
                url: url_trimmed.to_string(),
                title: effective_title,
                visited_at: now,
            },
        );

        if self.history.len() > MAX_HISTORY_ENTRIES {
            self.history.truncate(MAX_HISTORY_ENTRIES);
        }

        let _ = self.save_history();
    }

    pub fn get_history(&self) -> Vec<HistoryEntry> {
        self.history.clone()
    }

    pub fn delete_history_item(&mut self, id: &str) -> Vec<HistoryEntry> {
        self.history.retain(|entry| entry.id != id);
        let _ = self.save_history();
        self.history.clone()
    }

    pub fn clear_history(&mut self) -> Vec<HistoryEntry> {
        self.history.clear();
        let _ = self.save_history();
        Vec::new()
    }

    pub fn get_bookmarks(&self) -> Vec<BookmarkEntry> {
        self.bookmarks.clone()
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        let trimmed = url.trim();
        self.bookmarks.iter().any(|b| b.url == trimmed)
    }

    /// Toggles a bookmark for an `http://` or `https://` URL. Returns `Ok(true)` if added,
    /// `Ok(false)` if removed, or `Err` for disallowed schemes (`javascript:`, `data:`, etc.).
    pub fn toggle_bookmark(&mut self, url: &str, title: &str) -> Result<bool, String> {
        let trimmed = url.trim();
        let lower = trimmed.to_ascii_lowercase();

        if lower.starts_with("javascript:")
            || lower.starts_with("data:")
            || lower.starts_with("vbscript:")
            || lower.starts_with("file:")
            || (!lower.starts_with("http://") && !lower.starts_with("https://"))
        {
            return Err("Yalnızca http:// ve https:// adresleri yer imlerine eklenebilir.".to_string());
        }

        tauri::Url::parse(trimmed).map_err(|_| "Geçersiz URL adresi.".to_string())?;

        if let Some(pos) = self.bookmarks.iter().position(|b| b.url == trimmed) {
            self.bookmarks.remove(pos);
            self.save_bookmarks()?;
            return Ok(false);
        }

        let clean_title = title.trim();
        let effective_title = if clean_title.is_empty() {
            trimmed.to_string()
        } else {
            clean_title.to_string()
        };
        let now = now_millis();

        self.bookmarks.insert(
            0,
            BookmarkEntry {
                id: next_id("bm", now),
                url: trimmed.to_string(),
                title: effective_title,
                created_at: now,
            },
        );
        self.save_bookmarks()?;
        Ok(true)
    }

    pub fn delete_bookmark(&mut self, id: &str) -> Vec<BookmarkEntry> {
        self.bookmarks.retain(|b| b.id != id);
        let _ = self.save_bookmarks();
        self.bookmarks.clone()
    }

    pub fn load_session(&self) -> Option<SessionData> {
        let session = load_json_file::<SessionData>(&self.data_dir.join(SESSION_FILE))?;
        if session.tabs.is_empty() {
            return None;
        }
        Some(session)
    }

    pub fn save_session(&self, tabs: &[SessionTab], active_index: usize) {
        let clamped_index = if tabs.is_empty() {
            0
        } else {
            active_index.min(tabs.len() - 1)
        };
        let data = SessionData {
            tabs: tabs.to_vec(),
            active_index: clamped_index,
        };
        let _ = atomic_write_json(&self.data_dir, SESSION_FILE, &data);
    }

    fn save_history(&self) -> Result<(), String> {
        atomic_write_json(&self.data_dir, HISTORY_FILE, &self.history)
    }

    fn save_bookmarks(&self) -> Result<(), String> {
        atomic_write_json(&self.data_dir, BOOKMARKS_FILE, &self.bookmarks)
    }
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn next_id(prefix: &str, ts: u64) -> String {
    let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}-{}-{}", prefix, ts, seq)
}

fn load_json_file<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<T>(&raw).ok()
}

fn atomic_write_json<T: Serialize>(dir: &Path, filename: &str, data: &T) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let target = dir.join(filename);
    let tmp = dir.join(format!("{}.tmp", filename));

    let serialized = serde_json::to_vec_pretty(data).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, &serialized).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })?;

    if let Err(err) = std::fs::rename(&tmp, &target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err.to_string());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "miku_storage_test_{}_{}",
            name,
            next_id("dir", now_millis())
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn recordable_url_filters_internal_and_non_http_schemes() {
        assert!(MikuStorage::is_recordable_url("https://example.com/page", Some("http://127.0.0.1:1430")));
        assert!(MikuStorage::is_recordable_url("http://rust-lang.org", Some("http://tauri.localhost")));
        assert!(!MikuStorage::is_recordable_url("miku://newtab", None));
        assert!(!MikuStorage::is_recordable_url("tauri://localhost/index.html", None));
        assert!(!MikuStorage::is_recordable_url("about:blank", None));
        assert!(!MikuStorage::is_recordable_url("javascript:alert(1)", None));
        assert!(!MikuStorage::is_recordable_url("data:text/html,hi", None));
        assert!(!MikuStorage::is_recordable_url("http://127.0.0.1:1430/index.html", None));
        assert!(!MikuStorage::is_recordable_url("http://localhost:1430/history.html", None));
        assert!(!MikuStorage::is_recordable_url("http://tauri.localhost/bookmarks.html", None));
        assert!(!MikuStorage::is_recordable_url("http://localhost:5173/ui.html", Some("http://localhost:5173")));
        assert!(MikuStorage::is_recordable_url("http://localhost:3000/app", Some("http://127.0.0.1:1430")));
    }

    #[test]
    fn corrupted_json_falls_back_cleanly() {
        let dir = temp_dir("corrupt");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(HISTORY_FILE), "{not valid json").unwrap();
        std::fs::write(dir.join(BOOKMARKS_FILE), "[]bad").unwrap();
        std::fs::write(dir.join(SESSION_FILE), "broken").unwrap();

        let storage = MikuStorage::with_dir(dir.clone());
        assert!(storage.get_history().is_empty());
        assert!(storage.get_bookmarks().is_empty());
        assert!(storage.load_session().is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_dedup_cap_and_delete() {
        let dir = temp_dir("history");
        let mut storage = MikuStorage::with_dir(dir.clone());

        storage.record_visit("https://a.example", "");
        assert_eq!(storage.get_history()[0].title, "https://a.example");

        storage.record_visit("https://a.example", "Site A");
        assert_eq!(storage.get_history().len(), 1);
        assert_eq!(storage.get_history()[0].title, "Site A");

        storage.record_visit("https://b.example", "Site B");
        assert_eq!(storage.get_history().len(), 2);
        assert_eq!(storage.get_history()[0].url, "https://b.example");

        // Visiting Site A again within 60s bumps it to top
        storage.record_visit("https://a.example", "Site A Updated");
        assert_eq!(storage.get_history().len(), 2);
        assert_eq!(storage.get_history()[0].url, "https://a.example");
        assert_eq!(storage.get_history()[0].title, "Site A Updated");

        let id = storage.get_history()[0].id.clone();
        let after_del = storage.delete_history_item(&id);
        assert_eq!(after_del.len(), 1);

        let after_clear = storage.clear_history();
        assert!(after_clear.is_empty());

        for i in 0..1050 {
            storage.record_visit(&format!("https://site-{}.example", i), &format!("Site {}", i));
        }
        assert_eq!(storage.get_history().len(), 1000);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bookmarks_validation_and_toggle() {
        let dir = temp_dir("bookmarks");
        let mut storage = MikuStorage::with_dir(dir.clone());

        assert!(storage.toggle_bookmark("javascript:alert(1)", "XSS").is_err());
        assert!(storage.toggle_bookmark("data:text/html,x", "Data").is_err());
        assert!(storage.toggle_bookmark("vbscript:msgbox(1)", "VB").is_err());
        assert!(storage.toggle_bookmark("file:///C:/Windows", "File").is_err());

        assert_eq!(storage.toggle_bookmark("https://miku.example", "Miku").unwrap(), true);
        assert!(storage.is_bookmarked("https://miku.example"));
        assert_eq!(storage.get_bookmarks().len(), 1);

        assert_eq!(storage.toggle_bookmark("https://miku.example", "Miku").unwrap(), false);
        assert!(!storage.is_bookmarked("https://miku.example"));
        assert!(storage.get_bookmarks().is_empty());

        storage.toggle_bookmark("https://one.example", "One").unwrap();
        let bm_id = storage.get_bookmarks()[0].id.clone();
        assert!(storage.delete_bookmark(&bm_id).is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_save_and_load_roundtrip() {
        let dir = temp_dir("session");
        let storage = MikuStorage::with_dir(dir.clone());
        let tabs = vec![
            SessionTab { url: "miku://newtab".into(), title: "Yeni Sekme".into() },
            SessionTab { url: "https://example.com".into(), title: "Example".into() },
        ];
        storage.save_session(&tabs, 1);

        let loaded = storage.load_session().unwrap();
        assert_eq!(loaded.tabs, tabs);
        assert_eq!(loaded.active_index, 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
