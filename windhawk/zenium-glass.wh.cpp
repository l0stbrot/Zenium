// ==WindhawkMod==
// @id              zenium-glass
// @name            Zenium Glass for Helium
// @description     Frosted-glass tab bar for the Helium browser, applied from inside Helium (Windhawk mode of Zenium)
// @version         1.1.3
// @author          Zenium
// @license         PolyForm-Noncommercial-1.0.0
// @include         chrome.exe
// @include         helium.exe
// @architecture    x86-64
// @compilerOptions -ldwmapi -lcomctl32 -lgdi32 -lole32
// ==/WindhawkMod==

// ==WindhawkModReadme==
/*
# Zenium Glass for Helium

Makes the tab bar of the Helium browser see-through with a frosted-glass (Acrylic) or
clear tinted backdrop, like in Zen. Only the tab bar becomes glass, never the whole window.

This is the **Windhawk mode** of Zenium. Zenium's classic mode does the same thing from a
separate process; this mod does it from inside Helium, so the glass layer moves with the
window without any delay and Helium no longer needs a patched shortcut.

## How it works
- Adds `--disable-direct-composition` to Helium's command line (only Helium, only at start,
  only while the glass is switched on).
  Without it Chromium bypasses the classic window pipeline and nothing can show through.
- Sets a color key on Helium's main windows: pixels in exactly the tab bar color become
  transparent. Behind Helium the mod places a glass layer (Acrylic or clear tint, drawn by
  Windows/DWM) and an invisible click layer that hands clicks in the transparent areas back
  to Helium (moving, resizing, buttons, hover).
- Drag and drop (bookmarks into folders, links, files) is not made of mouse messages that
  could be handed on: Windows looks for the drop target itself, and in the transparent areas
  it finds the glass layer instead of Helium. So the layers register a drop target that passes
  every call unchanged to Helium's own drop target for that window (the mod learns it by
  watching RegisterDragDrop). For drags that start in Helium itself (bookmarks, links), the
  mod also makes WindowFromPoint report Helium instead of the layer at see-through spots, so
  Windows hands the drag to Helium directly. The glass stays visible while dragging. Windows
  that existed before the mod was loaded get this after Helium is restarted.
- Only processes whose path contains "helium" are touched. Google Chrome and other
  Chromium browsers named chrome.exe are left alone.

## Limits (by design)
- Page content in exactly the tab bar color also turns transparent (color key). Pick an
  unusual tab bar color (for example with a Chrome theme) to avoid this.
- Thin color fringes can appear at the edges of text/icons on the glass.
- Helium must be (re)started while Windhawk is running so the start parameter is added.
- No glass in fullscreen (video, F11).

## Start page only
Optional ("Start page only" below, or Zenium's "Only on the start page"): the page area shows
the glass only while the start page is open. Tab bar and the frame around the page stay glass.
The start page (Tab Manager extension 1.9.2 or any page that does the same) puts two invisible
characters (U+2063 U+2060) into its title, which Chromium copies into the window title. On
other pages an opaque layer in the tab bar color sits behind exactly the visible web contents
(Chromium's Chrome_RenderWidgetHostHWND child windows, rounded by 8 DIP like Helium), so the
page looks as without glass in every Helium layout. Glass on is instant; covering waits ~70 ms
so the start page never flashes opaque.

## Settings
If Zenium is installed (`%APPDATA%\Zenium\glass.ini` exists) and "Follow Zenium" is on,
the mod uses Zenium's settings and is only active when Zenium is switched to Windhawk mode.
Otherwise the settings below are used.
*/
// ==/WindhawkModReadme==

// ==WindhawkModSettings==
/*
- followZenium: true
  $name: Follow Zenium
  $description: Use Zenium's glass settings when Zenium is installed (active only in Zenium's Windhawk mode)
- addFlag: true
  $name: Add start parameter
  $description: Start Helium with --disable-direct-composition (required for the glass effect)
- keyColor: "30,32,32"
  $name: Tab bar color (R,G,B)
  $description: Exactly this color becomes glass
- effect: acrylic
  $name: Effect
  $options:
  - acrylic: Acrylic (frosted glass)
  - clear: Clear (tint only)
- tint: 50
  $name: Tint (0-100)
  $description: How strongly the glass is tinted in the tab bar color
- glass: 100
  $name: Glass strength (10-100)
  $description: Below 100 the whole glass layer becomes partly see-through
- startOnly: false
  $name: Start page only
  $description: Page area shows glass only on the start page (tab bar and frame stay glass)
*/
// ==/WindhawkModSettings==

#include <windhawk_utils.h>
#include <windows.h>
#include <dwmapi.h>
#include <shlobj.h>

#include <atomic>
#include <cwctype>
#include <mutex>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <vector>

// Version für Zenium (Fenster-Eigenschaft "ZeniumGlassMod"): 100 = 1.0.0
static const UINT_PTR kModVersion = 113;

// Unsichtbare Zeichen im Titel der Startseite (Tab-Manager-Erweiterung), siehe Readme.
static const wchar_t kStartMarker[] = L"\u2063\u2060";
// Ausschalten beim Verlassen der Startseite kurz aufschieben (Einschalten sofort): Chromium
// setzt den Titel, bevor die neue Seite gezeichnet ist.
static const UINT_PTR kOffTimer = 0x5A47;
static const UINT kOffDelayMs = 70;

// ------------------------------------------------------------------ Einstellungen

struct Look {
    bool active = false;  // Glas gewünscht
    COLORREF key = RGB(30, 32, 32);
    bool acrylic = true;
    int tint = 50;    // 0..100
    int glass = 100;  // 10..100
    bool startOnly = false;  // Glas nur auf der Startseite
};

static Look g_look;
static bool g_paused = false;  // Zenium nimmt gerade eine Farbe auf
static bool g_followZenium = true;
static bool g_addFlag = true;
static Look g_ownLook;

static bool g_isBrowser = false;
static std::wstring g_cmdline;

// Registrierte Nachrichten. "ZeniumGlass.Command" schickt Zenium:
// wParam 0 = Einstellungen neu lesen, 1 = pausieren, 2 = fortsetzen.
static UINT g_msgCommand = 0;
static UINT g_msgInternal = 0;  // intern: 1 = anwenden, 2 = aufräumen

static HINSTANCE g_inst = nullptr;
static const wchar_t* kLayerClass = L"ZeniumGlassModLayer";
static const wchar_t* kPropMod = L"ZeniumGlassMod";
static const wchar_t* kPropActive = L"ZeniumGlassActive";

static bool ParseKey(const std::wstring& s, COLORREF* out) {
    int v[3];
    int n = 0;
    size_t i = 0;
    while (n < 3 && i < s.size()) {
        while (i < s.size() && !iswdigit(s[i])) i++;
        if (i >= s.size()) break;
        int x = 0;
        while (i < s.size() && iswdigit(s[i])) {
            x = x * 10 + (s[i] - L'0');
            i++;
        }
        v[n++] = x > 255 ? 255 : x;
    }
    if (n != 3) return false;
    *out = RGB(v[0], v[1], v[2]);
    return true;
}

