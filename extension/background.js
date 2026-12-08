// Hintergrund-Skript (Service Worker):
//  1) Gepinnte Tabs beim Schließen auf ihre Start-URL zurücksetzen
//  2) Tabs nach Domain-Kategorie / Name sortieren (optional als Tab-Gruppen)
//
// Die Logik arbeitet ausschließlich über die Tab-API (Reihenfolge, Pin-Status, Gruppen) und ist daher
// unabhängig davon, ob die Tab-Leiste oben oder in einer Seitenleiste (vertikale Tabs) dargestellt wird.

import { getSettings, parseCategories, categorize, siteName } from './shared.js';
import { getLang, applyLang } from './i18n.js';
import { togglePip, syncPipMenu, onPipMenuClick, syncPipAuto } from './pip.js';

const NO_GROUP = -1; // chrome.tabGroups.TAB_GROUP_ID_NONE

const closingForReal = new Set(); // Tab-IDs, die bewusst ohne Wiederherstellung geschlossen werden
const sortingWindows = new Set();
const sortTimers = new Map();

const tabUrl = (t) => t.url || t.pendingUrl || '';

// Alle Zustandsänderungen laufen nacheinander, damit sich Ereignisse nicht überholen.
let chain = Promise.resolve();
function serialize(fn) {
  const run = chain.then(() => fn());
  chain = run.then(() => {}, () => {});
  return run;
}

function flash(text, ms = 1600) {
  try {
    chrome.action.setBadgeBackgroundColor({ color: '#2563eb' });
    chrome.action.setBadgeText({ text });
    setTimeout(() => chrome.action.setBadgeText({ text: '' }), ms);
  } catch {
    /* ohne Badge weiterarbeiten */
  }
}

async function withRetry(fn, tries = 4) {
  let last;
  for (let i = 0; i < tries; i++) {
    try {
      return await fn();
    } catch (e) {
      last = e;
      if (!/dragging|cannot be edited/i.test(String(e && e.message))) throw e;
      await new Promise((r) => setTimeout(r, 350));
    }
  }
  throw last;
}

// ================================================================ Gepinnte Tabs
//
// Zustand:
//  - session.pins    { tabId: { home, windowId, index, url } } für die laufende Browsersitzung
//  - local.pinState  [{ home, url }] in Tab-Reihenfolge; überdauert Browser-Neustarts
//  - session.booted  gesetzt, sobald die Start-URLs dieser Sitzung zugeordnet sind
//  - session.orphans [{ home, url, windowId, index }] gepinnte Tabs aus einem gerade geschlossenen Fenster
//
// Nach einem Neustart haben alle Tabs neue IDs. Die Zuordnung zu den gespeicherten Start-URLs passiert genau
// einmal (initPins), und zwar bevor irgendein anderes Ereignis Pins verändern darf. So kann nie die zuletzt
// besuchte Adresse versehentlich zur neuen Start-URL werden.
//
// Mehrere Fenster: Schließt man ein Fenster, verschwinden dessen gepinnte Tabs. Der Browser stellt beim nächsten
// Start außerdem nur die Fenster wieder her, die beim Beenden noch offen waren. Damit gepinnte Tabs dabei nicht
// verloren gehen, bleiben sie in local.pinState gespeichert ("orphans") und werden
//  - in ein anderes offenes Fenster übernommen, wenn der Browser weiterläuft (rehomeOrphans), bzw.
//  - beim nächsten Browserstart neu angelegt, falls der Browser sie nicht selbst wiederhergestellt hat (initPins).
// Aus der Liste fliegt ein gepinnter Tab nur noch, wenn er bewusst gelöst oder "wirklich geschlossen" wird.

const byPosition = (a, b) => a.windowId - b.windowId || a.index - b.index;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sameUrl = (a, b) => a === b || String(a).replace(/\/$/, '') === String(b).replace(/\/$/, '');

const REHOME_DELAY = 2000; // ms: so lange warten, bis klar ist, ob der ganze Browser beendet wird
const closingWindows = new Set(); // Fenster-IDs, die gerade geschlossen werden oder geschlossen sind
let rehomeTimer = null;

