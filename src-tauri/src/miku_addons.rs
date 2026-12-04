// ╔════════════════════════════════════════════════════════════════════════╗
// ║               MIKU UNIVERSAL ADDON & EXTENSION ENGINE                  ║
// ║        Multi-Format Support: Miku Addons, UserScripts, WebExtensions   ║
// ╚════════════════════════════════════════════════════════════════════════╝

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum AddonType {
    Miku,
    UserScript,
    WebExtension,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddonInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub icon: String,
    pub addon_type: AddonType,
    pub matches: Vec<String>,
    pub enabled: bool,
    pub path: String,
    pub script_content: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MikuManifest {
    pub id: Option<String>,
    pub name: String,
    pub version: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub matches: Option<Vec<String>>,
    pub scripts: Option<Vec<String>>,
    pub styles: Option<Vec<String>>,
    pub run_at: Option<String>,
}

/// Dynamically locates and ensures the base extensions directory.
/// Never hardcodes absolute drive paths.
pub fn get_extensions_dir() -> PathBuf {
    // 1. Current working directory ./extensions
    if let Ok(cwd) = std::env::current_dir() {
        let p = cwd.join("extensions");
        if p.exists() && p.is_dir() {
            return p;
        }
    }
    // 2. Relative to executable location
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let p = parent.join("extensions");
            if p.exists() && p.is_dir() {
                return p;
            }
            // In dev mode: target/debug/deps -> ../../../extensions
            if let Some(proj_root) = parent.parent().and_then(|p| p.parent()) {
                let p = proj_root.join("extensions");
                if p.exists() && p.is_dir() {
                    return p;
                }
            }
        }
    }
    // 3. Fallback: create in current directory
    let default_path = PathBuf::from("extensions");
    let _ = std::fs::create_dir_all(&default_path);
    default_path
}

pub fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &dst.join(entry.file_name()))?;
        } else {
            std::fs::copy(entry.path(), dst.join(entry.file_name()))?;
        }
    }
    Ok(())
}

pub struct MikuAddonEngine {
    base_dir: PathBuf,
}

impl MikuAddonEngine {
    pub fn new() -> Self {
        let base_dir = get_extensions_dir();
        let _ = std::fs::create_dir_all(base_dir.join("miku"));
        let _ = std::fs::create_dir_all(base_dir.join("userscripts"));
        let _ = std::fs::create_dir_all(base_dir.join("webextensions"));

        let engine = Self { base_dir };
        engine.ensure_starter_addons();
        engine
    }

    fn state_file(&self) -> PathBuf {
        self.base_dir.join("state.json")
    }

    pub fn get_disabled_ids(&self) -> HashSet<String> {
        let file = self.state_file();
        if let Ok(data) = std::fs::read_to_string(&file) {
            if let Ok(set) = serde_json::from_str::<HashSet<String>>(&data) {
                return set;
            }
        }
        HashSet::new()
    }

    pub fn save_disabled_ids(&self, set: &HashSet<String>) {
        let file = self.state_file();
        if let Ok(data) = serde_json::to_string(set) {
            let _ = std::fs::write(file, data);
        }
    }

