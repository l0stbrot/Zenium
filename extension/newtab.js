// Startseite: rendert Hintergrund und Elemente, Bearbeiten-Modus mit Drag & Drop.

import { getSettings, mergeSettings, defaultSettings, DEFAULT_SETTINGS, SEARCH_ENGINES, fontCss, setPath, onAccent } from './shared.js';
import { t as tx, getLang } from './i18n.js';
import { WIDGETS, WIDGET_ORDER, h, icon, clamp, closeMenus, menusOpen } from './widgets.js';
import { createPanel } from './panel.js';
import {
  recordSearch,
  dismissSearch,
  dismissPage,
  clearSearches,
  loadRecent,
  loadVisited,
  onePerDomain,
  parseSearchUrl,
  hasHistoryPermission
} from './recent.js';

const $ = (id) => document.getElementById(id);
const root = document.documentElement;
const areaEl = $('area');
const dockTop = $('dock-top');
const dockBottom = $('dock-bottom');
const bgEl = $('bg');
const dimEl = $('bg-dim');
const editBtn = $('edit-btn');
const toolbar = $('toolbar');
const panelEl = $('panel');
const guideV = $('guide-v');
const guideH = $('guide-h');
const darkMq = matchMedia('(prefers-color-scheme: dark)');

const state = {
  settings: null,
  els: {},
  editing: false,
  selected: null,
  bm: { tree: null, byId: new Map(), barId: null, folders: [], version: 0 },
  topSites: [],
  topVersion: 0,
  recent: [],
  visited: [],
  recentVersion: 0,
  notes: '',
  bgImage: '',
  tabId: null,
  initial: true
};

let panel = null;
let saveTimer = null;
let savePending = false;
let notesTimer = null;
let lastBoot = '';

// ================================================================ Öffnen & Suchen

async function currentTabId() {
  if (state.tabId == null) {
    try {
      const t = await chrome.tabs.getCurrent();
      state.tabId = t ? t.id : null;
    } catch {
      state.tabId = null;
    }
  }
  return state.tabId;
}

async function openUrl(url, { newTab = false, background = false } = {}) {
  if (!url || /^javascript:/i.test(url)) return;
  if (newTab) {
    await chrome.tabs.create({ url, active: !background });
    return;
  }
  const id = await currentTabId();
  if (id != null) await chrome.tabs.update(id, { url });
  else location.href = url;
}