async function getPins() {
  const { pins } = await chrome.storage.session.get('pins');
  return pins || {};
}

function setPins(pins) {
  return chrome.storage.session.set({ pins });
}

async function getOrphans() {
  const { orphans } = await chrome.storage.session.get('orphans');
  return Array.isArray(orphans) ? orphans : [];
}

function setOrphans(orphans) {
  return chrome.storage.session.set({ orphans });
}

async function loadPinState() {
  const { pinState, savedPins } = await chrome.storage.local.get(['pinState', 'savedPins']);
  const list = Array.isArray(pinState) ? pinState : Array.isArray(savedPins) ? savedPins : [];
  return list.filter((p) => p && typeof p.home === 'string' && p.home);
}

async function persistPins(pins) {
  // Gepinnte Tabs geschlossener Fenster bleiben gespeichert, bis sie wieder in einem Fenster stehen.
  const ordered = [...Object.values(pins).sort(byPosition), ...(await getOrphans())]
    .map((r) => ({ home: r.home, url: r.url }));
  const { pinState } = await chrome.storage.local.get('pinState');
  if (JSON.stringify(pinState) !== JSON.stringify(ordered)) await chrome.storage.local.set({ pinState: ordered });
}

// Wartet, bis der Browser die gepinnten Tabs wiederhergestellt hat (Anzahl bleibt stabil).
async function settledPinnedTabs(expected) {
  const deadline = Date.now() + 12000;
  let last = -1;
  let stable = 0;
  for (;;) {
    const tabs = await chrome.tabs.query({ pinned: true });
    const n = tabs.filter((t) => tabUrl(t)).length;
    if (n === last) stable++;
    else {
      stable = 0;
      last = n;
    }
    if ((stable >= 2 && n >= expected) || stable >= 8 || Date.now() > deadline) return tabs;
    await sleep(400);
  }
}

let initPromise = null;
function ensureInit() {
  if (!initPromise) {
    initPromise = initPins().catch((e) => {
      console.warn('Could not assign pins:', e);
      initPromise = null;
    });
  }
  return initPromise;
}

// Läuft einmal pro Browsersitzung (der Session-Speicher ist nach jedem Browserstart leer).
// Ordnet die wiederhergestellten Tabs ihren gespeicherten Start-URLs zu und setzt sie, wenn eingeschaltet,
// direkt zurück. Das funktioniert unabhängig davon, ob der Browser das Startereignis zuverlässig meldet.
async function initPins() {
  const { booted } = await chrome.storage.session.get('booted');
  if (booted) return;
  const saved = await loadPinState();
  const tabs = (await settledPinnedTabs(saved.length)).filter((t) => tabUrl(t)).sort(byPosition);
  const used = new Set();
  const homeFor = new Map();
  const sure = new Set(); // sicher zugeordnet: darf beim Start zurückgesetzt werden
  const claim = (t, pick, certain) => {
    if (homeFor.has(t.id)) return;
    const j = saved.findIndex((s, i) => !used.has(i) && pick(s, i));
    if (j < 0) return;
    used.add(j);
    homeFor.set(t.id, saved[j].home);
    if (certain) sure.add(t.id);
  };
  // 1) Tab steht noch auf der zuletzt gespeicherten Adresse, 2) steht schon auf einer Start-URL,
  // 3) übrige Tabs der Reihe nach, aber nur wenn gleich viele Tabs wie gespeicherte Einträge übrig sind
  //    (sicher nur, wenn die Gesamtzahl übereinstimmt). Fehlen Tabs, weil der Browser ein Fenster nicht
  //    wiederhergestellt hat, bleiben die übrigen Einträge frei und werden unten neu angelegt.
  tabs.forEach((t) => claim(t, (s) => s.url && sameUrl(s.url, tabUrl(t)), true));
  tabs.forEach((t) => claim(t, (s) => sameUrl(s.home, tabUrl(t)), true));
  const freeTabs = tabs.filter((t) => !homeFor.has(t.id));
  const freeSaved = saved.map((_, i) => i).filter((i) => !used.has(i));
  if (freeTabs.length === freeSaved.length) {
    freeTabs.forEach((t, k) => claim(t, (s, i) => i === freeSaved[k], saved.length === tabs.length));
  }

  const pins = {};
  for (const t of tabs) {
    pins[t.id] = { home: homeFor.get(t.id) || tabUrl(t), windowId: t.windowId, index: t.index, url: tabUrl(t) };
  }

  const settings = await getSettings();
  let resetCount = 0;
  if (settings.features.pinnedStartupReset) {
    for (const t of tabs) {
      const rec = pins[t.id];
      if (!sure.has(t.id) || sameUrl(rec.url, rec.home)) continue;
      try {
        await chrome.tabs.update(t.id, { url: rec.home });
        rec.url = rec.home;
        resetCount++;
      } catch (e) {
        console.warn('Reset at startup failed:', e);
      }
    }
  }

  // Gespeicherte gepinnte Tabs, die der Browser nicht wiederhergestellt hat (z. B. aus einem Fenster, das vor
  // dem Beenden geschlossen wurde), neu anlegen.
  const missing = saved.filter((_, i) => !used.has(i));
  let restored = 0;
  if (missing.length) {
    const target = await targetWindow();
    if (target) {
      const useHome = settings.features.pinnedStartupReset;
      restored = await restorePinned(target.id, missing.map((s) => ({ ...s, url: useHome ? s.home : s.url || s.home })), pins);
    } else {
      // Noch kein normales Fenster offen: Einträge behalten und später übernehmen.
      await setOrphans(missing);
    }
  }

  await chrome.storage.session.set({ pins, booted: true });
  await persistPins(pins);
  if (restored) flash('+' + restored);
  else if (resetCount) flash('↺');
  if (missing.length && !restored) scheduleRehome();
}

