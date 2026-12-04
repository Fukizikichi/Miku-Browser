// Miku Shield - Proprietary Native Ad & Tracker Defense Engine
// Specially engineered for Miku Browser

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

pub struct MikuShield {
    blocked_domains: HashSet<&'static str>,
    blocked_count: Arc<AtomicUsize>,
}

impl MikuShield {
    pub fn new() -> Self {
        let mut set = HashSet::new();

        let list = [
            // Major Ad Networks
            "doubleclick.net",
            "googlesyndication.com",
            "googleadservices.com",
            "adservice.google.com",
            "pagead2.googlesyndication.com",
            "tpc.googlesyndication.com",
            "partner.googleadservices.com",
            "imasdk.googleapis.com",
            "amazon-adsystem.com",
            "adsafeprotected.com",
            "advertising.com",
            "adsrvr.org",
            "rubiconproject.com",
            "pubmatic.com",
            "openx.net",
            "criteo.com",
            "adnxs.com",
            "taboola.com",
            "outbrain.com",
            "popads.net",
            "adcolony.com",
            "unityads.unity3d.com",
            "chartboost.com",
            "vungle.com",
            "moatads.com",
            "adroll.com",
            "bidswitch.net",
            "casalemedia.com",
            "smartadserver.com",
            "yieldmo.com",
            "serving-sys.com",
            // Trackers & Analytics
            "scorecardresearch.com",
            "quantserve.com",
            "hotjar.com",
            "clarity.ms",
            "mouseflow.com",
        ];

        for domain in list {
            set.insert(domain);
        }

        Self {
            blocked_domains: set,
            blocked_count: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Accurately checks whether the URL's actual host belongs to a blocked ad or tracker domain.
    /// Never blocks based on substring in query parameters (preventing search false-positives).
    pub fn is_blocked(&self, url: &str) -> bool {
        if let Ok(parsed) = tauri::Url::parse(url) {
            if let Some(host) = parsed.host_str() {
                let host_lower = host.to_lowercase();
                for domain in &self.blocked_domains {
                    if host_lower == *domain || host_lower.ends_with(&format!(".{}", domain)) {
                        self.blocked_count.fetch_add(1, Ordering::Relaxed);
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn get_blocked_count(&self) -> usize {
        self.blocked_count.load(Ordering::Relaxed)
    }
}