function asUrl(q) {
  if (/\s/.test(q)) return null;
  if (/^[a-z][a-z0-9+.-]*:\/\//i.test(q) || /^(about|data|mailto):/i.test(q)) return q;
  if (/^(localhost|\d{1,3}(\.\d{1,3}){3})(:\d+)?(\/.*)?$/i.test(q)) return 'http://' + q;
  if (/^([a-z0-9-]+\.)+[a-z]{2,24}(:\d+)?([/?#].*)?$/i.test(q)) return 'https://' + q;
  return null;
}

async function remember(q, url) {
  if (!state.settings.widgets.search.remember) return;
  try {
    await recordSearch(q, url);
  } catch {
    /* Merken ist optional */
  }
}

async function runSearch(q, cfg, newTab, background = false) {
  if (cfg.directUrl) {
    const u = asUrl(q);
    if (u) return openUrl(u, { newTab, background });
  }
  if (cfg.engine === 'default' && chrome.search && chrome.search.query) {
    await remember(q, null);
    return chrome.search.query({ text: q, disposition: newTab ? (background ? 'NEW_BACKGROUND_TAB' : 'NEW_TAB') : 'CURRENT_TAB' });
  }
  let tpl = cfg.engine === 'custom' ? String(cfg.customUrl || '').trim() : (SEARCH_ENGINES[cfg.engine] || {}).url;
  if (!tpl) tpl = SEARCH_ENGINES.google.url;
  const enc = encodeURIComponent(q);
  const url = tpl.includes('%s') ? tpl.split('%s').join(enc) : tpl + enc;
  await remember(q, url);
  return openUrl(url, { newTab, background });
}

// Eine letzte Suche erneut ausführen: mit gespeicherter URL genau diese Suche, sonst über das Suchfeld.
// Besuchte Webseiten werden einfach geöffnet.
async function runRecent(r, { newTab = false, background = false } = {}) {
  if (r.kind === 'page') return openUrl(r.url, { newTab, background });
  if (r.url) {
    await remember(r.q, r.url);
    return openUrl(r.url, { newTab, background });
  }
  return runSearch(r.q, { ...state.settings.widgets.search, directUrl: false }, newTab, background);
}

// ================================================================ Letzte Suchen

// Besuchte Seiten werden nur gelesen, wenn die Leiste oder das Suchfeld sie anzeigt.
function needsVisited(st) {
  const r = st.widgets.recent;
  const q = st.widgets.search;
  return (r.enabled && r.source === 'visited') || (q.enabled && (q.showRecent || q.suggestRecent) && q.recentSource !== 'searches');
}
const visitedSig = (st) =>
  JSON.stringify([needsVisited(st), st.widgets.recent.source]);

// Besuchte Seiten für die Leiste
function visitedForBar() {
  return state.settings.widgets.recent.perDomain ? onePerDomain(state.visited) : state.visited;
}

// Einträge unter dem Suchfeld und in den Vorschlägen: Suchen, besuchte Seiten oder beides gemischt
// forSuggest: Vorschläge durchsuchen alle besuchten Seiten, nicht nur eine je Domain.
function searchRecentList(forSuggest = false) {
  const q = state.settings.widgets.search;
  if (q.recentSource === 'searches') return state.recent;
  let pages = q.recentPerDomain && !forSuggest ? onePerDomain(state.visited) : state.visited;
  if (q.recentSource === 'visited') return pages;
  // Gemischt: Ergebnisseiten von Suchmaschinen weglassen, die Suche selbst steht ja schon in der Liste.
  // Dazu zählt auch die im Suchfeld eingestellte (ggf. eigene) Suchmaschine.
  const tpl = q.engine === 'custom' ? String(q.customUrl || '').trim() : (SEARCH_ENGINES[q.engine] || {}).url || '';
  const prefix = tpl.includes('%s') ? tpl.split('%s')[0] : '';
  const known = new Set(state.recent.map((r) => r.url).filter(Boolean));
  pages = pages.filter((p) => !parseSearchUrl(p.url) && !known.has(p.url) && !(prefix && p.url.startsWith(prefix)));
  return [...state.recent, ...pages].sort((a, b) => b.t - a.t);
}

let recentLoading = null;
async function reloadRecent() {
  if (recentLoading) return recentLoading;
  recentLoading = (async () => {
    const cfg = state.settings.widgets.recent;
    let list = [];
    let visited = [];
    try {
      list = await loadRecent(cfg.source === 'all');
    } catch {
      list = [];
    }
    if (needsVisited(state.settings)) {
      try {
        visited = await loadVisited(false, 250);
      } catch {
        visited = [];
      }
    }
    if (JSON.stringify(list) !== JSON.stringify(state.recent) || JSON.stringify(visited) !== JSON.stringify(state.visited)) {
      state.recent = list;
      state.visited = visited;
      state.recentVersion++;
      if (!state.initial) {
        renderWidget('recent');
        renderWidget('search');
      }
    }
  })();
  try {
    await recentLoading;
  } finally {
    recentLoading = null;
  }
}

async function dismissRecent(r) {
  if (r.kind === 'page') {
    state.visited = state.visited.filter((v) => v.url !== r.url);
    state.recentVersion++;
    renderWidget('recent');
    renderWidget('search');
    await dismissPage(r.url);
    return;
  }
  const key = r.q.toLowerCase();
  state.recent = state.recent.filter((x) => x.q.toLowerCase() !== key);
  state.recentVersion++;
  renderWidget('recent');
  renderWidget('search');
  await dismissSearch(r.q);
}

// ================================================================ Speichern

function scheduleSave() {
  savePending = true;
  clearTimeout(saveTimer);
  saveTimer = setTimeout(flushSave, 250);
}

async function flushSave() {
  clearTimeout(saveTimer);
  if (!savePending) return;
  savePending = false;
  await chrome.storage.local.set({ settings: state.settings });
}

function update(path, value) {
  updateMany([[path, value]]);
}

function updateMany(entries) {
  for (const [p, v] of entries) setPath(state.settings, p, v);
  renderAll();
  if (panel) panel.refresh();
  scheduleSave();
  if (entries.some(([p]) => /^widgets\.(recent|search)\.(source|enabled|recentSource|showRecent|suggestRecent)$/.test(p))) reloadRecent();
}

function saveNotes(text) {
  state.notes = text;
  clearTimeout(notesTimer);
  notesTimer = setTimeout(() => chrome.storage.local.set({ notes: text }), 400);
}

// ================================================================ Darstellung & Hintergrund

function resolvedScheme(p) {
  if (p.scheme !== 'auto') return p.scheme;
  // Durchsichtig: Schrift passend zur Leistenfarbe (dunkle Leiste = helle Schrift), nicht zum System.
  const bg = state.settings.background;
  if (bg.type === 'glass') {
    const k = glassKey(bg);
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(k.slice(i, i + 2), 16));
    return 0.299 * r + 0.587 * g + 0.114 * b < 128 ? 'dark' : 'light';
  }
  return darkMq.matches ? 'dark' : 'light';
}

function applyTheme() {
  const p = state.settings.page;
  root.dataset.scheme = resolvedScheme(p);
  const s = root.style;
  s.setProperty('--text', p.textAuto ? 'var(--text-auto)' : p.textColor);
  s.setProperty('--accent', p.accent);
  s.setProperty('--on-accent', onAccent(p.accent));
  s.setProperty('--font', fontCss(p));
  s.setProperty('--surface-a', String(p.surface === 'none' ? 0 : clamp(p.surfaceOpacity, 0, 100) / 100));
  s.setProperty('--surface-blur', p.surface === 'glass' ? `${clamp(p.surfaceBlur, 0, 60)}px` : '0px');
  const menuA = clamp(p.menuOpacity, 20, 100) / 100;
  s.setProperty('--menu-a', String(menuA));
  s.setProperty('--menu-blur', menuA < 1 ? '22px' : '0px');
  s.setProperty('--surface-border', p.surface === 'none' ? 'transparent' : 'color-mix(in srgb, var(--text) 13%, transparent)');
  s.setProperty('--radius', `${p.radius}px`);
  s.setProperty('--pad', `${p.padding}px`);
  s.setProperty('--text-shadow', p.textShadow ? '0 1px 2px rgb(0 0 0 / .5), 0 0 14px rgb(0 0 0 / .3)' : 'none');
  document.body.dataset.editButton = p.editButton;
}

const FIT = {
  cover: 'center / cover no-repeat',
  contain: 'center / contain no-repeat',
  center: 'center / auto no-repeat',
  tile: 'left top / auto repeat'
};

const isImageBg = (bg) => bg.type === 'image' || bg.type === 'url';

function imageSource(bg) {
  if (bg.type === 'image') return state.bgImage || '';
  const u = String(bg.url || '').trim();
  return /^(https?:|data:image\/)/i.test(u) ? u : '';
}

// Durchsichtig-Modus: Zenium macht jedes Pixel, das exakt die Leistenfarbe hat, zum Loch im Fenster.
// Deshalb hier nur eine reine Volltonfarbe ohne Abdunkeln, Unschärfe oder Verlauf.
function glassKey(bg) {
  const k = String(bg.key || '').trim().toLowerCase();
  return /^#[0-9a-f]{6}$/.test(k) ? k : DEFAULT_SETTINGS.background.key;
}

function backgroundCss(bg) {
  switch (bg.type) {
    case 'color':
      return bg.color;
    case 'glass':
      return glassKey(bg);
    case 'gradient':
      return `linear-gradient(${bg.angle}deg, ${bg.color}, ${bg.color2})`;
    case 'image':
    case 'url': {
      const src = imageSource(bg);
      return src ? `url(${JSON.stringify(src)}) ${FIT[bg.fit] || FIT.cover} var(--bg-auto)` : 'var(--bg-auto)';
    }
    default:
      return 'var(--bg-auto)';
  }
}

function applyBackground() {
  const bg = state.settings.background;
  const css = backgroundCss(bg);
  bgEl.style.background = css;
  const blur = isImageBg(bg) ? clamp(bg.blur, 0, 60) : 0;
  bgEl.style.filter = blur ? `blur(${blur}px)` : '';
  bgEl.style.inset = blur ? `-${blur * 2}px` : '0';
  dimEl.style.background = bg.dim && bg.type !== 'glass' ? `rgb(0 0 0 / ${clamp(bg.dim, 0, 95)}%)` : 'transparent';
  writeBoot(css);
}

// Schnappschuss für boot.js, damit beim Öffnen kein heller Blitz entsteht.
function writeBoot(css) {
  const snap = JSON.stringify({ scheme: root.dataset.scheme, bg: css });
  if (snap === lastBoot) return;
  lastBoot = snap;
  try {
    localStorage.setItem('ntBoot', snap);
  } catch {
    try {
      localStorage.setItem('ntBoot', JSON.stringify({ scheme: root.dataset.scheme, bg: 'var(--bg-auto)' }));
    } catch {
      /* ohne Schnappschuss weiter */
    }
  }
}

// ================================================================ Elemente

const ctx = {
  get initial() {
    return state.initial;
  },
  get topSites() {
    return state.topSites;
  },
  get notes() {
    return state.notes;
  },
  get recent() {
    return state.recent;
  },
  get visited() {
    return visitedForBar();
  },
  get searchRecent() {
    return searchRecentList();
  },
  get suggestRecent() {
    return searchRecentList(true);
  },
  runRecent,
  dismissRecent,
  bookmarkChildren(folderId) {
    if (!state.bm.tree) return null;
    const id = folderId && state.bm.byId.has(folderId) ? folderId : state.bm.barId;
    const node = state.bm.byId.get(id);
    return node && node.children ? node.children : [];
  },
  open: openUrl,
  search: runSearch,
  update,
  updateMany,
  saveNotes
};

function depKey(id, cfg) {
  if (id === 'bookmarks') return state.bm.version;
  if (id === 'links') return cfg.source === 'top' ? state.topVersion : 0;
  if (id === 'recent') return state.recentVersion;
  if (id === 'search') return cfg.showRecent ? state.recentVersion : 0;
  return 0;
}

function isDocked(id, cfg = state.settings.widgets[id]) {
  return id === 'bookmarks' && cfg.dock !== 'free';
}

function cleanup(rec) {
  for (const fn of rec.body._cleanup || []) {
    try {
      fn();
    } catch {
      /* ignorieren */
    }
  }
  rec.body._cleanup = [];
  rec.body._tick = null;
  rec.body._setNotes = null;
  rec.body._notes = null;
}

function createRec(id) {
  const body = h('div', { class: 'w-body' });
  const shield = h('div', { class: 'w-shield', title: WIDGETS[id].label });
  const wrap = h('div', { class: 'w', 'data-id': id }, body, shield);
  const rec = { wrap, body, shield, key: null };
  body._cleanup = [];
  if (overlapObserver) overlapObserver.observe(wrap);
  attachDrag(id, rec);
  return rec;
}

function renderWidget(id, force) {
  const cfg = state.settings.widgets[id];
  let rec = state.els[id];
  if (!rec) rec = state.els[id] = createRec(id);

  const docked = isDocked(id, cfg);
  const parent = !cfg.enabled ? null : docked ? (cfg.dock === 'top' ? dockTop : dockBottom) : areaEl;
  if (!parent) {
    if (rec.wrap.isConnected) rec.wrap.remove();
    cleanup(rec);
    rec.key = null;
    if (state.selected === id) select(null);
    return;
  }
  if (rec.wrap.parentElement !== parent) parent.append(rec.wrap);
  rec.wrap.classList.toggle('docked', docked);
  rec.wrap.classList.toggle('free', !docked);
  rec.wrap.style.setProperty('--x', String(clamp(cfg.x, 0, 100)));
  rec.wrap.style.setProperty('--y', String(clamp(cfg.y, 0, 100)));
  rec.wrap.style.fontSize = `${(16 * (cfg.scale || 100)) / 100}px`;
  // Eigene Deckkraft der Hinterlegung gilt für alle .surface-Flächen in diesem Element.
  if (cfg.ownSurface) rec.wrap.style.setProperty('--surface-a', String(clamp(cfg.surfaceOpacity, 0, 100) / 100));
  else rec.wrap.style.removeProperty('--surface-a');

  // Werte, die ein Element selbst ohne Neuaufbau anwenden kann, lösen kein Neurendern aus.
  const live = { x: 0, y: 0, scale: 0, opacity: 0, ownSurface: 0, surfaceOpacity: 0 };
  if (WIDGETS[id].apply) Object.assign(live, { width: 0, height: 0 });
  const key = JSON.stringify({ ...cfg, ...live }) + '|' + depKey(id, cfg);
  if (force || key !== rec.key) {
    rec.key = key;
    cleanup(rec);
    rec.body.replaceChildren();
    rec.body.removeAttribute('style');
    WIDGETS[id].render(rec.body, cfg, ctx);
  } else if (WIDGETS[id].apply) {
    WIDGETS[id].apply(rec.body, cfg);
  }
  // Deckkraft des ganzen Elements (der Bearbeiten-Rahmen bleibt voll sichtbar)
  const op = 'opacity' in cfg ? clamp(cfg.opacity, 5, 100) / 100 : 1;
  rec.body.style.opacity = op < 1 ? String(op) : '';
}

// ================================================================ Ausweichen (keine Überlappung)
// Gespeichert bleibt immer die Wunschposition (x/y in %). Wird das Fenster zu klein, schiebt
// diese Funktion überlappende Elemente nur in der Anzeige auseinander (--dx/--dy in px),
// wie Körper, die voneinander abprallen. Wird das Fenster wieder größer, rutschen sie zurück.

const GAP = 12; // Mindestabstand zwischen Elementen in px
let overlapRaf = 0;

function freeRecs() {
  return WIDGET_ORDER.filter((id) => state.els[id] && state.els[id].wrap.isConnected && !isDocked(id)).map((id) => ({ id, rec: state.els[id] }));
}

function setOffset(rec, dx, dy, fit = 1) {
  const x = Math.round(dx);
  const y = Math.round(dy);
  rec._dx = x;
  rec._dy = y;
  if (x) rec.wrap.style.setProperty('--dx', `${x}px`);
  else rec.wrap.style.removeProperty('--dx');
  if (y) rec.wrap.style.setProperty('--dy', `${y}px`);
  else rec.wrap.style.removeProperty('--dy');
  if (fit < 1) rec.wrap.style.setProperty('--fit', String(fit));
  else rec.wrap.style.removeProperty('--fit');
}

// Trennt überlappende Kästen wie abprallende Körper. Liefert die verbleibende Überlappung.
function separate(boxes, W, H) {
  const fit = (b) => {
    b.x = clamp(b.x, 0, Math.max(0, W - b.w));
    b.y = clamp(b.y, 0, Math.max(0, H - b.h));
  };
  boxes.forEach(fit);
  const overlap = (a, b) => [
    Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x) + GAP,
    Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y) + GAP
  ];
  for (let iter = 0; iter < 200; iter++) {
    let moved = false;
    for (let i = 0; i < boxes.length; i++) {
      for (let k = i + 1; k < boxes.length; k++) {
        const a = boxes[i];
        const b = boxes[k];
        const [ox, oy] = overlap(a, b);
        if (ox <= 0.5 || oy <= 0.5) continue;
        // Auf der Achse mit der kleineren Überlappung trennen. Richtung aus der aktuellen Lage
        // (bei Gleichstand aus der Wunschlage), damit die Anordnung erhalten bleibt.
        // Reicht der Platz bis zum Rand auf einer Achse nicht, wird die andere genommen.
        const sgn = (cur, want) => (Math.abs(cur) > 0.5 ? Math.sign(cur) : want >= 0 ? 1 : -1);
        const dx = sgn(b.x + b.w / 2 - (a.x + a.w / 2), b.x0 + b.w / 2 - (a.x0 + a.w / 2));
        const dy = sgn(b.y + b.h / 2 - (a.y + a.h / 2), b.y0 + b.h / 2 - (a.y0 + a.h / 2));
        const room = (axis, d) => {
          const [p, size, total] = axis === 'x' ? ['x', 'w', W] : ['y', 'h', H];
          return d > 0 ? a[p] + Math.max(0, total - b[size] - b[p]) : b[p] + Math.max(0, total - a[size] - a[p]);
        };
        const costX = ox * (room('x', dx) + 0.5 >= ox ? 1 : 20);
        const costY = oy * (room('y', dy) + 0.5 >= oy ? 1 : 20);
        const ax = costY <= costX ? 'y' : 'x';
        const pen = ax === 'y' ? oy : ox;
        const dir = ax === 'y' ? dy : dx;
        const gap = () => (b[ax] - a[ax]) * dir;
        const target = gap() + pen;
        a[ax] -= (dir * pen) / 2;
        b[ax] += (dir * pen) / 2;
        fit(a);
        fit(b);
        // Steht einer am Rand an, übernimmt der andere den Rest der Strecke
        if (gap() < target - 0.5) {
          b[ax] += dir * (target - gap());
          fit(b);
        }
        if (gap() < target - 0.5) {
          a[ax] -= dir * (target - gap());
          fit(a);
        }
        moved = true;
      }
    }
    if (!moved) return 0;
  }
  return restOverlap(boxes);
}

// Fläche, auf der sich Kästen (mit Mindestabstand) noch überdecken. 0 = alles frei.
function restOverlap(boxes) {
  let rest = 0;
  for (let i = 0; i < boxes.length; i++) {
    for (let k = i + 1; k < boxes.length; k++) {
      const a = boxes[i];
      const b = boxes[k];
      const ox = Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x) + GAP;
      const oy = Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y) + GAP;
      if (ox > 0.5 && oy > 0.5) rest += ox * oy;
    }
  }
  return rest;
}