static int Clamp(int v, int lo, int hi) {
    return v < lo ? lo : (v > hi ? hi : v);
}

static void LoadOwnSettings() {
    g_followZenium = Wh_GetIntSetting(L"followZenium") != 0;
    g_addFlag = Wh_GetIntSetting(L"addFlag") != 0;
    Look l;
    l.active = true;
    PCWSTR key = Wh_GetStringSetting(L"keyColor");
    if (key) {
        ParseKey(key, &l.key);
        Wh_FreeStringSetting(key);
    }
    PCWSTR eff = Wh_GetStringSetting(L"effect");
    if (eff) {
        l.acrylic = wcscmp(eff, L"clear") != 0;
        Wh_FreeStringSetting(eff);
    }
    l.tint = Clamp(Wh_GetIntSetting(L"tint"), 0, 100);
    l.glass = Clamp(Wh_GetIntSetting(L"glass"), 10, 100);
    l.startOnly = Wh_GetIntSetting(L"startOnly") != 0;
    g_ownLook = l;
}

static std::wstring ZeniumIniPath() {
    wchar_t buf[MAX_PATH];
    DWORD n = GetEnvironmentVariableW(L"APPDATA", buf, MAX_PATH);
    if (n == 0 || n >= MAX_PATH) return L"";
    return std::wstring(buf) + L"\\Zenium\\glass.ini";
}

// %APPDATA%\Zenium\glass.ini lesen (UTF-8, key=value). false = Datei fehlt.
static bool LoadZeniumLook(Look* out) {
    std::wstring path = ZeniumIniPath();
    if (path.empty()) return false;
    HANDLE f = CreateFileW(path.c_str(), GENERIC_READ,
                           FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                           nullptr, OPEN_EXISTING, 0, nullptr);
    if (f == INVALID_HANDLE_VALUE) return false;
    std::string data;
    char chunk[1024];
    DWORD got = 0;
    while (ReadFile(f, chunk, sizeof(chunk), &got, nullptr) && got > 0 &&
           data.size() < 64 * 1024) {
        data.append(chunk, got);
    }
    CloseHandle(f);

    Look l;
    bool enabled = true;
    bool windhawk = false;
    size_t pos = 0;
    while (pos < data.size()) {
        size_t end = data.find('\n', pos);
        if (end == std::string::npos) end = data.size();
        std::string line = data.substr(pos, end - pos);
        pos = end + 1;
        size_t eq = line.find('=');
        if (eq == std::string::npos) continue;
        std::string k = line.substr(0, eq);
        std::string v = line.substr(eq + 1);
        while (!v.empty() && (v.back() == '\r' || v.back() == ' ')) v.pop_back();
        while (!k.empty() && k.back() == ' ') k.pop_back();
        std::wstring wv(v.begin(), v.end());  // nur ASCII-Werte relevant
        if (k == "enabled") enabled = v == "1";
        else if (k == "key") ParseKey(wv, &l.key);
        else if (k == "acrylic") l.acrylic = v == "1";
        else if (k == "glass") l.glass = Clamp(atoi(v.c_str()), 10, 100);
        else if (k == "tint") l.tint = Clamp(atoi(v.c_str()), 0, 100);
        else if (k == "mode") windhawk = v == "windhawk";
        else if (k == "start_only") l.startOnly = v == "1";
    }
    l.active = enabled && windhawk;
    *out = l;
    return true;
}

static void LoadLook() {
    Look l;
    if (g_followZenium && LoadZeniumLook(&l)) {
        g_look = l;
    } else {
        g_look = g_ownLook;
    }
    Wh_Log(L"look: active=%d key=%06X acrylic=%d tint=%d glass=%d startOnly=%d", g_look.active,
           (unsigned)g_look.key, g_look.acrylic, g_look.tint, g_look.glass, g_look.startOnly);
}

// ------------------------------------------------------------------ Startparameter

using GetCommandLineW_t = LPWSTR(WINAPI*)();
static GetCommandLineW_t GetCommandLineW_Orig = nullptr;

static LPWSTR WINAPI GetCommandLineW_Hook() {
    return g_cmdline.data();
}

// ------------------------------------------------------------------ Fenster-Hilfen

static bool IsTopLevel(HWND h) {
    return GetAncestor(h, GA_ROOT) == h && GetWindow(h, GW_OWNER) == nullptr;
}

static bool ClassIs(HWND h, const wchar_t* name) {
    wchar_t buf[64];
    int n = GetClassNameW(h, buf, 64);
    return n > 0 && wcscmp(buf, name) == 0;
}

// Hauptfenster von Helium (keine Menüs, Tooltips, Popups).
static bool IsMain(HWND h) {
    if (!IsWindowVisible(h)) return false;
    if (!IsTopLevel(h)) return false;
    if (!ClassIs(h, L"Chrome_WidgetWin_1")) return false;
    LONG_PTR ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
    if (ex & (WS_EX_TOOLWINDOW | WS_EX_TOPMOST)) return false;
    return GetWindowTextLengthW(h) > 0;
}

static bool NoRedirection(HWND h) {
    return (GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_NOREDIRECTIONBITMAP) != 0;
}

static bool Cloaked(HWND h) {
    DWORD c = 0;
    return SUCCEEDED(DwmGetWindowAttribute(h, DWMWA_CLOAKED, &c, sizeof(c))) && c != 0;
}

static RECT FrameBounds(HWND h) {
    RECT r{};
    if (FAILED(DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &r, sizeof(r)))) {
        GetWindowRect(h, &r);
    }
    return r;
}

// Vollbild (Video, F11): deckt den Monitor ab und ist nicht bloß maximiert.
static bool IsFullscreen(HWND h) {
    RECT r = FrameBounds(h);
    MONITORINFO mi{}; mi.cbSize = sizeof(mi);
    GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mi);
    RECT m = mi.rcMonitor;
    bool covers = r.left <= m.left && r.top <= m.top && r.right >= m.right &&
                  r.bottom >= m.bottom;
    if (!covers) return false;
    LONG_PTR style = GetWindowLongPtrW(h, GWL_STYLE);
    return !IsZoomed(h) || (style & WS_THICKFRAME) == 0;
}

static bool SameRect(const RECT& a, const RECT& b) {
    return a.left == b.left && a.top == b.top && a.right == b.right && a.bottom == b.bottom;
}

// ------------------------------------------------------------------ Zustand pro Fenster
// Alle Zugriffe passieren im UI-Thread von Helium (Unterklassen-Prozedur).

struct WinState {
    HWND click = nullptr;  // unsichtbare Klick-Ebene, volle Fenstergröße
    HWND glass = nullptr;  // Glas-Ebene (DWM-Akzent), sichtbarer Rahmen
    bool keyed = false;
    LONG_PTR origEx = 0;
    COLORREF appliedKey = 0;
    HWND cover = nullptr;  // „Nur Startseite“: deckende Fläche hinter der Seite
    bool pageGlass = true; // Seitenbereich zeigt Glas (Abdeckung aus)
    bool offNow = false;   // Zeitgeber abgelaufen: Abdecken nicht mehr aufschieben
    bool offTimer = false;
    std::vector<RECT> coverRects;
    int coverRadius = -1;
    int round = -1;
};

