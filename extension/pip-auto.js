// Auto-PiP: läuft in der Seite selbst (MAIN world). Meldet Chromium per Media Session, dass die
// Seite Bild-in-Bild kann. Chromium öffnet PiP dann beim Tabwechsel selbst, wenn ein Video mit Ton
// läuft und "Automatisches Bild-im-Bild" für die Seite erlaubt ist. Registriert eine Seite später
// einen eigenen Handler (z. B. Meet), gilt deren Handler.
(() => {
  if (!('mediaSession' in navigator) || !document.pictureInPictureEnabled) return;
  const best = () =>
    [...document.querySelectorAll('video')]
      .filter((v) => !v.paused && !v.ended && v.readyState > 1)
      .sort((a, b) => b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight)[0];
  try {
    navigator.mediaSession.setActionHandler('enterpictureinpicture', async () => {
      const v = best();
      if (!v || document.pictureInPictureElement) return;
      v.removeAttribute('disablepictureinpicture');
      try {
        await v.requestPictureInPicture();
      } catch (_) {}
    });
  } catch (_) {
    // Diese Chromium-Version kennt die Aktion nicht.
  }
})();