    // Creates starter theme and copies uBlock Origin if available
    fn ensure_starter_addons(&self) {
        // 1. Starter Miku Dark theme
        let miku_dark_dir = self.base_dir.join("miku").join("cyber_dark_mode");
        if !miku_dark_dir.exists() {
            let _ = std::fs::create_dir_all(&miku_dark_dir);
            let manifest = r#"{
  "id": "miku_cyber_dark",
  "name": "Miku Cyber Dark",
  "version": "1.0.0",
  "author": "Miku Core Team",
  "description": "Tüm web sitelerine Miku turkuaz tonlarında koyu tema katar.",
  "icon": "🌙",
  "matches": ["*://*/*"],
  "styles": ["cyber_dark.css"]
}"#;
            let _ = std::fs::write(miku_dark_dir.join("miku.json"), manifest);
            let css = r#"/* Miku Cyber Dark Mode Theme */
@media (prefers-color-scheme: dark) {
  ::-webkit-scrollbar { width: 8px; height: 8px; }
  ::-webkit-scrollbar-track { background: #121417; }
  ::-webkit-scrollbar-thumb { background: #2a2e33; border-radius: 4px; border: 1px solid rgba(57, 197, 187, 0.2); }
  ::-webkit-scrollbar-thumb:hover { background: #39C5BB; }
}"#;
            let _ = std::fs::write(miku_dark_dir.join("cyber_dark.css"), css);
        }

        // 3. uBlock Origin auto-seeding if present in workspace
        let ublock_target = self.base_dir.join("webextensions").join("uBlock0.chromium");
        if !ublock_target.exists() {
            let candidates = [
                PathBuf::from("src-tauri").join("ublock").join("uBlock0.chromium"),
                PathBuf::from("ublock").join("uBlock0.chromium"),
            ];
            for cand in candidates {
                if cand.exists() && cand.join("manifest.json").exists() {
                    let _ = copy_dir_all(&cand, &ublock_target);
                    break;
                }
            }
        }
    }

    // ── 1. SCAN ALL ADDONS ──
    pub fn scan_all_addons(&self) -> Vec<AddonInfo> {
        let mut list = Vec::new();
        let disabled = self.get_disabled_ids();

        // 1. Scan Miku Native Addons (.miku / folders with miku.json)
        let miku_dir = self.base_dir.join("miku");
        if let Ok(entries) = std::fs::read_dir(&miku_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if let Some(info) = self.parse_miku_addon(&path, &disabled) {
                        list.push(info);
                    }
                }
            }
        }

        // 2. Scan UserScripts (.user.js)
        let userscripts_dir = self.base_dir.join("userscripts");
        if let Ok(entries) = std::fs::read_dir(&userscripts_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() && path.to_string_lossy().ends_with(".user.js") {
                    if let Some(info) = self.parse_userscript(&path, &disabled) {
                        list.push(info);
                    }
                }
            }
        }

