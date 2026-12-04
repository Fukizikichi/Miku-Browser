# Miku Browser 🩵

Hatsune Miku temalı, **Tauri v2** ve **Microsoft WebView2** altyapısı üzerine inşa edilmiş hafif ve modern bir masaüstü web tarayıcısı *(Windows • Geliştirme Aşaması / v0.2.0)*.

> [!NOTE]
> Bu proje aktif geliştirme aşamasındadır. Şu an yalnızca **Windows (WebView2)** platformunu destekler ve yerel geliştirme ortamında (`tauri dev`) çalıştırılmak üzere yapılandırılmıştır.

---

## ✨ Mevcut Özellikler

- **Çoklu Sekme Yönetimi:** Aynı anda 20 sekmeye kadar hızlı geçişli sekme slot mimarisi, fare tekerleğiyle sekme kaydırma ve anlık URL/başlık senkronizasyonu.
- **Miku Kalp Açılır Menüsü:** Web sayfalarının ve tam ekran video oynatıcılarının üzerinde katman çakışması olmadan açılan bağımsız popup menü.
- **Miku Shield Koruma Motoru:** Bilinen reklam ve takipçi alan adlarını gezinti sırasında engelleyen yerel filtre motoru (`miku_shield.rs`).
- **Geçmiş & Yer İmleri:** `miku://history` ve `miku://bookmarks` sayfalarıyla geçmiş kaydı, silme, temizleme ve yer imi ekleme/çıkarma/silme işlemleri (Rust tarafında komut kaydı ile tam işlevseldir).
- **Oturum Geri Yükleme:** Kullanıcı tarayıcıyı kapatıp yeniden açtığında açık sekmeler geri yüklenir (`miku_storage.rs` ile kalıcı session).
- **Çoklu Eklenti & Tema Sistemi (`miku://extensions`):**
  - **WebExtensions:** WebView2 profil API'si (`ICoreWebView2Profile7`) üzerinden yerel Chromium/Chrome eklenti klasörü yükleme ve yönetme.
  - **Miku Temaları (`.css`):** Siteler için özel CSS tema desteği (ör. *Miku Cyber Dark*, *Anime Pastel Glow*).
  - **UserScripts:** Otomatik kullanıcı betiği enjeksiyonu (ör. *Miku AdShield Pro*, *Smooth Scroll Ultra*).
- **Özelleştirilebilir Yeni Sekme (`miku://newtab`):** Seçilebilir arama motorları (DuckDuckGo, Google, Bing, Brave, Yandex, Ecosia veya Özel URL) ve özel arka plan görseli desteği.
- **Global Klavye Kısayolları:** Sayfa odaklıyken dahi çalışan kısayollar (`chrome_init.js` WebMessage köprüsü).

---

## ⌨️ Klavye Kısayolları

| Kısayol | İşlev |
| :--- | :--- |
| `Ctrl + T` | Yeni sekme aç |
| `Ctrl + W` | Aktif sekmeyi kapat |
| `Ctrl + L` / `Alt + D` | Adres çubuğuna odaklan |
| `Ctrl + R` / `F5` | Sayfayı yenile |
| `Ctrl + Tab` / `Ctrl + Shift + Tab` | Sekmeler arasında geçiş yap |
| `Alt + Sol` / `Alt + Sağ` | Geri / İleri git |
| `Esc` | Açık menüyü veya bilgi kartını kapat |

---

## 🛠️ Gereksinimler & Kurulum (Geliştirme Modu)

Projeyi kendi bilgisayarınızda çalıştırmak için:

1. **Ön Koşullar (Windows):**
   - [Node.js](https://nodejs.org/) (LTS)
   - [Rust & Cargo](https://www.rust-lang.org/tools/install)
   - Microsoft Edge WebView2 Runtime *(Windows 10/11'de varsayılan olarak yüklüdür)*

2. **Bağımlılıkları Yükleyin & Çalıştırın:**
   ```powershell
   npm install
   npm run tauri dev
   ```

3. **Sadece Rust Kontrolleri:**
   ```powershell
   cargo check --manifest-path "src-tauri\Cargo.toml"
   cargo test --manifest-path "src-tauri\Cargo.toml"
   ```

---

## 📁 Proje Yapısı

```text
Miku Browser/
├── src/                    # Ön yüz (HTML/CSS/JS)
│   ├── ui.html / ui.js     # Üst sekme çubuğu ve adres çubuğu
│   ├── index.html / main.js# Yeni Sekme ve arama/arka plan ayarları
│   ├── menu.html           # Kalp butonuyla açılan bağımsız popup menü
│   └── extensions.html     # Yüklü eklentiler ve Miku Mağaza arayüzü
└── src-tauri/              # Rust arka planı (Tauri v2 + Win32/WebView2)
    ├── src/lib.rs          # Pencere, sekme, IPC ve WebView2 yaşam döngüsü
    ├── src/miku_shield.rs  # Yerel alan adı tabanlı reklam/izleyici engelleyici
    ├── src/miku_addons.rs  # Çoklu eklenti/tema/userscript ve mağaza motoru
    └── src/chrome_init.js  # Sayfalara enjekte edilen kısayol ve URL köprüsü
```

---

## 🗺️ Planlanan Geliştirmeler (Roadmap)

- [x] Geçmiş (`miku://history`) ve Yer İmleri (`miku://bookmarks`) sayfaları
- [ ] Bağımsız yeni pencere (`Ctrl+N`) ve Gizli Pencere (`Ctrl+Shift+N`) oturumu
- [ ] PowerShell bağımlılığı yerine `tauri-plugin-dialog` ile yerel klasör seçici
- [ ] Miku Shield için dinamik filtre listesi desteği ve site bazlı aç/kapa anahtarı
- [x] kalıcı sekme oturumu (Session Restore)
- [ ] Ayarlar sayfası (`miku://settings`)

---

## 📄 Lisans

Bu proje [MIT Lisansı](LICENSE) altında lisanslanmıştır.