// Normales Fenster, in das wiederhergestellte gepinnte Tabs kommen: bevorzugt das zuletzt aktive.
async function targetWindow() {
  const wins = (await chrome.windows.getAll({ windowTypes: ['normal'] })).filter(
    (w) => !w.incognito && !closingWindows.has(w.id)
  );
  if (!wins.length) return null;
  try {
    const last = await chrome.windows.getLastFocused({ windowTypes: ['normal'] });
    const hit = wins.find((w) => w.id === last.id);
    if (hit) return hit;
  } catch {
    /* kein zuletzt aktives Fenster */
  }
  return wins.find((w) => w.focused) || wins[0];
}

// Legt die Einträge als gepinnte Tabs am Ende des gepinnten Bereichs von windowId an und trägt sie in pins ein.
// Einträge, deren Start-URL schon als gepinnter Tab offen ist, werden übersprungen (keine Doppelten).
async function restorePinned(windowId, list, pins) {
  const open = await chrome.tabs.query({ pinned: true });
  const present = (p) =>
    open.some((t) => {
      const rec = pins[t.id];
      return (rec && sameUrl(rec.home, p.home)) || sameUrl(tabUrl(t), p.home) || (p.url && sameUrl(tabUrl(t), p.url));
    });
  let index = open.filter((t) => t.windowId === windowId).length;
  let count = 0;
  for (const p of list) {
    if (present(p)) continue;
    try {
      const created = await chrome.tabs.create({ windowId, index, url: p.url || p.home, pinned: true, active: false });
      pins[created.id] = { home: p.home, windowId: created.windowId, index: created.index, url: p.url || p.home };
      open.push(created);
      index++;
      count++;
    } catch (e) {
      console.warn('Restoring pinned tab failed:', e);
    }
  }
  return count;
}

function scheduleRehome(delay = REHOME_DELAY) {
  clearTimeout(rehomeTimer);
  rehomeTimer = setTimeout(() => {
    rehomeTimer = null;
    serialize(rehomeOrphans).catch((e) => console.warn(e));
  }, delay);
}

// Übernimmt gepinnte Tabs geschlossener Fenster in ein noch offenes Fenster. Ist keines mehr offen, wird gerade
// der Browser beendet: Dann bleiben sie gespeichert und kommen beim nächsten Start zurück (initPins).
async function rehomeOrphans() {
  await ensureInit();
  const orphans = await getOrphans();
  if (!orphans.length) return;
  const target = await targetWindow();
  if (!target) return;
  const pins = await getPins();
  const count = await restorePinned(target.id, orphans, pins);
  await setPins(pins);
  await setOrphans([]);
  await syncPins();
  if (count) flash('+' + count);
}