// Stufen, um die Elemente zu verkleinern (1 = Originalgröße)
const FITS = Array.from({ length: 36 }, (_, i) => Math.round((1 - i * 0.02) * 100) / 100); // 1 … 0,3

function layoutOverlap() {
  overlapRaf = 0;
  const items = freeRecs();
  if (!state.settings.page.avoidOverlap || state.dragging) {
    if (!state.dragging) for (const { rec } of items) setOffset(rec, 0, 0);
    return;
  }
  const area = areaEl.getBoundingClientRect();
  const W = area.width;
  const H = area.height;
  // Wunschlage aus x/y (%) berechnen, nicht messen: eine laufende Animation würde das Messen verfälschen.
  // offsetWidth/-Height sind die Maße ohne transform (Versatz und Stauchung).
  const base = items.map(({ id, rec }) => {
    const cfg = state.settings.widgets[id];
    const w = rec.wrap.offsetWidth;
    const h = rec.wrap.offsetHeight;
    const px = clamp(cfg.x, 0, 100) / 100;
    const py = clamp(cfg.y, 0, 100) / 100;
    return { rec, w, h, px, py, x: px * (W - w), y: py * (H - h) };
  });

  const push = Boolean(state.settings.page.overlapPush);
  let best = null;
  for (const f of FITS) {
    // Verkleinert wird um die Mitte (transform-origin: center). Die Lage folgt derselben
    // Prozent-Regel wie sonst, nur mit der kleineren Größe: x % von (Breite − Elementbreite).
    // So rücken kleinere Elemente nicht zusammen, sondern behalten ihre Anordnung.
    const boxes = base.map((o) => {
      const w = o.w * f;
      const h = o.h * f;
      const x = o.px * (W - w);
      const y = o.py * (H - h);
      // rx/ry = wo das Element ohne Versatz zu sehen wäre (Mitte des Layout-Kastens)
      return { o, w, h, x0: x, y0: y, x, y, rx: o.x + (o.w - w) / 2, ry: o.y + (o.h - h) / 2 };
    });
    // Grundfunktion: nur verkleinern. Optional zusätzlich ausweichen (auseinanderschieben).
    const rest = push ? separate(boxes, W, H) : restOverlap(boxes);
    if (!best || rest < best.rest) best = { f, boxes, rest };
    if (rest === 0) break;
  }
  for (const b of best.boxes) setOffset(b.o.rec, b.x - b.rx, b.y - b.ry, best.f);
  if (state.selected) positionToolbar();
}