static std::unordered_map<HWND, WinState> g_state;
static std::mutex g_subMutex;
static std::unordered_set<HWND> g_subclassed;
static std::atomic<bool> g_unloading{false};

// ------------------------------------------------------------------ Glas-Ebene

struct AccentPolicy {
    DWORD state;
    DWORD flags;
    DWORD color;
    DWORD anim;
};
struct CompAttrData {
    DWORD attrib;
    PVOID data;
    SIZE_T size;
};
using SetWca_t = BOOL(WINAPI*)(HWND, CompAttrData*);

static void ApplyAccent(HWND g) {
    static SetWca_t setWca = (SetWca_t)(void*)GetProcAddress(GetModuleHandleW(L"user32.dll"),
                                                      "SetWindowCompositionAttribute");
    if (!setWca) return;
    // 2 = ACCENT_ENABLE_TRANSPARENTGRADIENT, 4 = ACCENT_ENABLE_ACRYLICBLURBEHIND.
    // 3 (BLURBEHIND) zeigt auf manchen Systemen nur Schwarz: nicht benutzen.
    DWORD a = (DWORD)(g_look.tint * 255 / 100);
    if (g_look.acrylic && a < 1) a = 1;  // Acrylic mit 0 zeigt Fehler
    COLORREF c = g_look.key;
    AccentPolicy pol{g_look.acrylic ? 4u : 2u, 2u, (a << 24) | (c & 0x00FFFFFF), 0};
    CompAttrData d{19, &pol, sizeof(pol)};
    setWca(g, &d);
}

static void ApplyGlassAlpha(HWND g) {
    BYTE a = (BYTE)(g_look.glass * 255 / 100);
    LONG_PTR ex = GetWindowLongPtrW(g, GWL_EXSTYLE);
    if (a < 255) {
        if (!(ex & WS_EX_LAYERED)) SetWindowLongPtrW(g, GWL_EXSTYLE, ex | WS_EX_LAYERED);
        SetLayeredWindowAttributes(g, 0, a ? a : 1, LWA_ALPHA);
    } else if (ex & WS_EX_LAYERED) {
        SetWindowLongPtrW(g, GWL_EXSTYLE, ex & ~WS_EX_LAYERED);
        RedrawWindow(g, nullptr, nullptr, RDW_ERASE | RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN);
    }
}

static LRESULT CALLBACK LayerProc(HWND, UINT, WPARAM, LPARAM);

// ------------------------------------------------------------------ Ziehen und Ablegen
// Windows sucht das Ziel eines Ziehvorgangs per WindowFromPoint. An den durchsichtigen Stellen
// ist das eine unserer Ebenen statt Helium. Die Ebenen haben deshalb ein Drop-Ziel, das jeden
// Aufruf unverändert an Heliums eigenes Drop-Ziel für dieses Fenster weiterreicht (gleiche
// Bildschirmkoordinaten, gleiche Daten). Helium sieht den Ziehvorgang so überall, das Glas bleibt.
// Heliums Drop-Ziel kennen wir, weil der Mod RegisterDragDrop abfängt (Chromium meldet es beim
// Anlegen des Fensters an). Fenster, die vor dem Laden des Mods entstanden sind, bekommen die
// Weiterleitung erst nach einem Neustart von Helium.

static std::mutex g_dropMutex;
static std::unordered_map<HWND, IDropTarget*> g_heliumDrop;  // je eine eigene Referenz

static IDropTarget* HeliumDropTarget(HWND t) {
    std::lock_guard<std::mutex> lock(g_dropMutex);
    auto it = g_heliumDrop.find(t);
    if (it == g_heliumDrop.end()) {
        // Falls Chromium das Ziel an einem Kindfenster angemeldet hat: eines in diesem Fenster.
        for (it = g_heliumDrop.begin(); it != g_heliumDrop.end(); ++it)
            if (GetAncestor(it->first, GA_ROOT) == t) break;
        if (it == g_heliumDrop.end()) return nullptr;
    }
    it->second->AddRef();
    return it->second;
}

using RegisterDragDrop_t = decltype(&RegisterDragDrop);
static RegisterDragDrop_t RegisterDragDrop_Orig = nullptr;
using RevokeDragDrop_t = decltype(&RevokeDragDrop);
static RevokeDragDrop_t RevokeDragDrop_Orig = nullptr;

static HRESULT WINAPI RegisterDragDrop_Hook(HWND h, IDropTarget* t) {
    HRESULT hr = RegisterDragDrop_Orig(h, t);
    if (SUCCEEDED(hr) && t && h) {
        std::lock_guard<std::mutex> lock(g_dropMutex);
        t->AddRef();
        auto [it, fresh] = g_heliumDrop.try_emplace(h, t);
        if (!fresh) {
            it->second->Release();
            it->second = t;
        }
    }
    return hr;
}

static HRESULT WINAPI RevokeDragDrop_Hook(HWND h) {
    IDropTarget* old = nullptr;
    {
        std::lock_guard<std::mutex> lock(g_dropMutex);
        auto it = g_heliumDrop.find(h);
        if (it != g_heliumDrop.end()) {
            old = it->second;
            g_heliumDrop.erase(it);
        }
    }
    if (old) old->Release();
    return RevokeDragDrop_Orig(h);
}

static HWND TargetOf(HWND b);

// Zieht Helium selbst (Lesezeichen, Links, Tabs nach außen), läuft die Zielsuche von Windows
// hier im Helium-Prozess. Dafür liefert WindowFromPoint an durchsichtigen Stellen Helium statt
// unserer Ebene: Helium sieht dann einen einzigen durchgehenden Ziehvorgang, ohne Verlassen/
// Wiederbetreten an jeder Kante zwischen Glas und Symbol (das würde z. B. das Aufklappen eines
// Lesezeichenordners beim Drüberhalten jedes Mal neu starten). Für alle anderen Aufrufer ist
// das ebenso richtig: an dieser Stelle ist für den Nutzer Helium.
static bool IsOurLayer(HWND w) {
    wchar_t cls[40];
    if (!w || !GetClassNameW(w, cls, 40)) return false;
    return wcscmp(cls, kLayerClass) == 0 || wcscmp(cls, L"ZeniumGlassModCover") == 0;
}

using WindowFromPoint_t = decltype(&WindowFromPoint);
static WindowFromPoint_t WindowFromPoint_Orig = nullptr;

static HWND WINAPI WindowFromPoint_Hook(POINT p) {
    HWND w = WindowFromPoint_Orig(p);
    if (!g_unloading && IsOurLayer(w)) {
        HWND t = TargetOf(w);
        if (t && IsWindow(t)) return t;
    }
    return w;
}