// Gleicht den gemerkten Zustand mit den tatsächlich gepinnten Tabs ab.
// Neu angepinnte Tabs bekommen ihre aktuelle URL als Start-URL; bestehende behalten ihre Start-URL.
async function syncPins() {
  await ensureInit();
  const [tabs, old] = await Promise.all([chrome.tabs.query({ pinned: true }), getPins()]);
  const next = {};
  for (const t of tabs.sort(byPosition)) {
    if (closingForReal.has(t.id)) continue;
    const url = tabUrl(t);
    const home = (old[t.id] && old[t.id].home) || url;
    if (!home) continue; // Tab hat noch keine URL: beim nächsten URL-Wechsel erneut
    next[t.id] = { home, windowId: t.windowId, index: t.index, url };
  }
  await setPins(next);
  await persistPins(next);
  return next;
}

async function handlePinnedRemoved(tabId, removeInfo) {
  await ensureInit();
  const pins = await getPins();
  const rec = pins[tabId];
  if (!rec) return;
  delete pins[tabId];
  await setPins(pins);

  if (closingForReal.delete(tabId)) {
    await syncPins();
    return;
  }
  // Fenster wird geschlossen: Der gepinnte Tab bleibt gespeichert. Läuft der Browser weiter, wird er gleich in ein
  // anderes Fenster übernommen; wird der Browser beendet, kommt er beim nächsten Start zurück.
  if (removeInfo.isWindowClosing) {
    closingWindows.add(removeInfo.windowId);
    const orphans = await getOrphans();
    orphans.push({ home: rec.home, url: rec.url, windowId: rec.windowId, index: rec.index });
    await setOrphans(orphans);
    scheduleRehome();
    return;
  }

  const settings = await getSettings();
  if (!settings.features.pinnedReset) {
    await syncPins();
    return;
  }

  try {
    await chrome.windows.get(rec.windowId);
  } catch {
    return;
  }

  const pinnedNow = await chrome.tabs.query({ windowId: rec.windowId, pinned: true });
  const created = await chrome.tabs.create({
    windowId: rec.windowId,
    index: Math.min(rec.index, pinnedNow.length),
    url: rec.home,
    pinned: true,
    active: false
  });

  const after = await getPins();
  after[created.id] = { home: rec.home, windowId: created.windowId, index: created.index, url: rec.home };
  await setPins(after);
  await syncPins();
}

async function resetPinned(tabId) {
  const pins = await syncPins();
  const rec = pins[tabId];
  if (!rec) return { ok: false, reason: 'not-pinned' };
  await chrome.tabs.update(tabId, { url: rec.home });
  return { ok: true, home: rec.home };
}

// Setzt alle gepinnten Tabs (in allen Fenstern) auf ihre Start-URL zurück.
async function resetAllPinned() {
  const pins = await syncPins();
  let count = 0;
  for (const [id, r] of Object.entries(pins)) {
    if (sameUrl(r.url, r.home)) continue;
    try {
      await chrome.tabs.update(Number(id), { url: r.home });
      count++;
    } catch (e) {
      console.warn('Reset failed:', e);
    }
  }
  return { ok: true, count, total: Object.keys(pins).length };
}

function normalizeUrl(input) {
  const raw = String(input || '').trim();
  if (!raw) return null;
  const candidate = /^[a-z][a-z0-9+.-]*:/i.test(raw) ? raw : 'https://' + raw;
  try {
    return new URL(candidate).href;
  } catch {
    return null;
  }
}

async function setHome(tabId, explicitHome) {
  await ensureInit();
  const tab = await chrome.tabs.get(tabId);
  if (!tab.pinned) return { ok: false, reason: 'not-pinned' };
  const home = explicitHome ? normalizeUrl(explicitHome) : tabUrl(tab);
  if (!home) return { ok: false, reason: 'invalid-url' };
  const pins = await getPins();
  pins[tabId] = { ...(pins[tabId] || {}), home, windowId: tab.windowId, index: tab.index, url: tabUrl(tab) };
  await setPins(pins);
  await syncPins();
  return { ok: true, home };
}