function scheduleOverlap() {
  if (!overlapRaf) overlapRaf = requestAnimationFrame(layoutOverlap);
}

// Größenänderungen der Elemente (Schrift geladen, Liste gefüllt …) und der Fläche beobachten
const overlapObserver = typeof ResizeObserver === 'function' ? new ResizeObserver(() => scheduleOverlap()) : null;

function renderAll(force = false) {
  applyTheme();
  applyBackground();
  for (const id of WIDGET_ORDER) renderWidget(id, force);
  requestAnimationFrame(positionToolbar);
  scheduleOverlap();
}

function tick() {
  const d = new Date();
  for (const id of WIDGET_ORDER) {
    const rec = state.els[id];
    if (rec && rec.body._tick) rec.body._tick(d);
  }
}

// ================================================================ Bearbeiten-Modus

function setEditing(on) {
  state.editing = on;
  document.body.classList.toggle('editing', on);
  closeMenus();
  panel.setOpen(on);
  if (!on) {
    select(null);
    flushSave();
    if (location.hash) history.replaceState(null, '', location.pathname);
  }
}

function select(id) {
  state.selected = id;
  for (const [key, rec] of Object.entries(state.els)) rec.wrap.classList.toggle('selected', key === id);
  positionToolbar();
}

function positionToolbar() {
  const id = state.selected;
  const rec = id && state.els[id];
  if (!state.editing || !rec || !rec.wrap.isConnected) {
    toolbar.hidden = true;
    return;
  }
  toolbar._label.textContent = WIDGETS[id].label;
  toolbar._hint.hidden = !isDocked(id);
  toolbar.hidden = false;
  const r = rec.wrap.getBoundingClientRect();
  const t = toolbar.getBoundingClientRect();
  let top = r.top - t.height - 10;
  if (top < 8) top = r.bottom + 10;
  if (top + t.height > innerHeight - 8) top = clamp(r.top + 8, 8, innerHeight - t.height - 8);
  const left = clamp(r.left + r.width / 2 - t.width / 2, 8, innerWidth - t.width - 8);
  toolbar.style.top = `${Math.round(top)}px`;
  toolbar.style.left = `${Math.round(left)}px`;
}

