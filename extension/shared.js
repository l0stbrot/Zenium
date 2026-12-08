// Gemeinsame Helfer für Hintergrund-Skript, Popup, Optionen und Startseite.

import { initLang, getLang } from './i18n.js';

// ================================================================ Kategorien (Sortierung)

export const CATEGORY_COLORS = ['blue', 'green', 'purple', 'orange', 'cyan', 'pink', 'yellow', 'red', 'grey'];

// Format: "Kategorie: regel1, regel2, ..."  (eine Kategorie pro Zeile, Reihenfolge = Sortierreihenfolge)
// Regeln: domain.tld (inkl. Subdomains), sub.domain.tld, domain.tld/pfad, *.edu, oder "schema://" für Browser-Seiten.
// Bei mehreren Treffern gewinnt die spezifischste (längste) Regel. Zeilen mit # sind Kommentare.
export const DEFAULT_CATEGORIES_DE = `KI: claude.ai, anthropic.com, chatgpt.com, openai.com, gemini.google.com, perplexity.ai, mistral.ai, huggingface.co
IT & Admin: intune.microsoft.com, entra.microsoft.com, portal.azure.com, admin.microsoft.com, admin.exchange.microsoft.com, security.microsoft.com, learn.microsoft.com, serverfault.com, superuser.com
Entwicklung: github.com, gitlab.com, stackoverflow.com, developer.mozilla.org, npmjs.com, codepen.io, localhost, 127.0.0.1
Büro & Mail: mail.google.com, docs.google.com, drive.google.com, calendar.google.com, outlook.office.com, outlook.live.com, office.com, onedrive.live.com, notion.so
Social: tiktok.com, instagram.com, facebook.com, x.com, twitter.com, reddit.com, linkedin.com, discord.com, threads.net, web.whatsapp.com, telegram.org
Medien: youtube.com, twitch.tv, spotify.com, netflix.com, soundcloud.com, primevideo.com, disneyplus.com
Shopping: amazon.de, amazon.com, ebay.de, ebay.com, kleinanzeigen.de, aliexpress.com, idealo.de, mediamarkt.de, notebooksbilliger.de
Nachrichten: spiegel.de, tagesschau.de, zeit.de, heise.de, golem.de, computerbase.de, bbc.com
Browser: helium://, chrome://, chrome-extension://, about:`;

export const DEFAULT_CATEGORIES_EN = `AI: claude.ai, anthropic.com, chatgpt.com, openai.com, gemini.google.com, perplexity.ai, mistral.ai, huggingface.co
IT & Admin: learn.microsoft.com, portal.azure.com, admin.microsoft.com, serverfault.com, superuser.com
Development: github.com, gitlab.com, stackoverflow.com, developer.mozilla.org, npmjs.com, codepen.io, localhost, 127.0.0.1
Office & Mail: mail.google.com, docs.google.com, drive.google.com, calendar.google.com, outlook.office.com, outlook.live.com, office.com, onedrive.live.com, notion.so
Social: tiktok.com, instagram.com, facebook.com, x.com, twitter.com, reddit.com, linkedin.com, discord.com, threads.net, web.whatsapp.com, telegram.org
Media: youtube.com, twitch.tv, spotify.com, netflix.com, soundcloud.com, primevideo.com, disneyplus.com
Shopping: amazon.com, amazon.co.uk, ebay.com, etsy.com, aliexpress.com, walmart.com, bestbuy.com
News: bbc.com, theguardian.com, nytimes.com, reuters.com, theverge.com, arstechnica.com, techcrunch.com, news.ycombinator.com
Browser: helium://, chrome://, chrome-extension://, about:`;

export const defaultCategories = (lang = getLang()) => (lang === 'de' ? DEFAULT_CATEGORIES_DE : DEFAULT_CATEGORIES_EN);


// ================================================================ Schriften & Suche

export const FONT_PRESETS = {
  system: {
    label: 'System-UI (wie die Browser-Oberfläche)',
    css: 'system-ui, -apple-system, "Segoe UI Variable Text", "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif'
  },
  segoe: {
    label: 'Segoe UI Variable',
    css: '"Segoe UI Variable Display", "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif'
  },
  inter: { label: 'Inter', css: 'Inter, "Inter Variable", system-ui, sans-serif' },
  rounded: {
    label: 'Abgerundet',
    css: 'ui-rounded, "SF Pro Rounded", Nunito, "Varela Round", "Segoe UI Variable Display", system-ui, sans-serif'
  },
  mono: { label: 'Monospace', css: 'ui-monospace, "Cascadia Mono", "Cascadia Code", Consolas, "SF Mono", Menlo, monospace' },
  serif: { label: 'Serif', css: 'ui-serif, Georgia, "Times New Roman", serif' },
  custom: { label: 'Eigene Schrift (Name eingeben) …', css: '' }
};