// Drop-Ziel der Ebenen: reicht alles an Heliums Drop-Ziel des zugehörigen Fensters weiter.
class LayerDropTarget : public IDropTarget {
   public:
    explicit LayerDropTarget(HWND layer) : layer_(layer) {}
    virtual ~LayerDropTarget() { Forget(); }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        if (riid == IID_IUnknown || riid == IID_IDropTarget) {
            *ppv = static_cast<IDropTarget*>(this);
            AddRef();
            return S_OK;
        }
        *ppv = nullptr;
        return E_NOINTERFACE;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return ++refs_; }
    ULONG STDMETHODCALLTYPE Release() override {
        ULONG r = --refs_;
        if (!r) delete this;
        return r;
    }
    HRESULT STDMETHODCALLTYPE DragEnter(IDataObject* data, DWORD keys, POINTL pt, DWORD* effect) override {
        Forget();
        cur_ = HeliumDropTarget(TargetOf(layer_));
        if (!cur_) {
            if (effect) *effect = DROPEFFECT_NONE;
            return S_OK;
        }
        return cur_->DragEnter(data, keys, pt, effect);
    }
    HRESULT STDMETHODCALLTYPE DragOver(DWORD keys, POINTL pt, DWORD* effect) override {
        if (!cur_) {
            if (effect) *effect = DROPEFFECT_NONE;
            return S_OK;
        }
        return cur_->DragOver(keys, pt, effect);
    }
    HRESULT STDMETHODCALLTYPE DragLeave() override {
        HRESULT hr = cur_ ? cur_->DragLeave() : S_OK;
        Forget();
        return hr;
    }
    HRESULT STDMETHODCALLTYPE Drop(IDataObject* data, DWORD keys, POINTL pt, DWORD* effect) override {
        if (!cur_) {
            if (effect) *effect = DROPEFFECT_NONE;
            return S_OK;
        }
        HRESULT hr = cur_->Drop(data, keys, pt, effect);
        Forget();
        return hr;
    }

   private:
    void Forget() {
        if (cur_) cur_->Release();
        cur_ = nullptr;
    }
    HWND layer_;
    IDropTarget* cur_ = nullptr;  // Heliums Ziel während eines Ziehvorgangs
    std::atomic<ULONG> refs_{1};
};

static void RegisterDrop(HWND w) {
    auto* t = new LayerDropTarget(w);
    // Am Hook vorbei: unsere Ebenen sind keine Helium-Fenster.
    if (RegisterDragDrop_Orig) RegisterDragDrop_Orig(w, t);
    else RegisterDragDrop(w, t);  // hält bei Erfolg eine eigene Referenz
    t->Release();
}

static void DestroyLayerWindow(HWND w) {
    if (!w) return;
    RevokeDragDrop_Orig ? RevokeDragDrop_Orig(w) : RevokeDragDrop(w);
    DestroyWindow(w);
}

static HWND CreateLayer(HWND target, bool clickLayer) {
    HWND w = CreateWindowExW(
        (clickLayer ? WS_EX_LAYERED : 0) | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        kLayerClass, L"", WS_POPUP, 0, 0, 0, 0, nullptr, nullptr, g_inst, nullptr);
    if (!w) return nullptr;
    SetWindowLongPtrW(w, GWLP_USERDATA, (LONG_PTR)target);
    RegisterDrop(w);
    if (clickLayer) {
        // Deckkraft 1 statt 0: bei 0 bekäme das Fenster keine Mausklicks.
        SetLayeredWindowAttributes(w, 0, 1, LWA_ALPHA);
    } else {
        DWORD none = 0xFFFFFFFE;  // DWMWA_COLOR_NONE: kein heller Rahmen
        DwmSetWindowAttribute(w, 34 /* DWMWA_BORDER_COLOR */, &none, sizeof(none));
        ApplyGlassAlpha(w);
        ApplyAccent(w);
    }
    return w;
}

static const wchar_t* kCoverClass = L"ZeniumGlassModCover";
static const wchar_t* kPageClass = L"Chrome_RenderWidgetHostHWND";
static const int kPageRadiusDip = 8;  // Helium: GetGenericFrameRadius()

static HWND CreateCover(HWND target) {
    HWND w = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, kCoverClass, L"", WS_POPUP,
                             0, 0, 0, 0, nullptr, nullptr, g_inst, nullptr);
    if (!w) return nullptr;
    SetWindowLongPtrW(w, GWLP_USERDATA, (LONG_PTR)target);
    RegisterDrop(w);
    DWORD none = 0xFFFFFFFE;
    DwmSetWindowAttribute(w, 34 /* DWMWA_BORDER_COLOR */, &none, sizeof(none));
    SetWindowRgn(w, CreateRectRgn(0, 0, 0, 0), FALSE);
    return w;
}

static void DestroyCover(WinState& s) {
    DestroyLayerWindow(s.cover);
    s.cover = nullptr;
    s.coverRects.clear();
    s.coverRadius = -1;
}

static bool SameRects(const std::vector<RECT>& a, const std::vector<RECT>& b) {
    if (a.size() != b.size()) return false;
    for (size_t i = 0; i < a.size(); i++) {
        if (a[i].left != b[i].left || a[i].top != b[i].top || a[i].right != b[i].right ||
            a[i].bottom != b[i].bottom) return false;
    }
    return true;
}

static BOOL CALLBACK PageEnum(HWND c, LPARAM lp) {
    wchar_t cls[64];
    if (IsWindowVisible(c) && GetClassNameW(c, cls, 64) && wcscmp(cls, kPageClass) == 0) {
        RECT r{};
        if (GetWindowRect(c, &r) && r.right > r.left && r.bottom > r.top)
            ((std::vector<RECT>*)lp)->push_back(r);
    }
    return TRUE;
}

// Region der Abdeckung = sichtbare Seitenflächen (abgerundet), relativ zum sichtbaren Rahmen.
static void UpdateCover(HWND h, WinState& s) {
    if (!s.cover) return;
    std::vector<RECT> rects;
    int rad = 0;
    if (!s.pageGlass) {
        RECT f = FrameBounds(h);
        std::vector<RECT> found;
        EnumChildWindows(h, PageEnum, (LPARAM)&found);
        for (RECT r : found)
            rects.push_back(RECT{r.left - f.left, r.top - f.top, r.right - f.left, r.bottom - f.top});
        UINT dpi = GetDpiForWindow(h);
        rad = kPageRadiusDip * (int)(dpi ? dpi : 96) / 96;
    }
    if (rad == s.coverRadius && SameRects(rects, s.coverRects)) return;
    s.coverRects = rects;
    s.coverRadius = rad;
    HRGN rgn = CreateRectRgn(0, 0, 0, 0);
    for (const RECT& r : rects) {
        HRGN part = CreateRoundRectRgn(r.left, r.top, r.right + 1, r.bottom + 1, rad * 2, rad * 2);
        CombineRgn(rgn, rgn, part, RGN_OR);
        DeleteObject(part);
    }
    SetWindowRgn(s.cover, rgn, TRUE);
}

static void DestroyLayers(WinState& s) {
    DestroyCover(s);
    DestroyLayerWindow(s.glass);
    DestroyLayerWindow(s.click);
    s.glass = s.click = nullptr;
    s.round = -1;
}

static void HideLayers(WinState& s) {
    if (s.cover && IsWindowVisible(s.cover)) ShowWindow(s.cover, SW_HIDE);
    if (s.glass && IsWindowVisible(s.glass)) ShowWindow(s.glass, SW_HIDE);
    if (s.click && IsWindowVisible(s.click)) ShowWindow(s.click, SW_HIDE);
}