async function closeForReal(tabId) {
  const tab = await chrome.tabs.get(tabId);
  if (tab.pinned) closingForReal.add(tabId);
  await chrome.tabs.remove(tabId);
  return { ok: true };
}

async function listPins() {
  const pins = await syncPins();
  const tabs = await chrome.tabs.query({ pinned: true });
  return tabs
    .filter((t) => pins[t.id])
    .sort(byPosition)
    .map((t) => ({
      tabId: t.id,
      windowId: t.windowId,
      index: t.index,
      title: t.title || '',
      url: tabUrl(t),
      home: pins[t.id].home
    }));
}

// ================================================================ Sortieren

function makeComparator(mode) {
  return (a, b) => {
    if (mode !== 'name' && a.cat !== b.cat) return a.cat - b.cat;
    if (mode !== 'category') {
      const n = a.name.localeCompare(b.name, 'de', { sensitivity: 'base' });
      if (n) return n;
      const t = a.title.localeCompare(b.title, 'de', { sensitivity: 'base', numeric: true });
      if (t) return t;
    }
    return a.index - b.index;
  };
}

// currentIds belegen zusammenhängend die Plätze base … base+n-1; targetIds ist die gewünschte Reihenfolge.
async function applyOrder(currentIds, targetIds, base) {
  const order = [...currentIds];
  for (let i = 0; i < targetIds.length; i++) {
    if (order[i] === targetIds[i]) continue;
    await withRetry(() => chrome.tabs.move(targetIds[i], { index: base + i }));
    order.splice(order.indexOf(targetIds[i]), 1);
    order.splice(i, 0, targetIds[i]);
  }
}

const byIndex = (a, b) => a.index - b.index;

// Tabs in geteilter Ansicht (Split View) haben eine splitViewId (Chromium 140+). Sie werden nie verschoben,
// gruppiert oder aus Gruppen gelöst, sonst würde der Browser die geteilte Ansicht auflösen.
const NO_SPLIT = -1; // chrome.tabs.SPLIT_VIEW_ID_NONE
const inSplitView = (t) => t.splitViewId != null && t.splitViewId !== NO_SPLIT;

// Sortiert jeden zusammenhängenden Block passender Tabs für sich. Gepinnte Tabs, Split-View-Tabs und alle Tabs,
// auf die `fits` nicht zutrifft, bilden feste Grenzen; über sie hinweg wird nichts verschoben.
async function sortRuns(tabs, ctx, fits) {
  const runs = [];
  let run = [];
  let prev = null;
  for (const t of [...tabs].sort(byIndex)) {
    const movable = !t.pinned && !inSplitView(t) && fits(t);
    if (!movable || (prev !== null && t.index !== prev + 1)) {
      if (run.length > 1) runs.push(run);
      run = [];
    }
    if (movable) run.push(t);
    prev = t.index;
  }
  if (run.length > 1) runs.push(run);

  for (const r of runs) {
    const target = r.map(ctx.entry).sort(ctx.cmp).map((e) => e.id);
    await applyOrder(r.map((t) => t.id), target, r[0].index);
  }
}

async function sortWithoutGroups(tabs, ctx) {
  // Es werden nur zusammenhängende Blöcke ungruppierter Tabs sortiert; bestehende Gruppen bleiben unberührt.
  await sortRuns(tabs, ctx, (t) => t.groupId === NO_GROUP);
}