export function fontCss(cfg) {
  if (cfg.fontPreset === 'inherit') return 'var(--font)';
  if (cfg.fontPreset === 'custom') {
    const name = String(cfg.customFont || '').replace(/["\\;{}]/g, '').trim();
    if (name) return `"${name}", ${FONT_PRESETS.system.css}`;
  }
  return (FONT_PRESETS[cfg.fontPreset] || FONT_PRESETS.system).css || FONT_PRESETS.system.css;
}

export const SEARCH_ENGINES = {
  default: { label: 'Standardsuche des Browsers', url: null },
  google: { label: 'Google', url: 'https://www.google.com/search?q=%s' },
  duckduckgo: { label: 'DuckDuckGo', url: 'https://duckduckgo.com/?q=%s' },
  bing: { label: 'Bing', url: 'https://www.bing.com/search?q=%s' },
  ecosia: { label: 'Ecosia', url: 'https://www.ecosia.org/search?q=%s' },
  startpage: { label: 'Startpage', url: 'https://www.startpage.com/sp/search?query=%s' },
  brave: { label: 'Brave Search', url: 'https://search.brave.com/search?q=%s' },
  perplexity: { label: 'Perplexity', url: 'https://www.perplexity.ai/search?q=%s' },
  custom: { label: 'Eigene Such-URL …', url: null }
};

export const WIDGET_LABELS = {
  clock: 'Uhr',
  greeting: 'Begrüßung',
  search: 'Suche',
  bookmarks: 'Lesezeichenleiste',
  links: 'Schnellzugriff',
  recent: 'Letzte Suchen',
  notes: 'Notizen'
};

// ================================================================ Standardwerte

export const DEFAULT_SETTINGS = {
  // Funktionen des Tab-Managers, jeweils einzeln schaltbar
  features: {
    pinnedReset: true,        // gepinnte Tabs beim Schließen auf Start-URL zurücksetzen
    pinnedStartupReset: true, // beim Browserstart alle gepinnten Tabs auf ihre Start-URL zurücksetzen
    sort: true,        // Tabs nach Kategorie/Name sortieren
    groups: false,     // zusätzlich: je Kategorie eine Tab-Gruppe bilden
    pip: true,         // Bild-in-Bild per Tastenkürzel, Popup und Rechtsklick
    pipAuto: false     // Bild-in-Bild beim Tabwechsel automatisch (braucht Zugriff auf alle Seiten)
  },
  sort: {
    mode: 'category-name', // category-name | name | category
    auto: false,
    delayMs: 1500,
    minGroupSize: 2,
    fallbackName: 'Other',
    categories: DEFAULT_CATEGORIES_EN
  },

  // Startseite: allgemeine Darstellung
  page: {
    scheme: 'auto',        // auto | light | dark
    textAuto: true,
    textColor: '#ffffff',
    accent: '#4cc2ff',     // Windows-Standardakzent (wie Zenium im Dunkelmodus)
    fontPreset: 'segoe',
    customFont: '',
    surface: 'glass',      // glass | solid | none  (Hinterlegung von Suchfeld, Leiste, Kacheln …)
    surfaceOpacity: 55,
    surfaceBlur: 18,       // Unschärfe der Glas-Hinterlegung in px
    menuOpacity: 100,      // Deckkraft von Menüs, Vorschlägen, Werkzeugleiste und Anpassen-Panel
    radius: 8,
    textShadow: false,
    padding: 24,
    editButton: 'hover',   // hover | always | hidden
    snap: true,
    avoidOverlap: true,   // Elemente überlappen sich nie: bei zu kleinem Fenster werden sie kleiner
    overlapPush: false    // optional: zusätzlich auseinanderschieben (ausweichen), bevor verkleinert wird
  },

  // Startseite: Hintergrund
  background: {
    type: 'auto',          // auto | color | gradient | image | url | glass
    color: '#1b1d23',
    color2: '#3b2f63',
    angle: 135,
    url: '',
    fit: 'cover',          // cover | contain | center | tile
    blur: 0,
    dim: 0,
    // glass: Seite wird exakt in der Leistenfarbe gefüllt. Nur mit Zenium (Farbschlüssel) wirklich durchsichtig.
    key: '#1e2020'
  },

  // Startseite: Elemente. x/y = Position in % (0 = links/oben, 100 = rechts/unten)
  // opacity = Deckkraft des ganzen Elements; ownSurface/surfaceOpacity = eigene Deckkraft der Hinterlegung.
  widgets: {
    clock: {
      enabled: true, x: 50, y: 30,
      show24h: true, showSeconds: false,
      dateMode: 'long',    // off | long | full | short | numeric
      locale: 'auto',
      fontPreset: 'inherit', customFont: '',
      size: 120, weight: 300, letterSpacing: 0,
      colorAuto: true, color: '#ffffff', opacity: 100
    },
    greeting: {
      enabled: false, x: 50, y: 10, scale: 100, opacity: 100,
      name: '', template: '{greeting}, {name}'
    },
    search: {
      enabled: true, x: 50, y: 52, scale: 100,
      opacity: 100, ownSurface: false, surfaceOpacity: 55,
      width: 560,
      engine: 'default', customUrl: '',
      placeholder: 'Search or enter address',
      newTab: false, directUrl: true, suggestBookmarks: true, autofocus: true,
      remember: true,       // Suchbegriffe für „Letzte Suchen“ merken
      showRecent: true,     // letzte Suchen unter dem Suchfeld anzeigen
      recentSource: 'searches', // searches | visited | mixed (was unter dem Suchfeld und in den Vorschlägen erscheint)
      recentPerDomain: true,    // besuchte Seiten: nur eine je Domain
      recentCount: 5,
      suggestRecent: true,  // beim Tippen passende letzte Suchen vorschlagen
      suggestOwn: false,    // eigene Deckkraft für das Vorschlagsfenster
      suggestOpacity: 60
    },
    bookmarks: {
      enabled: true, dock: 'top', x: 50, y: 0, scale: 100, maxWidth: 80,
      opacity: 100, ownSurface: false, surfaceOpacity: 55,
      folderId: '',
      display: 'both',     // both | icons | text
      align: 'start',      // start | center
      barBackground: true,
      newTab: false
    },
    links: {
      enabled: true, x: 50, y: 76, scale: 100,
      opacity: 100, ownSurface: false, surfaceOpacity: 55,
      source: 'top',       // top | custom
      items: [],
      hidden: [],
      count: 8, columns: 8,
      shape: 'rounded',    // rounded | circle
      showTitles: true,
      newTab: false
    },
    recent: {
      enabled: true, x: 0, y: 50, scale: 100,
      opacity: 100, ownSurface: false, surfaceOpacity: 55,
      source: 'page',          // page | all (Startseite + Browserverlauf) | visited (zuletzt besuchte Webseiten)
      perDomain: false,        // bei visited: nur eine Seite je Domain
      style: 'tiles',          // tiles (wie Schnellzugriff) | list
      orientation: 'vertical', // horizontal | vertical
      fit: 'manual',           // manual (Spalten/Zeilen) | auto (an Rahmengröße anpassen)
      count: 6,
      cols: 1, rows: 6,
      width: 420, height: 300, // Rahmengröße bei fit=auto (px bei 100 %)
      shape: 'rounded',
      newTab: false
    },
    notes: {
      enabled: false, x: 100, y: 62, scale: 100,
      opacity: 100, ownSurface: false, surfaceOpacity: 55,
      width: 300, height: 200
    }
  }
};

// ================================================================ Einstellungen laden/speichern

const isObj = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);
export const clone = (v) => JSON.parse(JSON.stringify(v));

// Übernimmt nur Schlüssel, die es in den Standardwerten gibt, und nur mit passendem Typ.
function deepMerge(base, over) {
  if (Array.isArray(base)) return Array.isArray(over) ? clone(over) : clone(base);
  if (isObj(base)) {
    const out = {};
    for (const k of Object.keys(base)) out[k] = deepMerge(base[k], isObj(over) ? over[k] : undefined);
    return out;
  }
  if (over === undefined || over === null) return base;
  return typeof over === typeof base ? over : base;
}

// Einstellungen aus Version 1.0 (nur Uhr) übernehmen
function migrate(stored) {
  if (!isObj(stored)) return {};
  const s = clone(stored);
  if (isObj(s.clock) && !(isObj(s.widgets) && isObj(s.widgets.clock))) {
    const c = s.clock;
    s.widgets = isObj(s.widgets) ? s.widgets : {};
    s.widgets.clock = {
      enabled: !(isObj(s.features) && s.features.clock === false),
      x: c.posX, y: c.posY,
      show24h: c.show24h, showSeconds: c.showSeconds,
      dateMode: c.showDate === false ? 'off' : 'long',
      locale: c.locale, fontPreset: c.fontPreset, customFont: c.customFont,
      size: c.size, weight: c.weight, letterSpacing: c.letterSpacing,
      colorAuto: c.colorAuto, color: c.color, opacity: c.opacity
    };
    if (c.bg === 'custom' && c.bgColor && !isObj(s.background)) s.background = { type: 'color', color: c.bgColor };
  }
  delete s.clock;
  return s;
}

// ---------------------------------------------------------------- Zenium-Optik

/** Text auf Akzentfläche: schwarz bei hellem Akzent, sonst weiß (wie Zenium). */
export function onAccent(hex) {
  const m = /^#?([0-9a-f]{6})$/i.exec(String(hex || '').trim());
  if (!m) return '#ffffff';
  const n = parseInt(m[1], 16);
  const lin = (v) => v / 255;
  const lum = 0.2126 * lin((n >> 16) & 255) + 0.7152 * lin((n >> 8) & 255) + 0.0722 * lin(n & 255);
  return lum > 0.55 ? '#000000' : '#ffffff';
}

/** Akzentfarbe der Startseite auch in Popup und Optionsseite verwenden. */
export function applyAccent(hex, el = document.documentElement) {
  if (!/^#[0-9a-f]{6}$/i.test(String(hex || ''))) return;
  el.style.setProperty('--accent', hex);
  el.style.setProperty('--on-accent', onAccent(hex));
}

/** Werte, mit denen die Startseite wie Zenium aussieht (Knopf im Anpassen-Panel). */
export function zeniumLook(dark) {
  return {
    'page.accent': dark ? '#4cc2ff' : '#005fb8',
    'page.fontPreset': 'segoe',
    'page.radius': 8,
    'page.surface': 'glass',
    'page.surfaceOpacity': 60,
    'page.surfaceBlur': 30,
    'page.menuOpacity': 100
  };
}

// Textwerte, die je Sprache einen anderen Standard haben (Pfad -> Wert)
const langDefaults = (lang) =>
  lang === 'de'
    ? {
        'sort.fallbackName': 'Sonstiges',
        'sort.categories': DEFAULT_CATEGORIES_DE,
        'widgets.greeting.template': '{gruss}, {name}',
        'widgets.search.placeholder': 'Suchen oder Adresse eingeben'
      }
    : {
        'sort.fallbackName': 'Other',
        'sort.categories': DEFAULT_CATEGORIES_EN,
        'widgets.greeting.template': '{greeting}, {name}',
        'widgets.search.placeholder': 'Search or enter address'
      };

/** Standardeinstellungen in der gewählten Sprache. */
export function defaultSettings(lang = getLang()) {
  const d = clone(DEFAULT_SETTINGS);
  for (const [path, value] of Object.entries(langDefaults(lang))) setPath(d, path, value);
  return d;
}

export function mergeSettings(stored) {
  return deepMerge(defaultSettings(), migrate(stored));
}

export async function getSettings() {
  await initLang();
  const { settings } = await chrome.storage.local.get('settings');
  return mergeSettings(settings);
}

export async function saveSettings(settings) {
  await initLang();
  return chrome.storage.local.set({ settings });
}

/** Sprache wechseln. Texte, die noch dem Standard der alten Sprache entsprechen, wechseln mit. */
export async function setLanguage(next) {
  await initLang();
  const cur = getLang();
  if (next === cur) return;
  const { settings } = await chrome.storage.local.get('settings');
  if (settings) {
    const oldD = langDefaults(cur);
    const newD = langDefaults(next);
    for (const path of Object.keys(oldD)) if (getPath(settings, path) === oldD[path]) setPath(settings, path, newD[path]);
    await chrome.storage.local.set({ settings });
  }
  await chrome.storage.local.set({ lang: next });
}

export async function patchSettings(section, patch) {
  const current = await getSettings();
  current[section] = { ...current[section], ...patch };
  await saveSettings(current);
  return current;
}

export function getPath(obj, path) {
  return path.split('.').reduce((o, k) => (o == null ? undefined : o[k]), obj);
}

export function setPath(obj, path, value) {
  const keys = path.split('.');
  let o = obj;
  for (let i = 0; i < keys.length - 1; i++) {
    if (!isObj(o[keys[i]])) o[keys[i]] = {};
    o = o[keys[i]];
  }
  o[keys[keys.length - 1]] = value;
}

// ================================================================ Kategorien zuordnen

export function parseCategories(text) {
  const cats = [];
  for (const raw of String(text || '').split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    const i = line.indexOf(':');
    if (i < 1) continue;
    const name = line.slice(0, i).trim();
    if (!name) continue;
    const rules = line
      .slice(i + 1)
      .split(/[,;\s]+/)
      .map((r) => r.trim().toLowerCase())
      .filter(Boolean);
    const existing = cats.find((c) => c.name.toLowerCase() === name.toLowerCase());
    if (existing) {
      existing.rules.push(...rules);
    } else {
      cats.push({ name, rules, color: CATEGORY_COLORS[cats.length % CATEGORY_COLORS.length] });
    }
  }
  return cats;
}

function safeUrl(urlString) {
  try {
    return new URL(urlString);
  } catch {
    return null;
  }
}

// Liefert die Spezifität (Länge der Regel) bei Treffer, sonst -1.
function matchRule(rule, urlString, url) {
  if (rule.endsWith('://') || rule.endsWith(':')) {
    return urlString.toLowerCase().startsWith(rule) ? rule.length : -1;
  }
  if (!url || (url.protocol !== 'http:' && url.protocol !== 'https:')) return -1;
  const clean = rule.replace(/^\*?\./, '');
  const slash = clean.indexOf('/');
  const hostRule = slash < 0 ? clean : clean.slice(0, slash);
  const pathRule = slash < 0 ? '' : clean.slice(slash);
  const host = url.hostname.toLowerCase().replace(/^www\./, '');
  const hostOk = host === hostRule || host.endsWith('.' + hostRule);
  if (!hostOk) return -1;
  if (pathRule && !url.pathname.toLowerCase().startsWith(pathRule)) return -1;
  return rule.length;
}

// Gibt den Index der passenden Kategorie zurück; cats.length = Fallback ("Sonstiges").
export function categorize(urlString, cats) {
  const url = safeUrl(urlString);
  let best = -1;
  let bestScore = -1;
  for (let i = 0; i < cats.length; i++) {
    for (const rule of cats[i].rules) {
      const score = matchRule(rule, urlString || '', url);
      if (score > bestScore) {
        bestScore = score;
        best = i;
      }
    }
  }
  return best < 0 ? cats.length : best;
}

const MULTI_PART_SUFFIXES = new Set([
  'co.uk', 'org.uk', 'ac.uk', 'gov.uk', 'com.au', 'net.au', 'org.au', 'co.jp', 'co.nz',
  'co.za', 'com.br', 'com.tr', 'com.mx', 'co.in', 'com.cn', 'com.tw', 'com.hk', 'co.kr'
]);

// "mail.google.com" -> "google", "bbc.co.uk" -> "bbc"
export function siteName(urlString) {
  const url = safeUrl(urlString);
  if (!url) return String(urlString || '').toLowerCase();
  if (url.protocol !== 'http:' && url.protocol !== 'https:') {
    return `${url.protocol.replace(':', '')} ${url.host}`.trim().toLowerCase();
  }
  const host = url.hostname.toLowerCase().replace(/^www\./, '');
  if (!host.includes('.') || host.includes(':') || /^\d+(\.\d+){3}$/.test(host)) return host;
  const labels = host.split('.');
  if (labels.length >= 3 && MULTI_PART_SUFFIXES.has(labels.slice(-2).join('.'))) {
    return labels[labels.length - 3];
  }
  return labels[labels.length - 2];
}

export function categoryName(index, cats, fallbackName) {
  return index >= 0 && index < cats.length ? cats[index].name : fallbackName || (getLang() === 'de' ? 'Sonstiges' : 'Other');
}