static bool InPlace(HWND h, const WinState& s, const RECT& f, const RECT& r) {
    RECT rc{}, rg{};
    GetWindowRect(s.click, &rc);
    GetWindowRect(s.glass, &rg);
    HWND top = h;
    if (s.cover) {
        RECT rv{};
        GetWindowRect(s.cover, &rv);
        if (!IsWindowVisible(s.cover) || !SameRect(rv, f) || GetWindow(h, GW_HWNDNEXT) != s.cover)
            return false;
        top = s.cover;
    }
    return IsWindowVisible(s.click) && IsWindowVisible(s.glass) && SameRect(rc, r) &&
           SameRect(rg, f) && GetWindow(top, GW_HWNDNEXT) == s.glass &&
           GetWindow(s.glass, GW_HWNDNEXT) == s.click;
}

// Ebenen direkt unter Helium einsortieren. Läuft synchron in WM_WINDOWPOSCHANGED,
// also im selben Schritt wie die Bewegung von Helium selbst.
static void SyncLayers(HWND h, WinState& s) {
    if (!s.glass || !s.click) return;
    RECT r{};
    GetWindowRect(h, &r);
    RECT f = FrameBounds(h);
    int round = IsZoomed(h) ? 0 : 1;
    if (s.round != round) {
        DWORD pref = round ? 2 /* DWMWCP_ROUND */ : 1 /* DWMWCP_DONOTROUND */;
        DwmSetWindowAttribute(s.glass, 33 /* DWMWA_WINDOW_CORNER_PREFERENCE */, &pref,
                              sizeof(pref));
        s.round = round;
    }
    UpdateCover(h, s);
    if (InPlace(h, s, f, r)) return;
    UINT flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
    HWND top = s.cover ? s.cover : h;
    HDWP d = BeginDeferWindowPos(3);
    if (d && s.cover) d = DeferWindowPos(d, s.cover, h, f.left, f.top, f.right - f.left, f.bottom - f.top, flags);
    if (d) d = DeferWindowPos(d, s.glass, top, f.left, f.top, f.right - f.left, f.bottom - f.top, flags);
    if (d) d = DeferWindowPos(d, s.click, s.glass, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
    if (!d || !EndDeferWindowPos(d)) {
        if (s.cover) SetWindowPos(s.cover, h, f.left, f.top, f.right - f.left, f.bottom - f.top, flags);
        SetWindowPos(s.glass, top, f.left, f.top, f.right - f.left, f.bottom - f.top, flags);
        SetWindowPos(s.click, s.glass, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
    }
}

static bool IsStartPage(HWND h) {
    wchar_t buf[512];
    int n = InternalGetWindowText(h, buf, ARRAYSIZE(buf));
    if (n <= 0) return false;
    buf[n < (int)ARRAYSIZE(buf) ? n : ARRAYSIZE(buf) - 1] = 0;
    return wcsstr(buf, kStartMarker) != nullptr;
}

// Soll der Seitenbereich Glas zeigen? Abdecken (false) wird kurz aufgeschoben.
static bool WantPageGlass(HWND h, WinState& s) {
    bool now = s.offNow;
    s.offNow = false;
    if (!g_look.startOnly || IsStartPage(h)) {
        if (s.offTimer) {
            KillTimer(h, kOffTimer);
            s.offTimer = false;
        }
        return true;
    }
    if (s.pageGlass && s.cover && !now) {
        if (!s.offTimer) {
            SetTimer(h, kOffTimer, kOffDelayMs, nullptr);
            s.offTimer = true;
        }
        return true;
    }
    return false;
}

static void SetKey(HWND h, WinState& s) {
    LONG_PTR cur = GetWindowLongPtrW(h, GWL_EXSTYLE);
    if (!s.keyed) s.origEx = cur;
    bool layered = (cur & WS_EX_LAYERED) != 0;
    if (s.keyed && layered && s.appliedKey == g_look.key) return;
    if (!layered) SetWindowLongPtrW(h, GWL_EXSTYLE, cur | WS_EX_LAYERED);
    SetLayeredWindowAttributes(h, g_look.key, 255, LWA_COLORKEY);
    s.keyed = true;
    s.appliedKey = g_look.key;
}

static void RestoreKey(HWND h, WinState& s) {
    if (s.offTimer) {
        KillTimer(h, kOffTimer);
        s.offTimer = false;
    }
    if (!s.keyed) return;
    s.keyed = false;
    LONG_PTR cur = GetWindowLongPtrW(h, GWL_EXSTYLE);
    if (cur != s.origEx) {
        SetWindowLongPtrW(h, GWL_EXSTYLE, s.origEx);
        SetWindowPos(h, nullptr, 0, 0, 0, 0,
                     SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        RedrawWindow(h, nullptr, nullptr, RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_FRAME);
    }
}

static bool g_inUpdate = false;

// Seitenflächen (Kindfenster) melden keine Bewegung ans Hauptfenster: WinEvent im eigenen
// Prozess, kommt im UI-Thread an (gesetzt aus diesem Thread).
static HWINEVENTHOOK g_pageHook = nullptr;

static void CALLBACK PageEvent(HWINEVENTHOOK, DWORD ev, HWND c, LONG obj, LONG child, DWORD, DWORD) {
    if (obj != OBJID_WINDOW || child != CHILDID_SELF || !c || g_unloading) return;
    wchar_t cls[64];
    if (!GetClassNameW(c, cls, 64) || wcscmp(cls, kPageClass) != 0) return;
    HWND root = GetAncestor(c, GA_ROOT);
    auto it = g_state.find(root);
    if (it != g_state.end()) UpdateCover(root, it->second);
}

static void EnsurePageHook() {
    if (g_pageHook) return;
    g_pageHook = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_LOCATIONCHANGE, nullptr, PageEvent,
                                 GetCurrentProcessId(), GetCurrentThreadId(), WINEVENT_OUTOFCONTEXT);
}

static void DropPageHookIfUnused() {
    if (!g_pageHook) return;
    for (auto& [h, s] : g_state) if (s.cover) return;
    UnhookWinEvent(g_pageHook);
    g_pageHook = nullptr;
}

// Zustand eines Fensters an die Einstellungen anpassen.
static void Update(HWND h) {
    if (g_inUpdate || g_unloading) return;
    g_inUpdate = true;
    bool main = IsMain(h);
    if (main) SetPropW(h, kPropMod, (HANDLE)kModVersion);
    bool want = main && g_look.active && !g_paused && !NoRedirection(h) && !IsIconic(h) &&
                !Cloaked(h) && !IsFullscreen(h);
    auto it = g_state.find(h);
    if (want) {
        WinState& s = g_state[h];
        SetKey(h, s);
        if (!s.click) s.click = CreateLayer(h, true);
        if (!s.glass) s.glass = CreateLayer(h, false);
        if (g_look.startOnly) {
            EnsurePageHook();
            if (!s.cover) s.cover = CreateCover(h);
        } else if (s.cover) {
            DestroyCover(s);
        }
        s.pageGlass = WantPageGlass(h, s);
        SyncLayers(h, s);
        SetPropW(h, kPropActive, (HANDLE)1);
    } else if (it != g_state.end()) {
        RestoreKey(h, it->second);
        if (!main || !g_look.active || g_paused) {
            DestroyLayers(it->second);
            g_state.erase(it);
        } else {
            HideLayers(it->second);  // nur kurz weg (minimiert, Vollbild, anderer Desktop)
        }
        RemovePropW(h, kPropActive);
    } else {
        RemovePropW(h, kPropActive);
    }
    DropPageHookIfUnused();
    g_inUpdate = false;
}

static void Cleanup(HWND h) {
    auto it = g_state.find(h);
    if (it != g_state.end()) {
        RestoreKey(h, it->second);
        DestroyLayers(it->second);
        g_state.erase(it);
    }
    DropPageHookIfUnused();
    RemovePropW(h, kPropActive);
    RemovePropW(h, kPropMod);
}

static void ApplyLookToLayers() {
    for (auto& [h, s] : g_state) {
        if (s.glass) {
            ApplyGlassAlpha(s.glass);
            ApplyAccent(s.glass);
        }
    }
}

// Alle Helium-Fenster dieses Threads neu anwenden.
static void UpdateAll() {
    std::vector<HWND> wins;
    {
        std::lock_guard<std::mutex> lock(g_subMutex);
        DWORD tid = GetCurrentThreadId();
        for (HWND h : g_subclassed) {
            if (GetWindowThreadProcessId(h, nullptr) == tid) wins.push_back(h);
        }
    }
    ApplyLookToLayers();
    for (HWND h : wins) Update(h);
}

// ------------------------------------------------------------------ Klick-Ebene
// Durch die per Farbschlüssel durchsichtigen Stellen gehen Mausklicks durch Helium hindurch.
// Die Klick-Ebene fängt sie auf und gibt sie an Helium zurück (wie Zenium Classic).

struct Drag {
    bool on = false;
    UINT mode = 0;
    POINT start{};
    RECT rect{};
    bool zoomed = false;
    bool moved = false;
};
static Drag g_drag;
static bool g_fwd = false;

static HWND TargetOf(HWND b) {
    return (HWND)GetWindowLongPtrW(b, GWLP_USERDATA);
}

static POINT Cursor() {
    POINT p{};
    GetCursorPos(&p);
    return p;
}

static LPARAM PointLp(POINT p) {
    return MAKELPARAM((WORD)(SHORT)p.x, (WORD)(SHORT)p.y);
}

static UINT Hit(HWND t, POINT p) {
    return (UINT)SendMessageW(t, WM_NCHITTEST, 0, PointLp(p));
}

static bool IsButton(UINT ht) {
    return ht == HTMINBUTTON || ht == HTMAXBUTTON || ht == HTCLOSE;
}

// Randzone zum Größe ändern: 8 px innen und außen am sichtbaren Rand.
static UINT EdgeHit(HWND t, POINT p) {
    if (IsZoomed(t)) return 0;
    RECT r = FrameBounds(t);
    const int g = 8;
    bool l = abs(p.x - r.left) <= g, rr = abs(p.x - r.right) <= g;
    bool tp = abs(p.y - r.top) <= g, b = abs(p.y - r.bottom) <= g;
    if (l && tp) return HTTOPLEFT;
    if (rr && tp) return HTTOPRIGHT;
    if (l && b) return HTBOTTOMLEFT;
    if (rr && b) return HTBOTTOMRIGHT;
    if (l) return HTLEFT;
    if (rr) return HTRIGHT;
    if (tp) return HTTOP;
    if (b) return HTBOTTOM;
    return 0;
}

static UINT Action(HWND t, POINT p) {
    if (UINT e = EdgeHit(t, p)) return e;
    UINT ht = Hit(t, p);
    if (IsButton(ht) || (ht >= HTLEFT && ht <= HTBOTTOMRIGHT) || ht == HTCAPTION) return ht;
    return HTCLIENT;
}

static void Forward(HWND t, UINT msg, WPARAM wp, POINT p) {
    POINT c = p;
    ScreenToClient(t, &c);
    PostMessageW(t, msg, wp, PointLp(c));
}

static const int kMinW = 500, kMinH = 300;
static LONG IMin(LONG a, LONG b) { return a < b ? a : b; }
static LONG IMax(LONG a, LONG b) { return a > b ? a : b; }

static void MoveTarget(HWND t, RECT r) {
    SetWindowPos(t, nullptr, r.left, r.top, r.right - r.left, r.bottom - r.top,
                 SWP_NOZORDER | SWP_NOACTIVATE);
}

static void DragMove(HWND b) {
    Drag& d = g_drag;
    HWND t = TargetOf(b);
    POINT p = Cursor();
    int dx = p.x - d.start.x, dy = p.y - d.start.y;
    if (!d.moved && abs(dx) < 4 && abs(dy) < 4) return;
    d.moved = true;
    if (d.mode == HTCAPTION) {
        if (d.zoomed) {
            // Aus maximiert herausziehen: wiederherstellen und unter die Maus legen.
            int fullW = d.rect.right - d.rect.left;
            if (fullW < 1) fullW = 1;
            double frac = (double)(d.start.x - d.rect.left) / fullW;
            ShowWindow(t, SW_RESTORE);
            RECT r{};
            GetWindowRect(t, &r);
            int w = r.right - r.left, hgt = r.bottom - r.top;
            int left = p.x - (int)(frac * w);
            int off = d.start.y - d.rect.top;
            int top = p.y - (off < 20 ? off : 20);
            d.rect = RECT{left, top, left + w, top + hgt};
            d.start = p;
            d.zoomed = false;
            MoveTarget(t, d.rect);
            return;
        }
        RECT r{d.rect.left + dx, d.rect.top + dy, d.rect.right + dx, d.rect.bottom + dy};
        MoveTarget(t, r);
        return;
    }
    RECT r = d.rect;
    UINT m = d.mode;
    if (m == HTLEFT || m == HTTOPLEFT || m == HTBOTTOMLEFT) r.left = IMin(r.left + dx, r.right - kMinW);
    if (m == HTRIGHT || m == HTTOPRIGHT || m == HTBOTTOMRIGHT) r.right = IMax(r.right + dx, r.left + kMinW);
    if (m == HTTOP || m == HTTOPLEFT || m == HTTOPRIGHT) r.top = IMin(r.top + dy, r.bottom - kMinH);
    if (m == HTBOTTOM || m == HTBOTTOMLEFT || m == HTBOTTOMRIGHT) r.bottom = IMax(r.bottom + dy, r.top + kMinH);
    MoveTarget(t, r);
}

static LRESULT CALLBACK LayerProc(HWND b, UINT msg, WPARAM wp, LPARAM lp);

// Abdeckung: malt die Leistenfarbe, sonst wie die Klick-Ebene (Klicks gehen an Helium).
static LRESULT CALLBACK CoverProc(HWND b, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_ERASEBKGND) {
        RECT r;
        GetClientRect(b, &r);
        HBRUSH br = CreateSolidBrush(g_look.key);
        FillRect((HDC)wp, &r, br);
        DeleteObject(br);
        return 1;
    }
    return LayerProc(b, msg, wp, lp);
}

static LRESULT CALLBACK LayerProc(HWND b, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
        case WM_MOUSEACTIVATE:
            return MA_NOACTIVATE;
        case WM_PAINT: {
            PAINTSTRUCT ps;
            BeginPaint(b, &ps);
            EndPaint(b, &ps);
            return 0;
        }
        case WM_ERASEBKGND: {
            // Schwarz = für DWM durchsichtig; Tönung und Unschärfe zeichnet DWM darunter.
            RECT r;
            GetClientRect(b, &r);
            FillRect((HDC)wp, &r, (HBRUSH)GetStockObject(BLACK_BRUSH));
            return 1;
        }
        case WM_SETCURSOR: {
            UINT ht = g_drag.on ? g_drag.mode : EdgeHit(TargetOf(b), Cursor());
            LPCWSTR id = MAKEINTRESOURCEW(32512);
            if (ht == HTLEFT || ht == HTRIGHT) id = MAKEINTRESOURCEW(32644);
            else if (ht == HTTOP || ht == HTBOTTOM) id = MAKEINTRESOURCEW(32645);
            else if (ht == HTTOPLEFT || ht == HTBOTTOMRIGHT) id = MAKEINTRESOURCEW(32642);
            else if (ht == HTTOPRIGHT || ht == HTBOTTOMLEFT) id = MAKEINTRESOURCEW(32643);
            SetCursor(LoadCursorW(nullptr, id));
            return 1;
        }
        case WM_LBUTTONDOWN: {
            HWND t = TargetOf(b);
            POINT p = Cursor();
            UINT mode = Action(t, p);
            SetForegroundWindow(t);
            if (mode == HTCLIENT) {
                Forward(t, WM_LBUTTONDOWN, wp, p);
                g_fwd = true;
                SetCapture(b);
                return 0;
            }
            RECT r{};
            GetWindowRect(t, &r);
            g_drag = Drag{true, mode, p, r, IsZoomed(t) != FALSE, false};
            SetCapture(b);
            return 0;
        }
        case WM_MOUSEMOVE:
            if (g_drag.on) {
                if (!IsButton(g_drag.mode)) DragMove(b);
            } else {
                Forward(TargetOf(b), WM_MOUSEMOVE, wp, Cursor());
            }
            return 0;
        case WM_RBUTTONDOWN:
        case WM_RBUTTONUP:
        case WM_RBUTTONDBLCLK:
        case WM_MBUTTONDOWN:
        case WM_MBUTTONUP:
        case WM_XBUTTONDOWN:
        case WM_XBUTTONUP: {
            HWND t = TargetOf(b);
            if (msg == WM_RBUTTONDOWN || msg == WM_MBUTTONDOWN) SetForegroundWindow(t);
            Forward(t, msg, wp, Cursor());
            return 0;
        }
        case WM_MOUSEWHEEL:
        case WM_MOUSEHWHEEL:
            // Bildschirmkoordinaten: unverändert weitergeben.
            PostMessageW(TargetOf(b), msg, wp, lp);
            return 0;
        case WM_LBUTTONUP:
        case WM_CAPTURECHANGED: {
            if (g_fwd) {
                g_fwd = false;
                if (msg == WM_LBUTTONUP) {
                    ReleaseCapture();
                    Forward(TargetOf(b), WM_LBUTTONUP, wp, Cursor());
                }
                return 0;
            }
            Drag d = g_drag;
            g_drag.on = false;
            if (msg == WM_LBUTTONUP) ReleaseCapture();
            if (!d.on) return 0;
            HWND t = TargetOf(b);
            POINT p = Cursor();
            if (msg == WM_LBUTTONUP && IsButton(d.mode) && Hit(t, p) == d.mode) {
                WPARAM cmd = d.mode == HTMINBUTTON ? SC_MINIMIZE
                           : d.mode == HTMAXBUTTON ? (IsZoomed(t) ? SC_RESTORE : SC_MAXIMIZE)
                                                   : SC_CLOSE;
                PostMessageW(t, WM_SYSCOMMAND, cmd, 0);
            } else if (msg == WM_LBUTTONUP && d.mode == HTCAPTION && d.moved) {
                // Wie Windows: an den oberen Bildschirmrand gezogen = maximieren.
                MONITORINFO mi{}; mi.cbSize = sizeof(mi);
                GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mi);
                if (p.y <= mi.rcMonitor.top + 2) PostMessageW(t, WM_SYSCOMMAND, SC_MAXIMIZE, 0);
            }
            return 0;
        }
        case WM_LBUTTONDBLCLK: {
            HWND t = TargetOf(b);
            POINT p = Cursor();
            UINT a = Action(t, p);
            if (a == HTCAPTION) {
                PostMessageW(t, WM_SYSCOMMAND, IsZoomed(t) ? SC_RESTORE : SC_MAXIMIZE, 0);
            } else if (a == HTCLIENT) {
                Forward(t, WM_LBUTTONDBLCLK, wp, p);
                g_fwd = true;
                SetCapture(b);
            }
            return 0;
        }
    }
    return DefWindowProcW(b, msg, wp, lp);
}