async function sortWithGroups(windowId, tabs, ctx) {
  const { cats, entry, settings } = ctx;

  // Gruppen, deren Titel einer Kategorie entspricht, gelten als "eigene" Gruppen; alle anderen bleiben unberührt.
  const existingGroups = await chrome.tabGroups.query({ windowId });
  const ownGroup = new Map(); // Kategorie-Index -> groupId
  for (const g of existingGroups) {
    const i = cats.findIndex((c) => c.name === g.title);
    if (i >= 0 && !ownGroup.has(i)) ownGroup.set(i, g.id);
  }
  const ownIds = new Set(ownGroup.values());

  const candidates = tabs
    .filter((t) => !t.pinned && !inSplitView(t) && (t.groupId === NO_GROUP || ownIds.has(t.groupId)))
    .map(entry);

  const buckets = new Map();
  for (const e of candidates) {
    if (!buckets.has(e.cat)) buckets.set(e.cat, []);
    buckets.get(e.cat).push(e);
  }

  const minSize = Math.max(1, Number(settings.sort.minGroupSize) || 1);
  const groupedCats = [...buckets.keys()]
    .filter((c) => c < cats.length && buckets.get(c).length >= minSize)
    .sort((a, b) => a - b);
  const groupedSet = new Set(groupedCats);

  // 1) Tabs der Kategorien in Gruppen einsortieren
  for (const c of groupedCats) {
    const list = buckets.get(c);
    const existing = ownGroup.get(c);
    if (existing !== undefined && list.every((e) => e.tab.groupId === existing)) continue;
    const tabIds = list.map((e) => e.id);
    let gid;
    if (existing !== undefined) {
      gid = await withRetry(() => chrome.tabs.group({ tabIds, groupId: existing }));
    } else {
      gid = await withRetry(() => chrome.tabs.group({ tabIds, createProperties: { windowId } }));
      await chrome.tabGroups.update(gid, { title: cats[c].name, color: cats[c].color });
    }
    ownGroup.set(c, gid);
  }

  // 2) Tabs, die in keiner Kategorie-Gruppe mehr sein sollen, herauslösen
  const toUngroup = candidates
    .filter((e) => !groupedSet.has(e.cat) && e.tab.groupId !== NO_GROUP)
    .map((e) => e.id);
  if (toUngroup.length) await withRetry(() => chrome.tabs.ungroup(toUngroup));

  // 3) Gruppen in Kategorie-Reihenfolge ans Ende des gepinnten Bereichs schieben, fremde Gruppen danach
  const fresh = (await chrome.tabs.query({ windowId })).sort(byIndex);
  const pinnedCount = fresh.filter((t) => t.pinned).length;

  const groupOrder = groupedCats.map((c) => ownGroup.get(c));
  const orderedOwn = new Set(groupOrder);
  const firstIndex = new Map();
  for (const t of fresh) {
    if (t.groupId !== NO_GROUP && !firstIndex.has(t.groupId)) firstIndex.set(t.groupId, t.index);
  }
  const foreign = [...firstIndex.keys()]
    .filter((id) => !orderedOwn.has(id))
    .sort((a, b) => firstIndex.get(a) - firstIndex.get(b));

  let target = pinnedCount;
  for (const gid of [...groupOrder, ...foreign]) {
    const size = fresh.filter((t) => t.groupId === gid).length;
    if (!size) continue;
    await withRetry(() => chrome.tabGroups.move(gid, { index: target }));
    if (orderedOwn.has(gid)) {
      await sortRuns(await chrome.tabs.query({ windowId, groupId: gid }), ctx, () => true);
    }
    target += size;
  }

  // 4) Übrige, ungruppierte Tabs am Ende sortieren
  await sortRuns(await chrome.tabs.query({ windowId }), ctx, (t) => t.groupId === NO_GROUP);
}

async function doSort(windowId) {
  const settings = await getSettings();
  if (!settings.features.sort) return { ok: false, reason: 'disabled' };

  let win;
  try {
    win = await chrome.windows.get(windowId);
  } catch {
    return { ok: false, reason: 'no-window' };
  }
  if (win.type !== 'normal') return { ok: false, reason: 'window-type' };

  const mode = settings.sort.mode;
  const cats = parseCategories(settings.sort.categories);
  const entry = (t) => {
    const url = tabUrl(t);
    return {
      tab: t,
      id: t.id,
      index: t.index,
      cat: categorize(url, cats),
      name: siteName(url),
      title: t.title || ''
    };
  };
  const ctx = { cats, cmp: makeComparator(mode), entry, settings };

  const tabs = await chrome.tabs.query({ windowId });
  if (settings.features.groups && mode !== 'name') {
    await sortWithGroups(windowId, tabs, ctx);
  } else {
    await sortWithoutGroups(tabs, ctx);
  }
  return { ok: true };
}