        // 3. Scan WebExtensions (manifest.json from Chrome or Firefox)
        let webext_dir = self.base_dir.join("webextensions");
        if let Ok(entries) = std::fs::read_dir(&webext_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if let Some(info) = self.parse_webextension(&path, &disabled) {
                        list.push(info);
                    }
                }
            }
        }

        list
    }

    // ── 2. PARSERS ──
    fn parse_miku_addon(&self, dir: &Path, disabled: &HashSet<String>) -> Option<AddonInfo> {
        let manifest_path = dir.join("miku.json");
        if !manifest_path.exists() {
            return None;
        }

        let content = std::fs::read_to_string(&manifest_path).ok()?;
        let manifest: MikuManifest = serde_json::from_str(&content).ok()?;
        let folder_name = dir.file_name()?.to_string_lossy().to_string();
        let id = manifest.id.unwrap_or(format!("miku_{}", folder_name));

        Some(AddonInfo {
            id: id.clone(),
            name: manifest.name,
            version: manifest.version.unwrap_or("1.0.0".into()),
            author: manifest.author.unwrap_or("Miku Developer".into()),
            description: manifest.description.unwrap_or_default(),
            icon: manifest.icon.unwrap_or("🧩".into()),
            addon_type: AddonType::Miku,
            matches: manifest.matches.unwrap_or_else(|| vec!["*://*/*".into()]),
            enabled: !disabled.contains(&id),
            path: dir.to_string_lossy().to_string(),
            script_content: None,
        })
    }

    fn parse_userscript(&self, file: &Path, disabled: &HashSet<String>) -> Option<AddonInfo> {
        let content = std::fs::read_to_string(file).ok()?;
        let filename = file.file_name()?.to_string_lossy().to_string();
        let id = format!("user_{}", filename.replace(".user.js", ""));

        let mut name = filename.clone();
        let mut version = "1.0.0".to_string();
        let mut author = "Bilinmiyor".to_string();
        let mut description = "".to_string();
        let mut icon = "📜".to_string();
        let mut matches = Vec::new();

        // Parse UserScript metadata header
        if let Some(start) = content.find("// ==UserScript==") {
            if let Some(end) = content.find("// ==/UserScript==") {
                let block = &content[start..end];
                for line in block.lines() {
                    let trimmed = line.trim();
                    if trimmed.starts_with("// @name") {
                        name = trimmed.replace("// @name", "").trim().to_string();
                    } else if trimmed.starts_with("// @version") {
                        version = trimmed.replace("// @version", "").trim().to_string();
                    } else if trimmed.starts_with("// @author") {
                        author = trimmed.replace("// @author", "").trim().to_string();
                    } else if trimmed.starts_with("// @description") {
                        description = trimmed.replace("// @description", "").trim().to_string();
                    } else if trimmed.starts_with("// @icon") {
                        icon = trimmed.replace("// @icon", "").trim().to_string();
                    } else if trimmed.starts_with("// @match") {
                        let m = trimmed.replace("// @match", "").trim().to_string();
                        if !m.is_empty() { matches.push(m); }
                    } else if trimmed.starts_with("// @include") {
                        let m = trimmed.replace("// @include", "").trim().to_string();
                        if !m.is_empty() { matches.push(m); }
                    }
                }
            }
        }

        if matches.is_empty() {
            matches.push("*://*/*".to_string());
        }

        Some(AddonInfo {
            id: id.clone(),
            name,
            version,
            author,
            description,
            icon,
            addon_type: AddonType::UserScript,
            matches,
            enabled: !disabled.contains(&id),
            path: file.to_string_lossy().to_string(),
            script_content: Some(content),
        })
    }

    fn parse_webextension(&self, dir: &Path, disabled: &HashSet<String>) -> Option<AddonInfo> {
        let manifest_path = dir.join("manifest.json");
        if !manifest_path.exists() {
            return None;
        }

        let content = std::fs::read_to_string(&manifest_path).ok()?;
        let json: serde_json::Value = serde_json::from_str(&content).ok()?;
        let folder_name = dir.file_name()?.to_string_lossy().to_string();
        let id = format!("webext_{}", folder_name);

        let name = json.get("name").and_then(|v| v.as_str()).unwrap_or(&folder_name).to_string();
        let version = json.get("version").and_then(|v| v.as_str()).unwrap_or("1.0.0").to_string();
        let description = json.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let author = json.get("author").and_then(|v| v.as_str()).unwrap_or("WebExtension Author").to_string();

        let icon = if name.to_lowercase().contains("ublock") {
            "🛡️".to_string()
        } else {
            "🌐".to_string()
        };

        Some(AddonInfo {
            id: id.clone(),
            name,
            version,
            author,
            description,
            icon,
            addon_type: AddonType::WebExtension,
            matches: vec!["*://*/*".to_string()],
            enabled: !disabled.contains(&id) && !disabled.contains(&folder_name),
            path: dir.to_string_lossy().to_string(),
            script_content: None,
        })
    }

    // ── 3. MANAGEMENT ACTIONS ──
    pub fn toggle_addon(&self, id: &str, enabled: bool) -> Vec<AddonInfo> {
        let mut disabled = self.get_disabled_ids();
        let plain_id = id.trim_start_matches("webext_");
        if enabled {
            disabled.remove(id);
            disabled.remove(plain_id);
        } else {
            disabled.insert(id.to_string());
            disabled.insert(plain_id.to_string());
        }
        self.save_disabled_ids(&disabled);
        self.scan_all_addons()
    }

    pub fn delete_addon(&self, id: &str) -> Result<Vec<AddonInfo>, String> {
        let all = self.scan_all_addons();
        if let Some(target) = all.iter().find(|a| a.id == id) {
            let path = PathBuf::from(&target.path);
            if path.exists() {
                if path.is_dir() {
                    let _ = std::fs::remove_dir_all(&path);
                } else {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
        let mut disabled = self.get_disabled_ids();
        disabled.remove(id);
        let plain_id = id.trim_start_matches("webext_");
        disabled.remove(plain_id);
        self.save_disabled_ids(&disabled);
        Ok(self.scan_all_addons())
    }

    pub fn save_userscript(&self, name: &str, code: &str) -> Result<Vec<AddonInfo>, String> {
        let clean_name = name.trim().replace(|c: char| !c.is_alphanumeric() && c != '_' && c != '-', "_");
        let filename = if clean_name.ends_with(".user.js") {
            clean_name
        } else {
            format!("{}.user.js", clean_name)
        };

        let target_file = self.base_dir.join("userscripts").join(filename);
        std::fs::write(target_file, code).map_err(|e| e.to_string())?;
        Ok(self.scan_all_addons())
    }

    // ── 4. RUNTIME INJECTION BUNDLER ──
    pub fn build_injection_bundle_for_url(&self, current_url: &str) -> String {
        // Never inject arbitrary userscripts or styles into internal browser pages
        if current_url.starts_with("tauri://")
            || current_url.starts_with("miku://")
            || current_url.starts_with("about:")
            || current_url.contains("index.html")
            || current_url.contains("extensions.html")
            || current_url.contains("ui.html")
        {
            return String::new();
        }

        let all = self.scan_all_addons();
        let mut bundle = String::new();

        for addon in all {
            if !addon.enabled {
                continue;
            }

            // Check URL matching
            let is_match = addon.matches.iter().any(|m| match_pattern(m, current_url));
            if !is_match {
                continue;
            }

            match addon.addon_type {
                AddonType::UserScript => {
                    if let Ok(code) = std::fs::read_to_string(&addon.path) {
                        bundle.push_str(&format!(
                            "\n/* --- [Miku UserScript: {}] --- */\ntry {{ (function() {{\n{}\n}})(); }} catch(e) {{ console.error('[Miku Addon Error in {}]:', e); }}\n",
                            addon.name, code, addon.name
                        ));
                    }
                }
                AddonType::Miku => {
                    let dir = PathBuf::from(&addon.path);
                    let manifest_path = dir.join("miku.json");
                    if let Ok(data) = std::fs::read_to_string(manifest_path) {
                        if let Ok(manifest) = serde_json::from_str::<MikuManifest>(&data) {
                            // Inject CSS styles if any
                            if let Some(styles) = manifest.styles {
                                for style_rel in styles {
                                    if let Ok(css) = std::fs::read_to_string(dir.join(style_rel)) {
                                        bundle.push_str(&format!(
                                            "\n(function() {{ const s = document.createElement('style'); s.textContent = {}; document.head.appendChild(s); }})();\n",
                                            serde_json::to_string(&css).unwrap_or_default()
                                        ));
                                    }
                                }
                            }
                            // Inject JS scripts if any
                            if let Some(scripts) = manifest.scripts {
                                for script_rel in scripts {
                                    if let Ok(js) = std::fs::read_to_string(dir.join(script_rel)) {
                                        bundle.push_str(&format!(
                                            "\n/* --- [Miku Native: {}] --- */\ntry {{ (function() {{\n{}\n}})(); }} catch(e) {{ console.error('[Miku Native Error in {}]:', e); }}\n",
                                            addon.name, js, addon.name
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
                AddonType::WebExtension => {
                    // Handled natively by Chromium / WebView2 Profile
                }
            }
        }

        bundle
    }

    pub fn get_store_catalog(&self) -> Vec<StoreAddonItem> {
        let installed = self.scan_all_addons();
        let installed_ids: HashSet<String> = installed.into_iter().map(|a| a.id).collect();

        let store_items = vec![
            StoreAddonItem {
                id: "miku-cyber-dark".into(),
                name: "Miku Cyber Dark".into(),
                version: "1.2.0".into(),
                author: "Miku Core Team".into(),
                description: "Tüm web sitelerine Miku turkuaz tonlarında modern karanlık mod uygular.".into(),
                icon: "🌙".into(),
                category: "theme".into(),
                rating: 4.9,
                downloads: "48.2k".into(),
                addon_type: AddonType::Miku,
                is_installed: installed_ids.contains("miku_cyber_dark") || installed_ids.contains("miku-cyber-dark"),
                payload_js: None,
                payload_css: Some("html { filter: invert(0.92) hue-rotate(180deg) !important; background: #111 !important; }\nimg, video, iframe, canvas { filter: invert(1.08) hue-rotate(180deg) !important; }".into()),
            },
            StoreAddonItem {
                id: "adshield-ultra".into(),
                name: "Miku AdShield Pro".into(),
                version: "2.0.1".into(),
                author: "Miku Security".into(),
                description: "Zararlı pop-up'ları, çerez onay pencerelerini ve takipçileri otomatik temizler.".into(),
                icon: "🛡️".into(),
                category: "security".into(),
                rating: 5.0,
                downloads: "94.7k".into(),
                addon_type: AddonType::UserScript,
                is_installed: installed_ids.contains("user_adshield_ultra") || installed_ids.contains("adshield_ultra") || installed_ids.contains("adshield-ultra"),
                payload_js: Some(r#"// ==UserScript==
// @name         Miku AdShield Pro
// @version      2.0.1
// @description  Pop-up ve çerez pencerelerini otomatik kapatır
// @match        *://*/*
// @run-at       document-idle
// ==/UserScript==
(function() {
    setInterval(() => {
        const cookieBanners = document.querySelectorAll('[id*="cookie"], [class*="cookie"], [id*="consent"], [class*="consent"]');
        cookieBanners.forEach(b => { if(b.offsetHeight < 300) b.remove(); });
    }, 1500);
})();"#.into()),
                payload_css: None,
            },
            StoreAddonItem {
                id: "smooth-scroll-ultra".into(),
                name: "Smooth Scroll Ultra".into(),
                version: "1.1.0".into(),
                author: "Miku Performance".into(),
                description: "Tüm web sitelerinde 120Hz/60Hz ultra akıcı ve yumuşak sayfa kaydırma deneyimi.".into(),
                icon: "⚡".into(),
                category: "productivity".into(),
                rating: 4.9,
                downloads: "32.4k".into(),
                addon_type: AddonType::UserScript,
                is_installed: installed_ids.contains("user_smooth_scroll_ultra") || installed_ids.contains("smooth_scroll_ultra") || installed_ids.contains("smooth-scroll-ultra"),
                payload_js: Some(r#"// ==UserScript==
// @name         Smooth Scroll Ultra
// @version      1.1.0
// @description  Ultra yumuşak kaydırma motoru
// @match        *://*/*
// @run-at       document-start
// ==/UserScript==
(function() {
    document.documentElement.style.scrollBehavior = 'smooth';
})();"#.into()),
                payload_css: None,
            },
            StoreAddonItem {
                id: "anime-pastel-glow".into(),
                name: "Anime Pastel Glow".into(),
                version: "1.0.0".into(),
                author: "Miku Community".into(),
                description: "Web sitelerine yumuşak pastel renk tonları ve turkuaz Miku estetiği kazandırır.".into(),
                icon: "🌸".into(),
                category: "theme".into(),
                rating: 4.9,
                downloads: "39.0k".into(),
                addon_type: AddonType::Miku,
                is_installed: installed_ids.contains("miku_anime_pastel_glow") || installed_ids.contains("anime_pastel_glow") || installed_ids.contains("anime-pastel-glow"),
                payload_js: None,
                payload_css: Some("body { selection-background-color: #39C5BB !important; }\n::-webkit-scrollbar { width: 8px; }\n::-webkit-scrollbar-thumb { background: #39C5BB; border-radius: 4px; }".into()),
            },
        ];

        store_items
    }

    pub fn install_store_addon(&self, addon_id: &str) -> Result<Vec<AddonInfo>, String> {
        let catalog = self.get_store_catalog();
        let item = catalog.into_iter().find(|i| i.id == addon_id)
            .ok_or_else(|| "Eklenti bulunamadı".to_string())?;

        match item.addon_type {
            AddonType::Miku => {
                let target_dir = self.base_dir.join("miku").join(&item.id);
                let _ = std::fs::create_dir_all(&target_dir);
                let manifest = MikuManifest {
                    id: Some(item.id.clone()),
                    name: item.name,
                    version: Some(item.version),
                    author: Some(item.author),
                    description: Some(item.description),
                    icon: Some(item.icon),
                    matches: Some(vec!["*://*/*".to_string()]),
                    scripts: None,
                    styles: Some(vec!["theme.css".to_string()]),
                    run_at: Some("document-idle".to_string()),
                };
                if let Ok(manifest_json) = serde_json::to_string_pretty(&manifest) {
                    let _ = std::fs::write(target_dir.join("miku.json"), manifest_json);
                }
                if let Some(css) = item.payload_css {
                    let _ = std::fs::write(target_dir.join("theme.css"), css);
                }
            }
            AddonType::UserScript => {
                let clean_name = item.id.replace('-', "_");
                let file_path = self.base_dir.join("userscripts").join(format!("{}.user.js", clean_name));
                if let Some(js) = item.payload_js {
                    let _ = std::fs::write(file_path, js);
                }
            }
            AddonType::WebExtension => {}
        }

        Ok(self.scan_all_addons())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreAddonItem {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub icon: String,
    pub category: String,
    pub rating: f32,
    pub downloads: String,
    pub addon_type: AddonType,
    pub is_installed: bool,
    pub payload_js: Option<String>,
    pub payload_css: Option<String>,
}

// Simple wildcard glob pattern matcher (*://*/*)
fn match_pattern(pattern: &str, url: &str) -> bool {
    if pattern == "*://*/*" || pattern == "<all_urls>" || pattern == "*" {
        return true;
    }
    if pattern.starts_with("*://") {
        let suffix = &pattern[4..];
        let url_no_scheme = if let Some(idx) = url.find("://") { &url[idx + 3..] } else { url };
        return glob_match(suffix, url_no_scheme);
    }
    glob_match(pattern, url)
}

fn glob_match(pattern: &str, text: &str) -> bool {
    if pattern.is_empty() { return text.is_empty(); }
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 { return pattern == text; }

    let mut current_idx = 0;
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() { continue; }
        if i == 0 {
            if !text.starts_with(part) { return false; }
            current_idx = part.len();
        } else if i == parts.len() - 1 {
            return text[current_idx..].ends_with(part);
        } else if let Some(found_idx) = text[current_idx..].find(part) {
            current_idx += found_idx + part.len();
        } else {
            return false;
        }
    }
    true
}
