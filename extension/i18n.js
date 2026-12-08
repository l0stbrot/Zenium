// Sprache der Erweiterung. Quelltexte sind Deutsch; für Englisch übersetzt dieses Modul sie
// (Wörterbuch in i18n-en.js). Deutsch bleibt damit unverändert, Englisch ist der Standard bei
// Neuinstallation. In Seiten (Popup, Optionen, Startseite) übersetzt ein MutationObserver Texte,
// title/aria-label/placeholder-Attribute und später eingefügte Elemente automatisch; im
// Service Worker und für Texte außerhalb des DOM dient t().

import { EXACT, PATTERNS, HTML } from './i18n-en.js';

export const LANGS = { en: 'English', de: 'Deutsch' };
export const START_MARK = '⁣⁠'; // unsichtbar am Titel der Startseite (Zenium erkennt sie daran)

let lang = 'en';
export const getLang = () => lang;
/** Für den Service Worker: neue Sprache übernehmen, ohne neu zu laden. */
export const applyLang = (l) => {
  if (l === 'en' || l === 'de') lang = l;
};

const norm = (s) => s.replace(/\s+/g, ' ').trim();
const exact = new Map(Object.entries(EXACT));
const html = new Map(Object.entries(HTML));
const patterns = PATTERNS.map(([src, tpl]) => [new RegExp(src), tpl]);

/** Deutschen Text in die aktuelle Sprache übersetzen (unbekannte Texte bleiben unverändert). */
export function t(s, patternsOnly = false) {
  if (lang !== 'en' || typeof s !== 'string') return s;
  const core = norm(s);
  if (!core) return s;
  let out = patternsOnly ? undefined : exact.get(core);
  if (out === undefined) {
    for (const [re, tpl] of patterns) {
      const m = re.exec(core);
      if (m) {
        out = tpl.replace(/\{(\d)\}/g, (_, i) => m[Number(i) + 1]);
        break;
      }
    }
  }
  if (out === undefined) return s;
  return s.match(/^\s*/)[0] + out + s.match(/\s*$/)[0];
}

// ---------------------------------------------------------------- DOM

const ATTRS = ['title', 'aria-label', 'placeholder'];
// Nutzerinhalte (Lesezeichen, Suchbegriffe, Notizen …) werden nie übersetzt.
const SKIP =
  'script, style, textarea, [contenteditable], [data-u], .bm-label, .tile-title, .rchip-text, .sg-title, .ritem-text, .pin-title, .pin-sub, .clock, .greeting, .menu-item:not(.menu-all) > span';

function trText(node) {
  const p = node.parentElement;
  if (!p || p.closest(SKIP)) return;
  const v = node.nodeValue;
  const r = t(v);
  if (r !== v) node.nodeValue = r;
}

// An Nutzerinhalten (Lesezeichen, Kacheln …) nur Satzmuster wie "… entfernen" anwenden, nie ganze Texte
const USER_ATTR = '.bm-item, .tile, .ritem, .rchip, .menu-item:not(.menu-all)';

function trAttrs(el) {
  if (el.closest && el.closest('[data-u]')) return;
  const only = el.matches(USER_ATTR);
  for (const a of ATTRS) {
    const v = el.getAttribute(a);
    if (v) {
      const r = t(v, only);
      if (r !== v) el.setAttribute(a, r);
    }
  }
}

function trTree(root) {
  if (root.nodeType === 3) return trText(root);
  if (root.nodeType !== 1 && root.nodeType !== 9) return;
  const scope = root.nodeType === 9 ? root.documentElement : root;
  // Absätze mit eingebetteten <code>-Teilen werden als Ganzes übersetzt
  for (const code of scope.querySelectorAll('code')) {
    const p = code.parentElement;
    if (p && !p.closest('[data-u]')) {
      const r = html.get(norm(p.innerHTML));
      if (r !== undefined) p.innerHTML = r;
    }
  }
  if (scope.nodeType === 1) trAttrs(scope);
  for (const el of scope.querySelectorAll('[title], [aria-label], [placeholder]')) trAttrs(el);
  const walker = document.createTreeWalker(scope, NodeFilter.SHOW_TEXT);
  const texts = [];
  while (walker.nextNode()) texts.push(walker.currentNode);
  for (const n of texts) trText(n);
}

function startObserver() {
  trTree(document);
  new MutationObserver((list) => {
    for (const m of list) {
      if (m.type === 'childList') m.addedNodes.forEach((n) => trTree(n));
      else if (m.type === 'characterData') trText(m.target);
      else if (m.type === 'attributes') trAttrs(m.target);
    }
  }).observe(document, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ATTRS });
}

function fixTitle() {
  const raw = document.title;
  const marked = raw.endsWith(START_MARK);
  const base = marked ? raw.slice(0, -START_MARK.length) : raw;
  let next = base;
  if (marked) next = lang === 'de' ? 'Neuer Tab' : 'New Tab'; // Startseite: Titel je Sprache
  else next = t(base);
  document.title = next + (marked ? START_MARK : '');
}

// ---------------------------------------------------------------- Start

let ready = null;

/** Sprache laden. Neuinstallation: Englisch. Vorhandene Einstellungen ohne Sprachwahl: Deutsch (wie bisher). */
export function initLang() {
  if (!ready) {
    ready = (async () => {
      const st = await chrome.storage.local.get(['lang', 'settings']);
      let l = st.lang;
      if (l !== 'en' && l !== 'de') {
        l = st.settings ? 'de' : 'en';
        await chrome.storage.local.set({ lang: l });
      }
      lang = l;
      if (typeof document !== 'undefined') {
        try {
          localStorage.setItem('lang', l);
        } catch {
          /* kein Speicher */
        }
        document.documentElement.lang = l;
        fixTitle();
        if (l === 'en') startObserver();
        document.documentElement.classList.remove('i18n-wait');
        chrome.storage.onChanged.addListener((changes, area) => {
          if (area === 'local' && changes.lang && changes.lang.newValue !== lang) location.reload();
        });
      }
      return l;
    })().catch((e) => {
      if (typeof document !== 'undefined') document.documentElement.classList.remove('i18n-wait');
      throw e;
    });
  }
  return ready;
}
