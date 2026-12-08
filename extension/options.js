import { getSettings, patchSettings, mergeSettings, defaultCategories, parseCategories, applyAccent, setLanguage } from './shared.js';
import { getLang } from './i18n.js';

const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];

let settings = null;
const saveTimers = new Map();
const statusEl = $('#status');
let statusTimer = null;

function say(text, kind = 'ok') {
  statusEl.textContent = text;
  statusEl.className = 'status ' + kind;
  clearTimeout(statusTimer);
  if (text) statusTimer = setTimeout(() => say(''), 2500);
}

const send = (msg) => chrome.runtime.sendMessage(msg);

// ------------------------------------------------------------------ Bindings

const split = (path) => path.split('.');
const getVal = (path) => {
  const [sec, key] = split(path);
  return settings[sec][key];
};
const setLocal = (path, value) => {
  const [sec, key] = split(path);
  settings[sec][key] = value;
};

function readValue(el) {
  if (el.type === 'checkbox') return el.checked;
  if (el.type === 'number' || el.type === 'range') return Number(el.value);
  return el.value;
}

function writeValue(el, value) {
  if (el.type === 'checkbox') el.checked = Boolean(value);
  else el.value = value;
}

function updateOutput(el) {
  const out = el.parentElement && el.parentElement.querySelector('output.val');
  if (out) out.textContent = el.value + (out.dataset.unit || '');
}

function queueSave(path, value) {
  const [sec, key] = split(path);
  clearTimeout(saveTimers.get(path));
  saveTimers.set(
    path,
    setTimeout(async () => {
      saveTimers.delete(path);
      try {
        await patchSettings(sec, { [key]: value });
        say('Gespeichert');
      } catch {
        say('Speichern fehlgeschlagen', 'err');
      }
    }, 200)
  );
}

function bindAll() {
  for (const el of $$('[data-s]')) {
    writeValue(el, getVal(el.dataset.s));
    updateOutput(el);
  }
  $('#f-pipAuto').checked = Boolean(settings.features.pipAuto);
  updateDerived();
}

function updateDerived() {
  const featSort = settings.features.sort;
  $('#s-auto').disabled = !featSort;
  $('#s-delay').disabled = !featSort || !settings.sort.auto;
  $('#s-min').disabled = !featSort || !settings.features.groups || settings.sort.mode === 'name';
  const cats = parseCategories(settings.sort.categories);
  $('#f-pipAuto').disabled = !settings.features.pip;
  $('#cat-count').textContent = `${cats.length} Kategorien erkannt`;
}

document.addEventListener('input', (e) => {
  const el = e.target.closest && e.target.closest('[data-s]');
  if (!el) return;
  const value = readValue(el);
  if (typeof value === 'number' && Number.isNaN(value)) return;
  const path = el.dataset.s;
  setLocal(path, value);
  updateOutput(el);
  updateDerived();
  queueSave(path, value);
});

// ------------------------------------------------------------------ Bild-in-Bild beim Tabwechsel
// Zugriff auf alle Seiten wird erst beim Einschalten erfragt (muss direkt im Klick passieren).

$('#f-pipAuto').addEventListener('change', async (e) => {
  const box = e.target;
  let on = box.checked;
  if (on) {
    try {
      on = await chrome.permissions.request({ origins: ['<all_urls>'] });
    } catch {
      on = false;
    }
    if (!on) say('Ohne Zugriff auf alle Seiten geht Auto-Bild-in-Bild nicht', 'err');
  } else {
    chrome.permissions.remove({ origins: ['<all_urls>'] }).catch(() => {});
  }
  box.checked = on;
  setLocal('features.pipAuto', on);
  queueSave('features.pipAuto', on);
});

// ------------------------------------------------------------------ Kategorien & Sortieren

$('#cats-reset').addEventListener('click', () => {
  setLocal('sort.categories', defaultCategories());
  queueSave('sort.categories', defaultCategories());
  bindAll();
});

const REASONS = {
  disabled: 'Sortieren ist ausgeschaltet.',
  busy: 'Es wird gerade sortiert.',
  'window-type': 'Dieses Fenster kann nicht sortiert werden.'
};

async function activeWindowId() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  return tab ? tab.windowId : undefined;
}

async function flushSaves() {
  for (const path of [...saveTimers.keys()]) {
    clearTimeout(saveTimers.get(path));
    saveTimers.delete(path);
    const [sec, key] = split(path);
    await patchSettings(sec, { [key]: getVal(path) });
  }
}

$('#sort-now').addEventListener('click', async () => {
  await flushSaves();
  const r = await send({ type: 'sortNow', windowId: await activeWindowId() });
  say(r.ok ? 'Tabs sortiert' : REASONS[r.reason] || r.error || 'Sortieren fehlgeschlagen', r.ok ? 'ok' : 'err');
});

