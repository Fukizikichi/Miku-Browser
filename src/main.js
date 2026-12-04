// Miku Browser - New Tab Page Logic

const els = {
    mainSearch: document.getElementById('mainSearch'),
    btnOpenSettings: document.getElementById('btnOpenSettings'),
    btnCloseSettings: document.getElementById('btnCloseSettings'),
    settingsPanel: document.getElementById('settingsPanel'),
    engineSelect: document.getElementById('engineSelect'),
    customUrlInput: document.getElementById('customUrlInput'),
    bgUrlInput: document.getElementById('bgUrlInput'),
    btnSaveSettings: document.getElementById('btnSaveSettings')
};

// Load settings from localStorage
function loadSettings() {
    const engine = localStorage.getItem('miku_search_engine') || 'duckduckgo';
    const customUrl = localStorage.getItem('miku_custom_search_url') || '';
    const bgUrl = localStorage.getItem('miku_bg_url') || '';

    if (els.engineSelect) els.engineSelect.value = engine;
    if (els.customUrlInput) els.customUrlInput.value = customUrl;
    if (els.bgUrlInput) els.bgUrlInput.value = bgUrl;

    if (engine === 'custom' && els.customUrlInput) {
        els.customUrlInput.style.display = 'block';
    }

    applyBackground(bgUrl);
}

function applyBackground(url) {
    if (url && url.trim() !== '') {
        document.body.style.backgroundImage = `url('${url}')`;
    } else {
        document.body.style.backgroundImage = 'none';
    }
}

// Toggle Settings Panel
if (els.btnOpenSettings) {
    els.btnOpenSettings.addEventListener('click', () => els.settingsPanel.classList.add('open'));
}
if (els.btnCloseSettings) {
    els.btnCloseSettings.addEventListener('click', () => els.settingsPanel.classList.remove('open'));
}

// Engine Selection Change
if (els.engineSelect) {
    els.engineSelect.addEventListener('change', () => {
        if (els.engineSelect.value === 'custom') {
            els.customUrlInput.style.display = 'block';
        } else {
            els.customUrlInput.style.display = 'none';
        }
    });
}

// Save Settings
if (els.btnSaveSettings) {
    els.btnSaveSettings.addEventListener('click', () => {
        localStorage.setItem('miku_search_engine', els.engineSelect.value);
        localStorage.setItem('miku_custom_search_url', els.customUrlInput.value.trim());
        localStorage.setItem('miku_bg_url', els.bgUrlInput.value.trim());
        
        applyBackground(els.bgUrlInput.value.trim());
        els.settingsPanel.classList.remove('open');
    });
}

// Search Logic
function doSearch(raw) {
    raw = raw.trim();
    if (!raw) return;

    const engine = localStorage.getItem('miku_search_engine') || 'duckduckgo';
    let searchPrefix = 'https://duckduckgo.com/?q=';
    
    if (engine === 'google') searchPrefix = 'https://www.google.com/search?q=';
    else if (engine === 'bing') searchPrefix = 'https://www.bing.com/search?q=';
    else if (engine === 'yandex') searchPrefix = 'https://yandex.com/search/?text=';
    else if (engine === 'brave') searchPrefix = 'https://search.brave.com/search?q=';
    else if (engine === 'ecosia') searchPrefix = 'https://www.ecosia.org/search?method=index&q=';
    else if (engine === 'custom') searchPrefix = localStorage.getItem('miku_custom_search_url') || searchPrefix;

    let url;
    if (/^(localhost|127\.0\.0\.1)(:\d+)?(\/.*)?$/i.test(raw)) {
        url = 'http://' + raw;
    } else if (/^[a-zA-Z]+:\/\//i.test(raw)) {
        url = raw;
    } else if (raw.includes(' ') || (!raw.includes('.') && !raw.includes(':'))) {
        url = searchPrefix + encodeURIComponent(raw);
    } else {
        url = 'https://' + raw;
    }
    
    window.location.href = url;
}

if (els.mainSearch) {
    els.mainSearch.addEventListener('keydown', (e) => {
        if (e.key === 'Enter') {
            doSearch(els.mainSearch.value);
        }
    });
    els.mainSearch.focus();
}

// Initialize
loadSettings();

// Prevent native Ctrl+P in new tab page
window.addEventListener('keydown', (e) => {
    if (e.ctrlKey && !e.shiftKey && !e.altKey && (e.key || '').toLowerCase() === 'p') {
        e.preventDefault();
        e.stopPropagation();
    }
}, true);