function buildToolbar() {
  const label = h('span', { class: 'tb-label' });
  const hint = h('span', { class: 'tb-hint', text: 'angedockt', hidden: true });
  const btn = (ic, title, fn) => h('button', { type: 'button', title, 'aria-label': title, onclick: fn }, icon(ic));
  toolbar.append(
    label,
    hint,
    h('span', { class: 'tb-sep' }),
    btn('minus', 'Kleiner', () => resizeSelected(-1)),
    btn('plus', 'Größer', () => resizeSelected(1)),
    btn('eyeOff', 'Ausblenden', () => {
      const id = state.selected;
      select(null);
      update(`widgets.${id}.enabled`, false);
    }),
    btn('sliders', 'Einstellungen dieses Elements', () => panel.focusSection(state.selected))
  );
  toolbar._label = label;
  toolbar._hint = hint;
}

function resizeSelected(dir) {
  const id = state.selected;
  if (!id) return;
  const patch = WIDGETS[id].resize(state.settings.widgets[id], dir);
  updateMany(Object.entries(patch).map(([k, v]) => [`widgets.${id}.${k}`, v]));
}

const SNAP = 8;

// Liefert eine eingerastete Position (Kante, Mitte oder Ausrichtung an anderen Elementen).
function snapAxis(pos, size, total, others) {
  const cands = [
    { pos: 0, guide: 0 },
    { pos: total - size, guide: total },
    { pos: (total - size) / 2, guide: total / 2 }
  ];
  for (const o of others) {
    cands.push({ pos: o.start + o.size / 2 - size / 2, guide: o.start + o.size / 2 });
    cands.push({ pos: o.start, guide: o.start });
    cands.push({ pos: o.start + o.size - size, guide: o.start + o.size });
  }
  let best = null;
  for (const c of cands) {
    const d = Math.abs(pos - c.pos);
    if (d <= SNAP && (!best || d < best.d)) best = { ...c, d };
  }
  return best ? { pos: best.pos, guide: best.guide } : { pos, guide: null };
}