// ------------------------------------------------------------------ Unterklasse für Helium

static LRESULT CALLBACK HeliumSubclassProc(HWND h, UINT msg, WPARAM wp, LPARAM lp,
                                           DWORD_PTR) {
    if (msg == g_msgCommand && g_msgCommand) {
        // Von Zenium: 0 = neu lesen, 1 = pausieren, 2 = fortsetzen. Gilt für alle Fenster.
        if (wp == 0) LoadLook();
        else if (wp == 1) g_paused = true;
        else if (wp == 2) g_paused = false;
        UpdateAll();
        return 1;
    }
    if (msg == g_msgInternal && g_msgInternal) {
        if (wp == 1) Update(h);
        else if (wp == 2) Cleanup(h);
        return 1;
    }
    switch (msg) {
        case WM_TIMER:
            if (wp == kOffTimer) {
                KillTimer(h, kOffTimer);
                auto it = g_state.find(h);
                if (it != g_state.end()) {
                    it->second.offTimer = false;
                    it->second.offNow = true;
                }
                Update(h);
                return 0;
            }
            break;
        case WM_NCDESTROY: {
            Cleanup(h);
            {
                std::lock_guard<std::mutex> lock(g_subMutex);
                g_subclassed.erase(h);
            }
            LRESULT r = DefSubclassProc(h, msg, wp, lp);
            WindhawkUtils::RemoveWindowSubclassFromAnyThread(h, HeliumSubclassProc);
            return r;
        }
        case WM_WINDOWPOSCHANGED:
        case WM_SHOWWINDOW:
        case WM_SIZE:
        case WM_SETTEXT:
        case WM_STYLECHANGED: {
            LRESULT r = DefSubclassProc(h, msg, wp, lp);
            Update(h);
            return r;
        }
    }
    return DefSubclassProc(h, msg, wp, lp);
}