async function sortWindow(windowId) {
  if (sortingWindows.has(windowId)) return { ok: false, reason: 'busy' };
  sortingWindows.add(windowId);
  try {
    return await doSort(windowId);
  } catch (e) {
    console.warn('Sorting failed:', e);
    return { ok: false, reason: 'error', error: String(e && e.message ? e.message : e) };
  } finally {
    sortingWindows.delete(windowId);
  }
}

async function scheduleAutoSort(windowId) {
  if (windowId == null || windowId < 0) return;
  const s = await getSettings();
  if (!s.features.sort || !s.sort.auto) return;
  const delay = Math.min(Math.max(Number(s.sort.delayMs) || 1500, 300), 10000);
  clearTimeout(sortTimers.get(windowId));
  sortTimers.set(
    windowId,
    setTimeout(async function fire() {
      sortTimers.delete(windowId);
      if (sortingWindows.has(windowId)) {
        sortTimers.set(windowId, setTimeout(fire, 500));
        return;
      }
      await sortWindow(windowId);
    }, delay)
  );
}

async function ungroupCategoryGroups(windowId) {
  const s = await getSettings();
  const names = new Set(parseCategories(s.sort.categories).map((c) => c.name));
  const groups = await chrome.tabGroups.query({ windowId });
  let count = 0;
  for (const g of groups) {
    if (!names.has(g.title)) continue;
    const tabs = await chrome.tabs.query({ groupId: g.id });
    if (tabs.length) {
      await chrome.tabs.ungroup(tabs.map((t) => t.id));
      count += tabs.length;
    }
  }
  return { ok: true, count };
}

// ================================================================ Ereignisse

chrome.tabs.onRemoved.addListener((tabId, removeInfo) => {
  if (removeInfo.isWindowClosing) closingWindows.add(removeInfo.windowId);
  serialize(() => handlePinnedRemoved(tabId, removeInfo)).catch((e) => console.warn(e));
});

chrome.tabs.onReplaced.addListener((addedId, removedId) => {
  serialize(async () => {
    const pins = await getPins();
    if (pins[removedId]) {
      pins[addedId] = pins[removedId];
      delete pins[removedId];
      await setPins(pins);
    }
    await syncPins();
  }).catch((e) => console.warn(e));
});

chrome.tabs.onCreated.addListener((tab) => {
  if (tab.pinned) serialize(syncPins).catch((e) => console.warn(e));
  scheduleAutoSort(tab.windowId);
});

chrome.tabs.onUpdated.addListener((tabId, changeInfo, tab) => {
  if (Object.prototype.hasOwnProperty.call(changeInfo, 'pinned') || (tab.pinned && changeInfo.url)) {
    serialize(syncPins).catch((e) => console.warn(e));
  }
  if (!tab.pinned && (changeInfo.url || changeInfo.status === 'complete')) {
    scheduleAutoSort(tab.windowId);
  }
});

chrome.tabs.onMoved.addListener((tabId, moveInfo) => {
  serialize(syncPins).catch((e) => console.warn(e));
});
chrome.tabs.onDetached.addListener(() => {
  serialize(syncPins).catch((e) => console.warn(e));
});
chrome.tabs.onAttached.addListener((tabId, info) => {
  serialize(syncPins).catch((e) => console.warn(e));
  scheduleAutoSort(info.newWindowId);
});

// Beim Browserstart wacht der Service Worker auf; das Zuordnen und Zurücksetzen übernimmt initPins.
chrome.runtime.onStartup.addListener(() => {
  ensureInit();
});

chrome.runtime.onInstalled.addListener(() => {
  serialize(syncPins).catch((e) => console.warn(e));
});

chrome.windows.onRemoved.addListener((windowId) => {
  closingWindows.add(windowId);
});

// Zuordnung so früh wie möglich beginnen, wenn der Service Worker startet.
ensureInit();

// Wurde der Service Worker beendet, bevor gepinnte Tabs eines geschlossenen Fensters übernommen waren: nachholen.
getOrphans()
  .then((orphans) => {
    if (orphans.length) scheduleRehome(500);
  })
  .catch(() => {});

