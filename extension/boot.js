// Läuft vor dem ersten Zeichnen: übernimmt Farbschema und Hintergrund der letzten Sitzung,
// damit die Startseite beim Öffnen nicht kurz hell aufblitzt.
(function () {
  var r = document.documentElement;
  var scheme = null;
  try {
    var b = JSON.parse(localStorage.getItem('ntBoot') || 'null');
    if (b) {
      scheme = b.scheme;
      if (b.bg) r.style.background = b.bg;
    }
  } catch (e) {
    /* kein Schnappschuss */
  }
  r.setAttribute('data-scheme', scheme || (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'));
})();
