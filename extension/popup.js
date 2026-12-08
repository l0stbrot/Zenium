import { getSettings, patchSettings, saveSettings, WIDGET_LABELS, applyAccent } from './shared.js';
import { togglePip } from './pip.js';
import { t as tx } from './i18n.js';

const $ = (id) => document.getElementById(id);
const statusEl = $('status');
let statusTimer = null;

function say(text, kind = '') {
  statusEl.textContent = text;
  statusEl.className = 'status ' + kind;
  clearTimeout(statusTimer);
  if (text) statusTimer = setTimeout(() => say(''), 3500);
}

const send = (msg) => chrome.runtime.sendMessage(msg);

const REASONS = {
  disabled: 'Sortieren ist ausgeschaltet.',
  busy: 'Es wird gerade sortiert.',
  'window-type': 'Dieses Fenster kann nicht sortiert werden.',
  'not-pinned': 'Dieser Tab ist nicht gepinnt.',
  'invalid-url': 'Ungültige URL.'
};
const why = (r) => REASONS[r.reason] || r.error || 'Das hat nicht geklappt.';

async function currentTab() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  return tab;
}

async function init() {
  const settings = await getSettings();
  applyAccent(settings.page.accent);
  for (const key of Object.keys(settings.features)) {
    const box = $('f-' + key);
    if (!box) continue;
    box.checked = settings.features[key];
    box.addEventListener('change', async () => {
      await patchSettings('features', { [key]: box.checked });
      say('Gespeichert', 'ok');
    });
  }

  // Elemente der Startseite einzeln ein-/ausschalten
  const chips = $('chips');
  for (const [id, label] of Object.entries(WIDGET_LABELS)) {
    const chip = document.createElement('button');
    chip.className = 'chip';
    chip.type = 'button';
    chip.textContent = label;
    chip.setAttribute('aria-pressed', String(settings.widgets[id].enabled));
    chip.addEventListener('click', async () => {
      const s = await getSettings();
      s.widgets[id].enabled = !s.widgets[id].enabled;
      await saveSettings(s);
      chip.setAttribute('aria-pressed', String(s.widgets[id].enabled));
      say(`${tx(label)} ${s.widgets[id].enabled ? 'eingeblendet' : 'ausgeblendet'}`, 'ok');
    });
    chips.append(chip);
  }

  $('btn-customize').addEventListener('click', () => {
    chrome.tabs.create({ url: chrome.runtime.getURL('newtab.html#anpassen') });
    window.close();
  });

  $('open-options').addEventListener('click', () => {
    chrome.runtime.openOptionsPage();
    window.close();
  });

  $('btn-reset-all').addEventListener('click', async () => {
    const r = await send({ type: 'resetAllPinned' });
    if (!r.ok) return say(why(r), 'err');
    if (!r.total) return say('Keine gepinnten Tabs vorhanden.');
    say(r.count ? `${r.count} von ${r.total} gepinnten Tabs zurückgesetzt` : 'Alle gepinnten Tabs stehen bereits auf ihrer Start-URL', 'ok');
  });

  $('btn-sort').addEventListener('click', async () => {
    const tab = await currentTab();
    const r = await send({ type: 'sortNow', windowId: tab && tab.windowId });
    say(r.ok ? 'Tabs sortiert' : why(r), r.ok ? 'ok' : 'err');
  });

  $('btn-ungroup').addEventListener('click', async () => {
    const tab = await currentTab();
    const r = await send({ type: 'ungroupAll', windowId: tab && tab.windowId });
    say(r.ok ? `${r.count} Tabs aus Gruppen gelöst` : why(r), r.ok ? 'ok' : 'err');
  });

  // Bild-in-Bild direkt aus dem Klick heraus starten (ohne Umweg über den Hintergrund)
  $('btn-pip').addEventListener('click', async () => {
    const t = await currentTab();
    if (!t) return;
    const r = await togglePip(t.id);
    if (r.ok) return window.close();
    say(r.reason === 'no-video' ? 'Kein Video in diesem Tab gefunden.' : 'Auf dieser Seite nicht möglich.', 'err');
  });
  $('btn-pip').hidden = !settings.features.pip;
  $('f-pip').addEventListener('change', () => ($('btn-pip').hidden = !$('f-pip').checked));

  // Bereich für den aktuellen gepinnten Tab
  const tab = await currentTab();
  if (tab && tab.pinned) {
    const info = await send({ type: 'getPinInfo', tabId: tab.id });
    if (info.pinned) {
      $('pin-section').hidden = false;
      $('pin-home').textContent = 'Start-URL: ' + info.info.home;

      $('btn-reset').addEventListener('click', async () => {
        const r = await send({ type: 'resetPinned', tabId: tab.id });
        say(r.ok ? 'Auf Start-URL zurückgesetzt' : why(r), r.ok ? 'ok' : 'err');
      });
      $('btn-sethome').addEventListener('click', async () => {
        const r = await send({ type: 'setHome', tabId: tab.id });
        if (r.ok) $('pin-home').textContent = 'Start-URL: ' + r.home;
        say(r.ok ? 'Neue Start-URL gespeichert' : why(r), r.ok ? 'ok' : 'err');
      });
      $('btn-close').addEventListener('click', async () => {
        await send({ type: 'closeForReal', tabId: tab.id });
        window.close();
      });
    }
  }
}

init();