chrome.commands.onCommand.addListener((command, tab) => {
  (async () => {
    const windowId = tab && tab.windowId != null ? tab.windowId : (await chrome.windows.getLastFocused()).id;
    if (command === 'sort-tabs') {
      const r = await sortWindow(windowId);
      flash(r.ok ? '✓' : '!');
    } else if (!tab) {
      return;
    } else if (command === 'reset-all-pinned') {
      const r = await serialize(resetAllPinned);
      flash(r.count ? '↺' : '✓');
    } else if (command === 'reset-pinned-tab') {
      const r = await serialize(() => resetPinned(tab.id));
      flash(r.ok ? '↺' : '!');
    } else if (command === 'set-pinned-home') {
      const r = await serialize(() => setHome(tab.id));
      flash(r.ok ? '⌂' : '!');
    } else if (command === 'close-pinned-for-real') {
      await serialize(() => closeForReal(tab.id));
    }
  })().catch((e) => console.warn(e));
});

async function handleMessage(msg) {
  switch (msg && msg.type) {
    case 'sortNow': {
      const windowId = msg.windowId != null ? msg.windowId : (await chrome.windows.getLastFocused()).id;
      return sortWindow(windowId);
    }
    case 'ungroupAll': {
      const windowId = msg.windowId != null ? msg.windowId : (await chrome.windows.getLastFocused()).id;
      return ungroupCategoryGroups(windowId);
    }
    case 'resetPinned':
      return serialize(() => resetPinned(msg.tabId));
    case 'resetAllPinned':
      return serialize(resetAllPinned);
    case 'setHome':
      return serialize(() => setHome(msg.tabId, msg.home));
    case 'closeForReal':
      return serialize(() => closeForReal(msg.tabId));
    case 'listPins':
      return serialize(listPins);
    case 'getPinInfo': {
      const list = await serialize(listPins);
      const info = list.find((p) => p.tabId === msg.tabId);
      return { ok: true, pinned: Boolean(info), info: info || null };
    }
    default:
      return { ok: false, reason: 'unknown-message' };
  }
}

chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  handleMessage(msg).then(sendResponse, (e) => sendResponse({ ok: false, error: String(e && e.message ? e.message : e) }));
  return true;
});

// ================================================================ Bild-in-Bild

// Eigener Listener, damit das Skript ohne Umweg direkt aus dem Tastendruck heraus startet.
chrome.commands.onCommand.addListener((command, tab) => {
  if (command !== 'toggle-pip') return;
  (async () => {
    const settings = await getSettings();
    if (!settings.features.pip) return flash(getLang() === 'de' ? 'aus' : 'off');
    if (!tab) [tab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
    if (!tab || tab.id == null) return;
    const r = await togglePip(tab.id);
    if (!r.ok) flash('!');
  })().catch((e) => console.warn(e));
});

chrome.contextMenus.onClicked.addListener((info, tab) => {
  onPipMenuClick(info, tab);
});

async function syncPip() {
  const settings = await getSettings();
  syncPipMenu(settings.features.pip);
  await syncPipAuto(settings.features.pipAuto);
}

chrome.runtime.onInstalled.addListener(() => syncPip().catch((e) => console.warn(e)));
chrome.runtime.onStartup.addListener(() => syncPip().catch((e) => console.warn(e)));
chrome.permissions.onAdded.addListener(() => syncPip().catch((e) => console.warn(e)));
chrome.permissions.onRemoved.addListener(() => syncPip().catch((e) => console.warn(e)));
chrome.storage.onChanged.addListener((changes, area) => {
  if (area === 'local' && changes.lang) {
    // Menütitel neu in der gewählten Sprache anlegen
    applyLang(changes.lang.newValue);
    syncPip().catch((e) => console.warn(e));
    return;
  }
  if (area !== 'local' || !changes.settings) return;
  const a = (changes.settings.oldValue || {}).features || {};
  const b = (changes.settings.newValue || {}).features || {};
  if (a.pip !== b.pip || a.pipAuto !== b.pipAuto) syncPip().catch((e) => console.warn(e));
});
