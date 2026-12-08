// Letzte Suchen: eigene Suchen der Startseite (storage.local) und optional Suchen aus dem Browserverlauf.

const MAX_OWN = 100;
const HISTORY_DAYS = 30;

export const normQ = (q) => String(q || '').trim().replace(/\s+/g, ' ');
const keyOf = (q) => normQ(q).toLowerCase();

// Erkennt Such-URLs bekannter Suchmaschinen und liefert den Suchbegriff.
const ENGINES = [
  { host: /(^|\.)google\.[a-z.]+$/, path: /^\/search/, param: 'q' },
  { host: /(^|\.)bing\.com$/, path: /^\/search/, param: 'q' },
  { host: /(^|\.)duckduckgo\.com$/, path: /^\/$/, param: 'q' },
  { host: /(^|\.)ecosia\.org$/, path: /^\/search/, param: 'q' },
  { host: /(^|\.)startpage\.com$/, path: /search/, param: ['query', 'q'] },
  { host: /^search\.brave\.com$/, path: /^\/search/, param: 'q' },
  { host: /(^|\.)perplexity\.ai$/, path: /^\/search/, param: 'q' },
  { host: /(^|\.)kagi\.com$/, path: /^\/search/, param: 'q' },
  { host: /(^|\.)search\.yahoo\.com$/, path: /^\/search/, param: 'p' },
  { host: /(^|\.)qwant\.com$/, path: /^\/$/, param: 'q' },
  { host: /(^|\.)youtube\.com$/, path: /^\/results/, param: 'search_query' }
];

export function parseSearchUrl(urlString) {
  let u;
  try {
    u = new URL(urlString);
  } catch {
    return null;
  }
  if (u.protocol !== 'https:' && u.protocol !== 'http:') return null;
  const host = u.hostname.toLowerCase();
  for (const e of ENGINES) {
    if (!e.host.test(host) || !e.path.test(u.pathname)) continue;
    for (const p of [].concat(e.param)) {
      const q = normQ(u.searchParams.get(p));
      if (q) return q;
    }
  }
  return null;
}

async function readStore() {
  const { recentSearches, recentDismissed, recentClearedAt } = await chrome.storage.local.get([
    'recentSearches',
    'recentDismissed',
    'recentClearedAt'
  ]);
  return {
    own: Array.isArray(recentSearches) ? recentSearches.filter((r) => r && typeof r.q === 'string') : [],
    dismissed: recentDismissed && typeof recentDismissed === 'object' ? recentDismissed : {},
    clearedAt: Number(recentClearedAt) || 0
  };
}

export async function recordSearch(q, url = null) {
  const text = normQ(q);
  if (!text) return;
  const store = await readStore();
  const key = keyOf(text);
  const own = [{ q: text, t: Date.now(), url: url || null }, ...store.own.filter((r) => keyOf(r.q) !== key)].slice(0, MAX_OWN);
  const dismissed = { ...store.dismissed };
  delete dismissed[key];
  await chrome.storage.local.set({ recentSearches: own, recentDismissed: dismissed });
}

export async function dismissSearch(q) {
  const key = keyOf(q);
  const store = await readStore();
  const dismissed = { ...store.dismissed, [key]: Date.now() };
  // Liste klein halten
  const entries = Object.entries(dismissed).sort((a, b) => b[1] - a[1]).slice(0, 300);
  await chrome.storage.local.set({
    recentSearches: store.own.filter((r) => keyOf(r.q) !== key),
    recentDismissed: Object.fromEntries(entries)
  });
}

export async function clearSearches() {
  await chrome.storage.local.set({ recentSearches: [], recentDismissed: {}, recentClearedAt: Date.now() });
}

export async function hasHistoryPermission() {
  try {
    return await chrome.permissions.contains({ permissions: ['history'] });
  } catch {
    return false;
  }
}

async function historySearches() {
  if (!chrome.history || !(await hasHistoryPermission())) return [];
  let items = [];
  try {
    items = await chrome.history.search({ text: '', startTime: Date.now() - HISTORY_DAYS * 864e5, maxResults: 1000 });
  } catch {
    return [];
  }
  const out = [];
  for (const it of items) {
    const q = parseSearchUrl(it.url);
    if (q) out.push({ q, t: it.lastVisitTime || 0, url: it.url });
  }
  return out;
}

// Liefert die zusammengeführte Liste, neueste zuerst, ohne Doppelte und ohne ausgeblendete.
export async function loadRecent(includeHistory) {
  const store = await readStore();
  const hist = includeHistory ? await historySearches() : [];
  const all = [...store.own, ...hist].sort((a, b) => b.t - a.t);
  const seen = new Set();
  const out = [];
  for (const r of all) {
    const key = keyOf(r.q);
    if (seen.has(key)) continue;
    seen.add(key);
    if (r.t <= store.clearedAt) continue;
    if (store.dismissed[key] && r.t <= store.dismissed[key]) continue;
    out.push({ q: normQ(r.q), t: r.t, url: r.url || null });
  }
  return out;
}

// ================================================================ Zuletzt besuchte Webseiten

const pageKey = (url) => 'url:' + url;

const hostKey = (url) => {
  try {
    return new URL(url).hostname.replace(/^www\./, '');
  } catch {
    return url;
  }
};

export async function dismissPage(url) {
  const store = await readStore();
  const dismissed = { ...store.dismissed, [pageKey(url)]: Date.now() };
  const entries = Object.entries(dismissed).sort((a, b) => b[1] - a[1]).slice(0, 300);
  await chrome.storage.local.set({ recentDismissed: Object.fromEntries(entries) });
}

// Zuletzt besuchte Webseiten aus dem Browserverlauf, neueste zuerst.
// perDomain: nur die zuletzt besuchte Seite je Domain.
export async function loadVisited(perDomain, max = 60) {
  if (!chrome.history || !(await hasHistoryPermission())) return [];
  const store = await readStore();
  let items = [];
  try {
    items = await chrome.history.search({ text: '', startTime: Date.now() - HISTORY_DAYS * 864e5, maxResults: 600 });
  } catch {
    return [];
  }
  items.sort((a, b) => (b.lastVisitTime || 0) - (a.lastVisitTime || 0));
  const seen = new Set();
  const out = [];
  for (const it of items) {
    if (!/^https?:/i.test(it.url)) continue;
    const t = it.lastVisitTime || 0;
    if (t <= store.clearedAt) continue;
    const d = store.dismissed[pageKey(it.url)];
    if (d && t <= d) continue;
    const key = perDomain ? hostKey(it.url) : it.url;
    if (seen.has(key)) continue;
    seen.add(key);
    out.push({ kind: 'page', q: (it.title || '').trim() || hostKey(it.url), url: it.url, t });
    if (out.length >= max) break;
  }
  return out;
}

export function onePerDomain(list) {
  const seen = new Set();
  return list.filter((r) => {
    const k = hostKey(r.url);
    if (seen.has(k)) return false;
    seen.add(k);
    return true;
  });
}
