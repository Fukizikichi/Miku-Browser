const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const els = {
    btnMin: document.getElementById('btnMin'),
    btnMax: document.getElementById('btnMax'),
    btnClose: document.getElementById('btnClose'),
    btnBack: document.getElementById('btnBack'),
    btnForward: document.getElementById('btnForward'),
    btnReload: document.getElementById('btnReload'),
    btnHome: document.getElementById('btnHome'),
    addrInput: document.getElementById('addrInput'),
    tabsContainer: document.getElementById('tabsContainer'),
    btnNewTab: document.getElementById('btnNewTab'),
    btnExtensions: document.getElementById('btnExtensions'),
    btnMikuMenu: document.getElementById('btnMikuMenu'),
};

let activeTabId = null;
let currentTabs = [];

// --- Window Controls ---
els.btnMin.addEventListener('click', () => invoke('minimize_window'));

let isMaximized = false;
els.btnMax.addEventListener('click', async () => {
    await invoke('maximize_window');
    isMaximized = !isMaximized;
    els.btnMax.textContent = isMaximized ? '❐' : '⬜';
    els.btnMax.title = isMaximized ? 'Geri Yükle' : 'Ekranı Kapla';
});

els.btnClose.addEventListener('click', () => invoke('close_window'));

// --- Navigation Controls ---
els.btnBack.addEventListener('click', () => invoke('go_back'));
els.btnForward.addEventListener('click', () => invoke('go_forward'));
els.btnReload.addEventListener('click', () => invoke('reload_page'));
if (els.btnHome) {
    els.btnHome.addEventListener('click', () => invoke('navigate', { url: 'miku://newtab' }));
}
if (els.btnExtensions) {
    els.btnExtensions.addEventListener('click', () => invoke('open_extensions_tab'));
}

// --- Tab Controls ---
els.btnNewTab.addEventListener('click', () => invoke('new_tab'));

// Smooth horizontal mouse wheel scroll for tabs
if (els.tabsContainer) {
    els.tabsContainer.addEventListener('wheel', (e) => {
        if (e.deltaY !== 0) {
            e.preventDefault();
            els.tabsContainer.scrollLeft += e.deltaY;
        }
    }, { passive: false });
}

// --- Chrome/Firefox Style Miku V6 Menu Controller ---
if (els.btnMikuMenu) {
    els.btnMikuMenu.addEventListener('click', (e) => {
        e.stopPropagation();
        const rect = els.btnMikuMenu.getBoundingClientRect();
        const x = Math.max(0, rect.right - 300);
        const y = rect.bottom + 6;
        invoke('toggle_miku_menu', { x, y }).catch(console.error);
    });
}

listen('miku-menu-state', (event) => {
    if (els.btnMikuMenu) {
        if (event.payload) {
            els.btnMikuMenu.classList.add('active');
        } else {
            els.btnMikuMenu.classList.remove('active');
        }
    }
});

function getFaviconUrl(url) {
    if (!url) return '';
    if (url.startsWith('miku://extensions') || url.includes('extensions.html')) {
        return 'data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="%2339C5BB"><path d="M19.439 7.85c0-1.57-1.17-2.85-2.61-2.85a2.7 2.7 0 0 0-1.9.79L13.8 4.67a4.93 4.93 0 0 0-8.8 3.18v.15a2.85 2.85 0 0 0-2 2.7c0 1.57 1.17 2.85 2.61 2.85.39 0 .76-.09 1.09-.25l1.12 1.12a4.93 4.93 0 0 0 7.18 0l1.12-1.12c.33.16.7.25 1.09.25 1.44 0 2.61-1.28 2.61-2.85a2.85 2.85 0 0 0-2-2.7v-.15c0-.13-.01-.26-.03-.39l1.12-1.12c.41.45 1 .73 1.64.73z"/></svg>';
    }
    if (url.startsWith('miku://newtab') || url.includes('index.html') || url.startsWith('tauri://')) {
        return 'data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="%2339C5BB"><circle cx="12" cy="12" r="9"/></svg>';
    }
    try {
        const u = new URL(url);
        if (u.hostname === 'localhost' || u.hostname === '127.0.0.1') {
            return 'data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="%23f6ad55"><path d="M12 2L2 7l10 5 10-5-10-5zM2 17l10 5 10-5M2 12l10 5 10-5"/></svg>';
        }
        return `https://www.google.com/s2/favicons?domain=${encodeURIComponent(u.hostname)}&sz=32`;
    } catch (_) {
        return '';
    }
}