$('#ungroup-now').addEventListener('click', async () => {
  await flushSaves();
  const r = await send({ type: 'ungroupAll', windowId: await activeWindowId() });
  say(r.ok ? `${r.count} Tabs aus Gruppen gelöst` : r.error || 'Das hat nicht geklappt', r.ok ? 'ok' : 'err');
});

$('#open-newtab').addEventListener('click', () => {
  chrome.tabs.create({ url: chrome.runtime.getURL('newtab.html#anpassen') });
});

// ------------------------------------------------------------------ Gepinnte Tabs

function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  Object.assign(node, props);
  node.append(...children);
  return node;
}

async function loadPins() {
  const box = $('#pins');
  let list;
  try {
    list = await send({ type: 'listPins' });
  } catch {
    list = null;
  }
  box.replaceChildren();
  if (!Array.isArray(list)) {
    box.append(el('div', { className: 'empty', textContent: 'Die Liste konnte nicht geladen werden.' }));
    return;
  }
  if (!list.length) {
    box.append(el('div', { className: 'empty', textContent: 'Keine gepinnten Tabs vorhanden. Rechtsklick auf einen Tab → „Anpinnen“.' }));
    return;
  }
  for (const pin of list) {
    const input = el('input', { type: 'text', value: pin.home, spellcheck: false });
    input.setAttribute('aria-label', 'Start-URL');
    const save = el('button', { type: 'button', textContent: 'Speichern' });
    const reset = el('button', { type: 'button', textContent: 'Zurücksetzen' });

    save.addEventListener('click', async () => {
      const r = await send({ type: 'setHome', tabId: pin.tabId, home: input.value });
      if (r.ok) {
        input.value = r.home;
        say('Start-URL gespeichert');
      } else {
        say(r.reason === 'invalid-url' ? 'Ungültige URL' : 'Das hat nicht geklappt', 'err');
      }
    });
    reset.addEventListener('click', async () => {
      const r = await send({ type: 'resetPinned', tabId: pin.tabId });
      say(r.ok ? 'Tab zurückgesetzt' : 'Das hat nicht geklappt', r.ok ? 'ok' : 'err');
      setTimeout(loadPins, 600);
    });

    box.append(
      el(
        'div',
        { className: 'pin-row' },
        el(
          'div',
          {},
          el('div', { className: 'pin-title', textContent: pin.title || pin.url, title: pin.title }),
          el('div', { className: 'pin-sub', textContent: pin.url, title: pin.url })
        ),
        input,
        el('div', { className: 'pin-actions' }, save, reset)
      )
    );
  }
}

$('#pins-refresh').addEventListener('click', loadPins);
$('#pins-reset-all').addEventListener('click', async () => {
  const r = await send({ type: 'resetAllPinned' });
  if (!r.ok) return say('Das hat nicht geklappt', 'err');
  say(r.total ? `${r.count} von ${r.total} gepinnten Tabs zurückgesetzt` : 'Keine gepinnten Tabs vorhanden');
  setTimeout(loadPins, 700);
});

// ------------------------------------------------------------------ Start

// ------------------------------------------------------------------ Sprache

$('#lang-select').value = getLang();
$('#lang-select').addEventListener('change', async (e) => {
  await flushSaves();
  await setLanguage(e.target.value); // die Seite lädt sich danach selbst neu
});

async function init() {
  settings = await getSettings();
  $('#lang-select').value = getLang();
  applyAccent(settings.page.accent);
  initNav();
  bindAll();
  loadPins();
}

chrome.storage.onChanged.addListener((changes, area) => {
  if (area !== 'local' || !changes.settings || !settings) return;
  if (saveTimers.size) return;
  const next = mergeSettings(changes.settings.newValue);
  if (JSON.stringify(next) !== JSON.stringify(settings)) {
    settings = next;
    bindAll();
  }
});

// ------------------------------------------------------------------ Navigation (wie Zenium)

function initNav() {
  const items = $$('.nav-item');
  const mark = (id) => items.forEach((a) => a.classList.toggle('active', a.getAttribute('href') === '#' + id));
  const secs = items.map((a) => document.getElementById(a.getAttribute('href').slice(1))).filter(Boolean);
  if (!secs.length) return;
  const update = () => {
    // Am Seitenende den letzten Bereich markieren, sonst den obersten erreichten
    if (innerHeight + scrollY >= document.documentElement.scrollHeight - 4) return mark(secs[secs.length - 1].id);
    let cur = secs[0];
    for (const s of secs) if (s.getBoundingClientRect().top <= 120) cur = s;
    mark(cur.id);
  };
  for (const a of items) {
    a.addEventListener('click', (e) => {
      const t = document.getElementById(a.getAttribute('href').slice(1));
      if (!t) return;
      e.preventDefault();
      t.scrollIntoView({ behavior: 'smooth', block: 'start' });
      history.replaceState(null, '', a.getAttribute('href'));
    });
  }
  addEventListener('scroll', update, { passive: true });
  addEventListener('resize', update);
  update();
}

init();