static void Subclass(HWND h) {
    {
        std::lock_guard<std::mutex> lock(g_subMutex);
        if (g_subclassed.count(h)) return;
        g_subclassed.insert(h);
    }
    if (!WindhawkUtils::SetWindowSubclassFromAnyThread(h, HeliumSubclassProc, 0)) {
        std::lock_guard<std::mutex> lock(g_subMutex);
        g_subclassed.erase(h);
        return;
    }
    PostMessageW(h, g_msgInternal, 1, 0);
}

static bool IsCandidate(HWND h) {
    return h && IsTopLevel(h) && ClassIs(h, L"Chrome_WidgetWin_1");
}

using CreateWindowExW_t = decltype(&CreateWindowExW);
static CreateWindowExW_t CreateWindowExW_Orig = nullptr;

static HWND WINAPI CreateWindowExW_Hook(DWORD ex, LPCWSTR cls, LPCWSTR name, DWORD style,
                                        int x, int y, int w, int hgt, HWND parent, HMENU menu,
                                        HINSTANCE inst, LPVOID param) {
    HWND h = CreateWindowExW_Orig(ex, cls, name, style, x, y, w, hgt, parent, menu, inst, param);
    if (h && !parent && !g_unloading && IsCandidate(h)) Subclass(h);
    return h;
}