// Render Tabs
function renderTabs(tabs) {
    if (!tabs || !Array.isArray(tabs)) return;
    currentTabs = tabs;
    els.tabsContainer.innerHTML = '';

    tabs.forEach((tab) => {
        const tabEl = document.createElement('div');
        tabEl.className = `tab ${tab.is_active ? 'active' : ''}`;
        tabEl.title = `${tab.title} (${tab.url})`;

        const favImg = document.createElement('img');
        favImg.className = 'tab-favicon';
        const favUrl = getFaviconUrl(tab.url);
        if (favUrl) {
            favImg.src = favUrl;
            favImg.onerror = () => {
                favImg.src = 'data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="%2388929e"><circle cx="12" cy="12" r="8"/></svg>';
            };
        } else {
            favImg.src = 'data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="%2388929e"><circle cx="12" cy="12" r="8"/></svg>';
        }

        const titleSpan = document.createElement('span');
        titleSpan.className = 'tab-title';
        titleSpan.textContent = tab.title || 'Yeni Sekme';

        const closeBtn = document.createElement('div');
        closeBtn.className = 'tab-close';
        closeBtn.innerHTML = '✕';
        closeBtn.title = 'Kapat (Ctrl+W)';
        closeBtn.addEventListener('click', (e) => {
            e.stopPropagation();
            invoke('close_tab', { id: tab.id });
        });

        tabEl.appendChild(favImg);
        tabEl.appendChild(titleSpan);
        tabEl.appendChild(closeBtn);

        tabEl.addEventListener('click', () => {
            if (!tab.is_active) {
                invoke('switch_tab', { id: tab.id });
            }
        });

        // Middle Click to close tab
        tabEl.addEventListener('auxclick', (e) => {
            if (e.button === 1) {
                e.preventDefault();
                invoke('close_tab', { id: tab.id });
            }
        });

        els.tabsContainer.appendChild(tabEl);

        if (tab.is_active) {
            activeTabId = tab.id;
            updateAddressBar(tab.url);
            tabEl.scrollIntoView({ behavior: 'smooth', inline: 'nearest' });
        }
    });
}

function cleanDisplayUrl(url) {
    if (!url) return '';
    if (url.startsWith('miku://newtab') || url.includes('index.html') || url === 'about:blank' || url.startsWith('tauri://')) {
        return '';
    }
    if (url.startsWith('miku://extensions') || url.includes('extensions.html')) {
        return 'miku://extensions';
    }
    return url;
}

function updateAddressBar(url) {
    if (document.activeElement !== els.addrInput) {
        els.addrInput.value = cleanDisplayUrl(url);
    }
}

// Listen to tabs state from Rust
listen('tabs-updated', (event) => {
    renderTabs(event.payload);
});

listen('focus-address-bar', () => {
    if (els.addrInput) {
        els.addrInput.focus();
        els.addrInput.select();
    }
});

// --- Address Bar Logic ---
function getSearchUrl() {
    const engine = localStorage.getItem('miku_search_engine') || 'duckduckgo';
    if (engine === 'google') return 'https://www.google.com/search?q=';
    if (engine === 'bing') return 'https://www.bing.com/search?q=';
    if (engine === 'brave') return 'https://search.brave.com/search?q=';
    if (engine === 'yandex') return 'https://yandex.com/search/?text=';
    if (engine === 'ecosia') return 'https://www.ecosia.org/search?q=';
    if (engine === 'custom') {
        const customUrl = localStorage.getItem('miku_custom_search_url');
        if (customUrl && customUrl.trim()) return customUrl.trim();
    }
    return 'https://duckduckgo.com/?q=';
}