function showGuide(el, value, prop) {
  if (value == null) {
    el.hidden = true;
    return;
  }
  el.hidden = false;
  el.style[prop] = `${Math.round(value)}px`;
}

const round2 = (v) => Math.round(v * 100) / 100;

function attachDrag(id, rec) {
  rec.shield.addEventListener('pointerdown', (e) => {
    if (!state.editing || e.button !== 0) return;
    e.preventDefault();
    select(id);
    if (isDocked(id)) return;

    state.dragging = true;
    // Ausgewichen oder gestaucht? Dann ab der angezeigten Mitte in voller Größe weiterziehen.
    if (rec._dx || rec._dy || rec.wrap.style.getPropertyValue('--fit')) {
      const shown = rec.wrap.getBoundingClientRect();
      const ar = areaEl.getBoundingClientRect();
      document.body.classList.add('dragging');
      setOffset(rec, 0, 0);
      const fw = rec.wrap.offsetWidth;
      const fh = rec.wrap.offsetHeight;
      const mL = Math.max(0, ar.width - fw);
      const mT = Math.max(0, ar.height - fh);
      const l = clamp(shown.left + shown.width / 2 - ar.left - fw / 2, 0, mL);
      const t = clamp(shown.top + shown.height / 2 - ar.top - fh / 2, 0, mT);
      rec.wrap.style.setProperty('--x', String(mL > 0 ? round2((l / mL) * 100) : 50));
      rec.wrap.style.setProperty('--y', String(mT > 0 ? round2((t / mT) * 100) : 50));
    }
    const area = areaEl.getBoundingClientRect();
    const r = rec.wrap.getBoundingClientRect();
    const W = area.width;
    const H = area.height;
    const w = r.width;
    const hh = r.height;
    const startLeft = r.left - area.left;
    const startTop = r.top - area.top;
    const others = WIDGET_ORDER.filter((o) => o !== id && state.els[o] && state.els[o].wrap.isConnected && !isDocked(o)).map((o) => {
      const rr = state.els[o].wrap.getBoundingClientRect();
      return { x: rr.left - area.left, y: rr.top - area.top, w: rr.width, h: rr.height };
    });
    const ox = others.map((o) => ({ start: o.x, size: o.w }));
    const oy = others.map((o) => ({ start: o.y, size: o.h }));

    let moved = false;
    let nx = state.settings.widgets[id].x;
    let ny = state.settings.widgets[id].y;
    rec.shield.setPointerCapture(e.pointerId);

    const onMove = (ev) => {
      const dx = ev.clientX - e.clientX;
      const dy = ev.clientY - e.clientY;
      if (!moved && Math.hypot(dx, dy) < 3) return;
      if (!moved) {
        moved = true;
        toolbar.hidden = true;
        document.body.classList.add('dragging');
      }
      const maxL = Math.max(0, W - w);
      const maxT = Math.max(0, H - hh);
      let left = clamp(startLeft + dx, 0, maxL);
      let top = clamp(startTop + dy, 0, maxT);
      let gx = null;
      let gy = null;
      if (state.settings.page.snap && !ev.altKey) {
        const sx = snapAxis(left, w, W, ox);
        const sy = snapAxis(top, hh, H, oy);
        left = clamp(sx.pos, 0, maxL);
        top = clamp(sy.pos, 0, maxT);
        gx = sx.guide;
        gy = sy.guide;
      }
      nx = maxL > 0 ? round2((left / maxL) * 100) : 50;
      ny = maxT > 0 ? round2((top / maxT) * 100) : 50;
      rec.wrap.style.setProperty('--x', String(nx));
      rec.wrap.style.setProperty('--y', String(ny));
      showGuide(guideV, gx, 'left');
      showGuide(guideH, gy, 'top');
    };
    const onUp = () => {
      rec.shield.removeEventListener('pointermove', onMove);
      rec.shield.removeEventListener('pointerup', onUp);
      rec.shield.removeEventListener('pointercancel', onUp);
      document.body.classList.remove('dragging');
      state.dragging = false;
      guideV.hidden = true;
      guideH.hidden = true;
      if (moved) {
        setPath(state.settings, `widgets.${id}.x`, nx);
        setPath(state.settings, `widgets.${id}.y`, ny);
        scheduleSave();
        panel.refresh();
      }
      positionToolbar();
      scheduleOverlap();
    };
    rec.shield.addEventListener('pointermove', onMove);
    rec.shield.addEventListener('pointerup', onUp);
    rec.shield.addEventListener('pointercancel', onUp);
  });
}