static BOOL CALLBACK EnumProc(HWND h, LPARAM) {
    DWORD pid = 0;
    GetWindowThreadProcessId(h, &pid);
    if (pid == GetCurrentProcessId() && IsCandidate(h)) Subclass(h);
    return TRUE;
}

// ------------------------------------------------------------------ Lebenszyklus

static bool PathHasHelium() {
    wchar_t path[MAX_PATH * 2];
    DWORD n = GetModuleFileNameW(nullptr, path, ARRAYSIZE(path));
    if (n == 0) return false;
    std::wstring p(path, n);
    for (auto& c : p) c = (wchar_t)towlower(c);
    return p.find(L"helium") != std::wstring::npos;
}

BOOL Wh_ModInit() {
    if (!PathHasHelium()) return FALSE;  // Google Chrome & Co. nicht anfassen

    LoadOwnSettings();
    std::wstring cmd = GetCommandLineW();
    size_t typePos = cmd.find(L"--type=");
    g_isBrowser = typePos == std::wstring::npos;
    bool gpu = cmd.find(L"--type=gpu-process") != std::wstring::npos;
    if (!g_isBrowser && !gpu) return FALSE;  // Renderer, Erweiterungen usw.: nichts zu tun

    // Startparameter: wirkt nur, wenn der Mod schon beim Start von Helium geladen ist
    // (Windhawk lädt Mods in neue Prozesse vor deren Hauptprogramm).
    // Nur wenn Glas gewünscht ist: ohne Glas soll Helium den schnellen Zeichenweg
    // (DirectComposition) behalten. Wird Glas später eingeschaltet, zeigt Zenium „neu starten“.
    LoadLook();
    if (g_addFlag && g_look.active &&
        cmd.find(L"--disable-direct-composition") == std::wstring::npos) {
        // Direkt hinter dem Programmpfad einfügen, nie hinten anhängen: Links aus anderen
        // Programmen starten Helium mit „--single-argument %1“, dann gilt alles danach als URL
        // (sonst öffnet z. B. „https://…%20--disable-direct-composition“).
        size_t end;
        if (!cmd.empty() && cmd[0] == L'"') {
            end = cmd.find(L'"', 1);
            end = end == std::wstring::npos ? cmd.size() : end + 1;
        } else {
            end = cmd.find_first_of(L" \t");
            if (end == std::wstring::npos) end = cmd.size();
        }
        g_cmdline = cmd.substr(0, end) + L" --disable-direct-composition" + cmd.substr(end);
        HMODULE kb = GetModuleHandleW(L"kernelbase.dll");
        void* target = kb ? (void*)GetProcAddress(kb, "GetCommandLineW") : nullptr;
        if (target) {
            Wh_SetFunctionHook(target, (void*)GetCommandLineW_Hook, (void**)&GetCommandLineW_Orig);
        }
    }
    if (!g_isBrowser) return TRUE;

    g_inst = GetModuleHandleW(nullptr);
    HMODULE self = nullptr;
    GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                           GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       (LPCWSTR)&LayerProc, &self);
    if (self) g_inst = self;
    WNDCLASSW wc{};
    wc.style = CS_DBLCLKS;
    wc.lpfnWndProc = LayerProc;
    wc.hInstance = g_inst;
    wc.lpszClassName = kLayerClass;
    wc.hCursor = LoadCursorW(nullptr, MAKEINTRESOURCEW(32512));
    RegisterClassW(&wc);
    WNDCLASSW wc2 = wc;
    wc2.lpfnWndProc = CoverProc;
    wc2.lpszClassName = kCoverClass;
    RegisterClassW(&wc2);

    g_msgCommand = RegisterWindowMessageW(L"ZeniumGlass.Command");
    g_msgInternal = RegisterWindowMessageW(L"ZeniumGlass.Internal");
    LoadLook();

    WindhawkUtils::SetFunctionHook(CreateWindowExW, CreateWindowExW_Hook, &CreateWindowExW_Orig);
    WindhawkUtils::SetFunctionHook(RegisterDragDrop, RegisterDragDrop_Hook, &RegisterDragDrop_Orig);
    WindhawkUtils::SetFunctionHook(RevokeDragDrop, RevokeDragDrop_Hook, &RevokeDragDrop_Orig);
    WindhawkUtils::SetFunctionHook(WindowFromPoint, WindowFromPoint_Hook, &WindowFromPoint_Orig);
    return TRUE;
}

void Wh_ModAfterInit() {
    if (!g_isBrowser) return;
    // Mod wurde nachträglich geladen: vorhandene Helium-Fenster übernehmen.
    EnumWindows(EnumProc, 0);
}

void Wh_ModBeforeUninit() {
    if (!g_isBrowser) return;
    g_unloading = true;
    std::vector<HWND> wins;
    {
        std::lock_guard<std::mutex> lock(g_subMutex);
        wins.assign(g_subclassed.begin(), g_subclassed.end());
    }
    for (HWND h : wins) {
        // Aufräumen im UI-Thread des Fensters (Ebenen gehören diesem Thread).
        DWORD_PTR res = 0;
        SendMessageTimeoutW(h, g_msgInternal, 2, 0, SMTO_ABORTIFHUNG, 2000, &res);
        WindhawkUtils::RemoveWindowSubclassFromAnyThread(h, HeliumSubclassProc);
    }
}

void Wh_ModUninit() {
    if (g_isBrowser && g_inst) {
        UnregisterClassW(kLayerClass, g_inst);
        UnregisterClassW(kCoverClass, g_inst);
    }
}

void Wh_ModSettingsChanged() {
    LoadOwnSettings();
    if (!g_isBrowser) return;
    std::vector<HWND> wins;
    {
        std::lock_guard<std::mutex> lock(g_subMutex);
        wins.assign(g_subclassed.begin(), g_subclassed.end());
    }
    // Einmal pro Thread reicht (UpdateAll erfasst alle Fenster des Threads).
    if (!wins.empty()) PostMessageW(wins.front(), g_msgCommand, 0, 0);
}