function parseInputToUrl(raw) {
    raw = raw.trim();
    if (!raw) return null;

    if (raw === 'miku://extensions' || raw === 'about:extensions' || raw === 'chrome://extensions') {
        return 'miku://extensions';
    }
    if (raw === 'miku://newtab' || raw === 'about:newtab' || raw === 'about:blank') {
        return 'miku://newtab';
    }

    if (/^(localhost|127\.0\.0\.1)(:\d+)?(\/.*)?$/i.test(raw)) {
        return 'http://' + raw;
    }
    if (/^[a-zA-Z]+:\/\//i.test(raw)) {
        return raw;
    }
    if (raw.includes(' ') || (!raw.includes('.') && !raw.includes(':'))) {
        return getSearchUrl() + encodeURIComponent(raw);
    }
    return 'https://' + raw;
}

function submitNavigation() {
    const raw = els.addrInput.value;
    const url = parseInputToUrl(raw);
    if (url) {
        invoke('navigate', { url });
        els.addrInput.blur();
    }
}

els.addrInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
        submitNavigation();
    } else if (e.key === 'Escape') {
        const activeTab = currentTabs.find(t => t.is_active);
        if (activeTab) {
            els.addrInput.value = cleanDisplayUrl(activeTab.url);
        }
        els.addrInput.blur();
    }
});

els.addrInput.addEventListener('click', () => els.addrInput.select());

// --- Global Browser Keyboard Shortcuts ---
window.addEventListener('keydown', (e) => {
    // Escape: Close menu if open
    if (e.key === 'Escape') {
        invoke('hide_miku_menu').catch(() => {});
        return;
    }

    // Ctrl + P: Block native print dialog & trigger clean print
    if (e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'p') {
        e.preventDefault();
        e.stopPropagation();
        invoke('print_active_page');
        return;
    }

    // Ctrl + T: New Tab
    if (e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 't') {
        e.preventDefault();
        invoke('new_tab');
        return;
    }

    // Ctrl + W: Close Active Tab
    if (e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'w') {
        e.preventDefault();
        if (activeTabId) {
            invoke('close_tab', { id: activeTabId });
        }
        return;
    }

    // Ctrl + R or F5: Reload
    if ((e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'r') || e.key === 'F5') {
        e.preventDefault();
        invoke('reload_page');
        return;
    }

    // Ctrl + L or Alt + D: Focus address bar
    if ((e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'l') || (e.altKey && !e.ctrlKey && !e.shiftKey && e.key.toLowerCase() === 'd')) {
        e.preventDefault();
        els.addrInput.focus();
        els.addrInput.select();
        return;
    }

    // Alt + Left: Back
    if (e.altKey && !e.ctrlKey && !e.shiftKey && e.key === 'ArrowLeft') {
        e.preventDefault();
        invoke('go_back');
        return;
    }

    // Alt + Right: Forward
    if (e.altKey && !e.ctrlKey && !e.shiftKey && e.key === 'ArrowRight') {
        e.preventDefault();
        invoke('go_forward');
        return;
    }

    // Ctrl + Tab / Ctrl + Shift + Tab: Switch Tabs
    if (e.ctrlKey && !e.altKey && e.key === 'Tab') {
        e.preventDefault();
        if (currentTabs.length > 1) {
            const curIdx = currentTabs.findIndex(t => t.is_active);
            let nextIdx = e.shiftKey ? curIdx - 1 : curIdx + 1;
            if (nextIdx < 0) nextIdx = currentTabs.length - 1;
            if (nextIdx >= currentTabs.length) nextIdx = 0;
            invoke('switch_tab', { id: currentTabs[nextIdx].id });
        }
        return;
    }
});

async function fetchTabs() {
    try {
        const tabs = await invoke('get_tabs');
        renderTabs(tabs);
    } catch (e) {
        console.error('fetchTabs error:', e);
    }
}

// Initial call on startup
document.addEventListener('DOMContentLoaded', () => {
    invoke('ui_ready', { origin: window.location.origin });
    fetchTabs();
});