// ================================================================ Daten (Lesezeichen, meistbesucht)

async function loadBookmarks() {
  if (!chrome.bookmarks) {
    state.bm = { ...state.bm, tree: null, version: state.bm.version + 1 };
    return;
  }
  const [tree] = await chrome.bookmarks.getTree();
  const byId = new Map();
  const folders = [];
  const walk = (n, depth) => {
    byId.set(n.id, n);
    if (!n.url && n !== tree) folders.push({ id: n.id, title: n.title || tx('(ohne Name)'), depth });
    for (const c of n.children || []) walk(c, n === tree ? 0 : depth + 1);
  };
  walk(tree, 0);
  const barId = tree.children && tree.children[0] ? tree.children[0].id : null;
  state.bm = { tree, byId, barId, folders, version: state.bm.version + 1 };
}

let bmTimer = null;
function reloadBookmarksSoon() {
  clearTimeout(bmTimer);
  bmTimer = setTimeout(async () => {
    try {
      await loadBookmarks();
    } catch {
      return;
    }
    renderWidget('bookmarks');
    if (panel) panel.refresh();
  }, 200);
}

async function loadTopSites() {
  if (!chrome.topSites) return;
  let list = [];
  try {
    list = await chrome.topSites.get();
  } catch {
    list = [];
  }
  if (JSON.stringify(list) !== JSON.stringify(state.topSites)) {
    state.topSites = list;
    state.topVersion++;
  }
}

// ================================================================ Sicherung

function download(name, text) {
  const blob = new Blob([text], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const a = h('a', { href: url, download: name });
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 5000);
}

const panelApi = {
  get settings() {
    return state.settings;
  },
  update,
  updateMany,
  folders: () => state.bm.folders,
  barId: () => state.bm.barId,
  topSites: () => state.topSites,
  bgImage: () => state.bgImage,
  async clearRecent() {
    await clearSearches();
    await reloadRecent();
  },
  hasHistoryPermission,
  reloadRecent,
  async setBgImage(data) {
    state.bgImage = data;
    await chrome.storage.local.set({ bgImage: data });
    applyBackground();
    panel.refresh();
  },
  resetLayout() {
    const entries = [];
    for (const id of WIDGET_ORDER) {
      const d = DEFAULT_SETTINGS.widgets[id];
      entries.push([`widgets.${id}.x`, d.x], [`widgets.${id}.y`, d.y]);
      if ('scale' in d) entries.push([`widgets.${id}.scale`, d.scale]);
      if ('width' in d && id !== 'search') entries.push([`widgets.${id}.width`, d.width], [`widgets.${id}.height`, d.height]);
    }
    entries.push(['widgets.clock.size', DEFAULT_SETTINGS.widgets.clock.size]);
    updateMany(entries);
  },
  resetAll() {
    const fresh = defaultSettings();
    for (const key of ['page', 'background', 'widgets']) state.settings[key] = fresh[key];
    select(null);
    renderAll(true);
    panel.refresh();
    scheduleSave();
  },
  async exportData() {
    await flushSave();
    const { notes, bgImage } = await chrome.storage.local.get(['notes', 'bgImage']);
    const data = {
      app: 'helium-tab-manager',
      version: 1,
      exported: new Date().toISOString(),
      settings: state.settings,
      notes: notes || '',
      bgImage: bgImage || ''
    };
    const day = new Date().toISOString().slice(0, 10);
    download(`${getLang() === 'de' ? 'startseite-sicherung' : 'start-page-backup'}-${day}.json`, JSON.stringify(data, null, 2));
  },
  async importData(obj) {
    if (!obj || typeof obj !== 'object' || typeof obj.settings !== 'object') throw new Error('invalid');
    const next = mergeSettings(obj.settings);
    const set = { settings: next };
    if (typeof obj.notes === 'string') set.notes = obj.notes;
    if (typeof obj.bgImage === 'string' && (obj.bgImage === '' || obj.bgImage.startsWith('data:image/'))) set.bgImage = obj.bgImage;
    clearTimeout(saveTimer);
    savePending = false;
    state.settings = next;
    if ('notes' in set) state.notes = set.notes;
    if ('bgImage' in set) state.bgImage = set.bgImage;
    await chrome.storage.local.set(set);
    select(null);
    renderAll(true);
    panel.refresh();
  },
  close: () => setEditing(false)
};

