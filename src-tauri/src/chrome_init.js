// Miku Browser - Core Content Script (Injected into webviews)

(function () {
    'use strict';

    // Only run in the top-level window
    try {
        if (window.self !== window.top) return;
    } catch (_) {
        return;
    }

    // ── 1. Native IPC Bridge ──
    function sendToRust(cmd, payload = {}) {
        try {
            const data = { cmd, command: cmd, type: 'miku-shortcut', ...payload };
            if (window.chrome && window.chrome.webview && typeof window.chrome.webview.postMessage === 'function') {
                window.chrome.webview.postMessage(JSON.stringify(data));
                return true;
            }
            if (window.__TAURI_INTERNALS__ && typeof window.__TAURI_INTERNALS__.invoke === 'function') {
                window.__TAURI_INTERNALS__.invoke(cmd, payload).catch(() => {});
                return true;
            }
            if (window.__TAURI__ && window.__TAURI__.core && typeof window.__TAURI__.core.invoke === 'function') {
                window.__TAURI__.core.invoke(cmd, payload).catch(() => {});
                return true;
            }
        } catch (_) {}
        return false;
    }

    // ── 2. Global Keyboard Shortcuts & Native Print Blocker ──
    window.addEventListener('keydown', (e) => {
        const key = (e.key || '').toLowerCase();

        // 1. Permanently block Ctrl + P (Native Print dialog)
        if (e.ctrlKey && !e.shiftKey && !e.altKey && key === 'p') {
            e.preventDefault();
            e.stopPropagation();
            return false;
        }

        // 2. Ctrl + T: New Tab
        if (e.ctrlKey && !e.shiftKey && !e.altKey && key === 't') {
            e.preventDefault();
            e.stopPropagation();
            sendToRust('new_tab');
            return false;
        }

        // 3. Ctrl + W: Close Active Tab
        if (e.ctrlKey && !e.shiftKey && !e.altKey && key === 'w') {
            e.preventDefault();
            e.stopPropagation();
            sendToRust('close_tab');
            return false;
        }

        // 4. Ctrl + R or F5: Reload Page
        if (((e.ctrlKey && !e.shiftKey && !e.altKey && key === 'r') || key === 'f5')) {
            e.preventDefault();
            e.stopPropagation();
            sendToRust('reload_page');
            return false;
        }

        // 5. Ctrl + L or Alt + D: Focus Address Bar
        if ((e.ctrlKey && !e.shiftKey && !e.altKey && key === 'l') || (e.altKey && !e.ctrlKey && !e.shiftKey && key === 'd')) {
            e.preventDefault();
            e.stopPropagation();
            sendToRust('focus_address_bar');
            return false;
        }

        // 6. Alt + Left Arrow: Go Back
        if (e.altKey && !e.ctrlKey && !e.shiftKey && (e.key === 'ArrowLeft' || key === 'arrowleft')) {
            e.preventDefault();
            e.stopPropagation();
            sendToRust('go_back');
            return false;
        }

        // 7. Alt + Right Arrow: Go Forward
        if (e.altKey && !e.ctrlKey && !e.shiftKey && (e.key === 'ArrowRight' || key === 'arrowright')) {
            e.preventDefault();
            e.stopPropagation();
            sendToRust('go_forward');
            return false;
        }

        // 8. Ctrl + Tab / Ctrl + Shift + Tab: Switch Tab
        if (e.ctrlKey && !e.altKey && key === 'tab') {
            e.preventDefault();
            e.stopPropagation();
            sendToRust(e.shiftKey ? 'prev_tab' : 'next_tab');
            return false;
        }
    }, true);

    // ── 3. Real-Time URL & Title Sync ──
    let _lastUrl = '';
    let _lastTitle = '';

    function getCleanTitle() {
        let t = document.title || '';
        if (!t) t = window.location.hostname || 'Yeni Sekme';
        return t;
    }

    function syncUrlAndTitle() {
        try {
            const u = window.location.href;
            const t = getCleanTitle();

            if ((u && u !== _lastUrl) || (t && t !== _lastTitle)) {
                _lastUrl = u;
                _lastTitle = t;
                sendToRust('updateactivetab', { url: u, title: t });
            }
        } catch (_) {}
    }

    setInterval(syncUrlAndTitle, 500);
    syncUrlAndTitle();

    if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', syncUrlAndTitle);
    }
    window.addEventListener('load', syncUrlAndTitle);

    const titleEl = document.querySelector('title');
    if (titleEl) {
        const titleObs = new MutationObserver(() => syncUrlAndTitle());
        titleObs.observe(titleEl, { childList: true, characterData: true, subtree: true });
    }

    ['pushState', 'replaceState'].forEach(method => {
        const orig = history[method];
        if (typeof orig === 'function') {
            history[method] = function (...args) {
                const res = orig.apply(this, args);
                setTimeout(syncUrlAndTitle, 30);
                return res;
            };
        }
    });
    window.addEventListener('popstate', () => setTimeout(syncUrlAndTitle, 30));

    // ── 4. HTML5 Fullscreen Listener ──
    document.addEventListener('fullscreenchange', () => {
        const isFullscreen = !!document.fullscreenElement;
        sendToRust('toggle_fullscreen', { fullscreen: isFullscreen });
    });

})();
