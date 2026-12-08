// Bild-in-Bild (Picture-in-Picture) für Videos in Helium.
//  - Tastenkürzel "toggle-pip" (Standard Alt+P), Popup-Knopf, Rechtsklick auf ein Video
//  - Auto-PiP beim Tabwechsel (optional): meldet Chromium per Media Session, dass die Seite
//    Bild-in-Bild kann; Chromium öffnet das Fenster beim Tabwechsel dann selbst.
// Eine Erweiterung darf PiP nur nach einer Nutzeraktion öffnen (Kürzel, Klick). Deshalb wird
// das Skript direkt aus diesen Ereignissen heraus eingeschleust.

import { t } from './i18n.js';

const AUTO_ID = 'helium-pip-auto';
const MENU_ID = 'helium-pip-video';
export const PIP_ORIGINS = { origins: ['<all_urls>'] };

// Läuft im Tab (in jedem Frame). Muss eigenständig sein, da es serialisiert wird.
function togglePipInPage(srcUrl) {
  try {
    if (document.pictureInPictureElement) {
      document.exitPictureInPicture();
      return 'exit';
    }
    if (!document.pictureInPictureEnabled) return 'unsupported';
    const vids = [...document.querySelectorAll('video')].filter((v) => v.readyState > 0);
    const area = (v) => {
      const r = v.getBoundingClientRect();
      return r.width * r.height;
    };
    let pick = null;
    if (srcUrl) pick = vids.find((v) => v.currentSrc === srcUrl || v.src === srcUrl) || null;
    if (!pick) {
      const playing = vids.filter((v) => !v.paused && !v.ended);
      const pool = playing.length ? playing : window === top ? vids : [];
      pick = pool.sort((a, b) => area(b) - area(a))[0] || null;
    }
    if (!pick) return 'none';
    // Manche Seiten sperren PiP per Attribut; das hebt die Erweiterung auf.
    pick.removeAttribute('disablepictureinpicture');
    pick.disablePictureInPicture = false;
    pick.requestPictureInPicture().catch((e) => console.debug('[Helium PiP]', e.message));
    return 'enter';
  } catch (e) {
    return 'error';
  }
}

// Bild-in-Bild im Tab umschalten. Gibt zurück, ob irgendwo ein Video gefunden wurde.
export async function togglePip(tabId, frameId, srcUrl) {
  const target = frameId != null ? { tabId, frameIds: [frameId] } : { tabId, allFrames: true };
  try {
    const res = await chrome.scripting.executeScript({ target, func: togglePipInPage, args: [srcUrl || null] });
    const results = res.map((r) => r.result);
    if (results.includes('exit')) return { ok: true, state: 'exit' };
    if (results.includes('enter')) return { ok: true, state: 'enter' };
    return { ok: false, reason: 'no-video' };
  } catch (e) {
    return { ok: false, reason: 'blocked', error: e.message };
  }
}

// ---------------------------------------------------------------- Rechtsklick-Menü

export function syncPipMenu(enabled) {
  chrome.contextMenus.remove(MENU_ID, () => {
    void chrome.runtime.lastError;
    if (enabled) chrome.contextMenus.create({ id: MENU_ID, title: t('Bild-in-Bild'), contexts: ['video'] }, () => void chrome.runtime.lastError);
  });
}

export function onPipMenuClick(info, tab) {
  if (info.menuItemId !== MENU_ID || !tab || tab.id == null) return false;
  togglePip(tab.id, info.frameId, info.srcUrl);
  return true;
}

// ---------------------------------------------------------------- Auto-PiP

export async function syncPipAuto(enabled) {
  const has = enabled && (await chrome.permissions.contains(PIP_ORIGINS));
  const existing = await chrome.scripting.getRegisteredContentScripts({ ids: [AUTO_ID] });
  if (has && !existing.length) {
    await chrome.scripting.registerContentScripts([
      { id: AUTO_ID, js: ['pip-auto.js'], matches: ['<all_urls>'], allFrames: true, runAt: 'document_start', world: 'MAIN', persistAcrossSessions: true }
    ]);
  } else if (!has && existing.length) {
    await chrome.scripting.unregisterContentScripts({ ids: [AUTO_ID] });
  }
}
