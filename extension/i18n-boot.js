// Läuft vor dem ersten Zeichnen: blendet den Seiteninhalt aus, bis die Sprache geladen und
// übersetzt ist (i18n.js blendet wieder ein). Sicherheitshalber nach 1,5 s in jedem Fall.
(function () {
  var r = document.documentElement;
  var l = null;
  try {
    l = localStorage.getItem('lang');
  } catch (e) {
    /* kein Speicher */
  }
  r.lang = l || 'en';
  r.classList.add('i18n-wait');
  var s = document.createElement('style');
  s.textContent = 'html.i18n-wait body{visibility:hidden}';
  document.head.appendChild(s);
  setTimeout(function () {
    r.classList.remove('i18n-wait');
  }, 1500);
})();