// ================================================================ Ereignisse

function bindEvents() {
  editBtn.append(icon('sliders'));
  editBtn.addEventListener('click', () => setEditing(!state.editing));

  areaEl.addEventListener('pointerdown', (e) => {
    if (state.editing && e.target === areaEl) select(null);
  });

  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') {
      if (menusOpen()) closeMenus();
      else if (state.editing) setEditing(false);
      return;
    }
    if (!state.editing || !state.selected) return;
    if (e.target.closest && e.target.closest('input, textarea, select, [contenteditable], .panel')) return;
    const dirs = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
    const d = dirs[e.key];
    if (!d || isDocked(state.selected)) return;
    e.preventDefault();
    const step = e.shiftKey ? 5 : 0.5;
    const cfg = state.settings.widgets[state.selected];
    updateMany([
      [`widgets.${state.selected}.x`, round2(clamp(cfg.x + d[0] * step, 0, 100))],
      [`widgets.${state.selected}.y`, round2(clamp(cfg.y + d[1] * step, 0, 100))]
    ]);
  });

  // Anpassen-Knopf einblenden, wenn die Maus in die Nähe der Ecke kommt.
  let raf = 0;
  let mx = 0;
  let my = 0;
  document.addEventListener('mousemove', (e) => {
    mx = e.clientX;
    my = e.clientY;
    if (raf) return;
    raf = requestAnimationFrame(() => {
      raf = 0;
      document.body.classList.toggle('near-corner', innerWidth - mx < 200 && innerHeight - my < 160);
    });
  });
  document.addEventListener('mouseleave', () => document.body.classList.remove('near-corner'));

  window.addEventListener('resize', () => {
    requestAnimationFrame(positionToolbar);
    scheduleOverlap();
  });
  if (overlapObserver) overlapObserver.observe(areaEl);
  if (document.fonts && document.fonts.ready) document.fonts.ready.then(scheduleOverlap);
  darkMq.addEventListener('change', () => {
    applyTheme();
    applyBackground();
  });

  document.addEventListener('visibilitychange', () => {
    if (document.hidden) {
      flushSave();
      return;
    }
    tick();
    loadTopSites().then(() => renderWidget('links'));
    reloadRecent();
  });
  window.addEventListener('pagehide', () => flushSave());

  chrome.storage.onChanged.addListener((changes, area) => {
    if (area !== 'local') return;
    if (changes.settings && !savePending) {
      const next = mergeSettings(changes.settings.newValue);
      if (JSON.stringify(next) !== JSON.stringify(state.settings)) {
        const sourceChanged = visitedSig(next) !== visitedSig(state.settings);
        state.settings = next;
        renderAll();
        panel.refresh();
        if (sourceChanged) reloadRecent();
      }
    }
    if (changes.notes) {
      state.notes = changes.notes.newValue || '';
      const rec = state.els.notes;
      if (rec && rec.body._setNotes) rec.body._setNotes(state.notes);
    }
    if (changes.recentSearches || changes.recentDismissed || changes.recentClearedAt) reloadRecent();
    if (changes.bgImage) {
      state.bgImage = changes.bgImage.newValue || '';
      applyBackground();
      panel.refresh();
    }
  });

  if (chrome.permissions && chrome.permissions.onAdded) {
    chrome.permissions.onAdded.addListener(() => reloadRecent());
    chrome.permissions.onRemoved.addListener(() => reloadRecent());
  }

  if (chrome.bookmarks) {
    for (const ev of ['onCreated', 'onRemoved', 'onChanged', 'onMoved', 'onChildrenReordered', 'onImportEnded']) {
      if (chrome.bookmarks[ev]) chrome.bookmarks[ev].addListener(reloadBookmarksSoon);
    }
  }
}

// ================================================================ Start

async function init() {
  const [settings, local] = await Promise.all([getSettings(), chrome.storage.local.get(['notes', 'bgImage'])]);
  state.settings = settings;
  state.notes = local.notes || '';
  state.bgImage = local.bgImage || '';
  await Promise.all([loadBookmarks().catch(() => {}), loadTopSites().catch(() => {}), reloadRecent(), currentTabId()]);

  buildToolbar();
  panel = createPanel(panelEl, panelApi);
  bindEvents();
  renderAll(true);
  state.initial = false;
  setInterval(tick, 1000);
  document.body.classList.add('ready');
  // Erst nach dem ersten Ausweichen animieren, damit beim Öffnen nichts herumrutscht
  setTimeout(() => document.body.classList.add('settled'), 400);
  if (location.hash === '#anpassen') setEditing(true);
}

init();
