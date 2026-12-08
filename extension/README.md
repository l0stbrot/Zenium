# Tab-Manager & Startseite

Erweiterung für Helium (und andere Chromium-Browser, Manifest V3).

## Installieren / aktualisieren

1. ZIP entpacken (Ordner dauerhaft behalten, der Browser lädt die Dateien von dort).
2. In Helium `helium://extensions` öffnen, **Entwicklermodus** einschalten.
3. **Entpackte Erweiterung laden** → den Ordner `helium-tab-manager` wählen (im Zenium-Repo heißt er `extension`).
   Beim Update: die alten Dateien im Ordner ersetzen und auf der Erweiterungsseite auf ↻ (Neu laden) klicken.
   Deine Einstellungen bleiben erhalten.

## Startseite

Alles lässt sich direkt auf der Startseite einstellen: In einem neuen Tab mit der Maus in die **rechte untere Ecke** fahren
und auf das Regler-Symbol klicken (oder im Popup der Erweiterung „Startseite anpassen …“).

Im Bearbeiten-Modus:
- **Elemente anklicken und ziehen**, um sie zu verschieben. Sie rasten an Rand, Mitte und an anderen Elementen ein
  (Alt gedrückt halten = frei verschieben). Pfeiltasten verschieben fein, mit Shift in großen Schritten.
- Die **Werkzeugleiste** über dem ausgewählten Element: kleiner, größer, ausblenden, Einstellungen.
- **Esc** oder „Fertig“ beendet die Bearbeitung.

Elemente (jedes einzeln ein-/ausschaltbar, auch über die Schalter im Popup):

| Element | Einstellungen |
|---|---|
| Hintergrund | automatisch hell/dunkel, Farbe, Farbverlauf, eigenes Bild (Upload) oder Bild-URL, durchsichtig (mit Zenium-Glas); Bildanpassung, Unschärfe, Abdunkeln |
| Darstellung | Farbschema, Text- und Akzentfarbe, Schriftart, Glas-/Flächen-Hinterlegung mit Deckkraft und Unschärfe, Deckkraft von Menüs und Panel, Eckenradius, Textschatten, Randabstand |
| Uhr | 12/24 h, Sekunden, Datumsformat, Sprache, eigene Schrift, Größe, Stärke, Zeichenabstand, Farbe, Deckkraft |
| Begrüßung | „Guten Morgen/Tag/Abend, Name“, Text frei anpassbar |
| Suche | Standardsuche des Browsers oder Google/DuckDuckGo/Bing/Ecosia/Startpage/Brave/Perplexity/eigene URL, Adressen direkt öffnen, Vorschläge aus Lesezeichen und letzten Suchen/besuchten Seiten, unter dem Suchfeld wahlweise letzte Suchen, zuletzt besuchte Webseiten oder beides (per Tab erreichbar), Breite |
| Lesezeichenleiste | oben/unten angedockt oder frei, beliebiger Ordner, Symbol + Name / nur Symbole / nur Namen, Ordner als Menüs, »-Überlauf |
| Schnellzugriff | meistbesuchte Seiten oder eigene Links, Anzahl, Spalten, Form, Namen |
| Letzte Suchen | Kacheln wie der Schnellzugriff oder Liste, horizontal oder vertikal, Spalten/Zeilen selbst festlegen oder automatisch an einen aufziehbaren Rahmen anpassen; Quelle: Suchen der Startseite, zusätzlich Suchen aus dem Browserverlauf, oder zuletzt besuchte Webseiten (optional nur eine je Domain) |
| Notizen | automatisch gespeichert, Größe per Ziehen |

Jedes Element hat außerdem eine eigene **Deckkraft** und auf Wunsch eine eigene **Deckkraft der Hinterlegung**.

**Letzte Suchen:** Gemerkt werden Suchen über das Suchfeld der Startseite. Mit der Quelle „Zusätzlich aus dem
Browserverlauf“ erscheinen auch Suchen aus der Adressleiste (Google, Bing, DuckDuckGo, Ecosia, Startpage, Brave,
Perplexity, Kagi, Yahoo, Qwant, YouTube; letzte 30 Tage). Dafür fragt der Browser einmal nach der Berechtigung
„Verlauf lesen“; die Daten bleiben auf dem Rechner. Einträge entfernst du über das × beim Überfahren, die ganze Liste
unter „Anpassen → Letzte Suchen“.

Unter „Layout & Sicherung“ lassen sich Positionen zurücksetzen und alle Einstellungen (inkl. Notizen und Bild) als Datei
exportieren und wieder importieren.

## Tab-Funktionen (einzeln schaltbar: Popup oder Einstellungen)

- **Gepinnte Tabs zurücksetzen**: Schließt du einen gepinnten Tab, ist er direkt wieder gepinnt, an derselben Stelle,
  auf seiner Start-URL (die URL, die er beim Anpinnen hatte).
  Echtes Schließen: Rechtsklick → „Lösen“, Button „Wirklich schließen“ im Popup oder ein eigenes Tastenkürzel.
- **Gepinnte Tabs bleiben dauerhaft gespeichert, auch mit mehreren Fenstern**: Schließt du ein Fenster mit gepinnten
  Tabs, während andere Fenster offen bleiben, wandern dessen gepinnte Tabs nach etwa 2 Sekunden ins zuletzt aktive
  Fenster (ohne Doppelte). Stellt der Browser beim Start ein Fenster nicht wieder her (z. B. weil es vor dem Beenden
  einzeln geschlossen wurde), legt die Erweiterung die fehlenden gepinnten Tabs neu an. Dauerhaft entfernt wird ein
  gepinnter Tab nur durch „Lösen“ oder „Wirklich schließen“.
- **Beim Browserstart zurücksetzen**: Nach jedem Neustart des Browsers stehen alle gepinnten Tabs automatisch wieder
  auf ihrer Start-URL. Das passiert auch, wenn die Erweiterung neu geladen oder aktualisiert wird.
- **Alle gepinnten Tabs zurücksetzen** jederzeit per Knopf: im Popup („Gepinnte Tabs zurücksetzen“), in den
  Einstellungen („Alle zurücksetzen“) oder per eigenem Tastenkürzel. Dort lassen sich Start-URLs auch einzeln ändern.
- **Tabs sortieren**: nach Kategorie, dann Name (Domain). Gepinnte Tabs bleiben unverändert. Kategorien in den Einstellungen.
- **Tab-Gruppen je Kategorie**: bildet beim Sortieren pro Kategorie eine Tab-Gruppe. Eigene Gruppen bleiben unberührt.

**Durchsichtig (mit Zenium-Glas):** Die Seite wird exakt in der Leistenfarbe gefüllt (RGB-Eingabe oder Pipette).
Durchsichtig wird sie erst, wenn Zenium mit genau dieser Farbe als Farbschlüssel läuft: Zenium macht jedes Pixel in
dieser Farbe zum Loch im Fenster, dahinter liegt das Acrylic-Glas. Ohne Zenium ist es nur eine Fläche in Leistenfarbe.
Abdunkeln ist in diesem Modus aus. Halbtransparente Kacheln bleiben als getönte Flächen sichtbar, Schrift direkt auf
dem Hintergrund kann leichte Farbsäume bekommen.

## Bild-in-Bild (ab 1.7.0)

- **Alt+P** holt das laufende Video im aktuellen Tab in ein schwebendes Fenster, nochmal Alt+P schließt es. Ist nichts am Laufen, nimmt es das größte Video der Seite.
- **Popup-Knopf „Bild-in-Bild“** und **Rechtsklick auf ein Video → „Bild-in-Bild“** machen dasselbe.
- Seiten, die PiP per `disablepictureinpicture` sperren, werden dabei entsperrt.
- **Bild-in-Bild beim Tabwechsel** (Einstellungen, standardmäßig aus): fragt beim Einschalten nach Zugriff auf alle Seiten und meldet Chromium dann auf jeder Seite, dass sie Bild-in-Bild kann. Das Öffnen beim Tabwechsel macht der Browser selbst; ob Helium das für normale Videos zulässt, hängt von der Chromium-Version und der Seiteneinstellung „Automatisches Bild-im-Bild“ ab.
- Grenzen: Eine Erweiterung darf PiP nur nach Tastendruck oder Klick öffnen. Ohne Auto-Zugriff erreicht Alt+P keine Videos in eingebetteten Fremd-Frames (z. B. YouTube-Einbettung auf einer anderen Seite); mit eingeschaltetem Auto-PiP schon.

## Zenium-Optik (ab 1.8.0)

Popup, Einstellungsseite, Menüs, Werkzeugleiste und Anpassen-Panel sehen aus wie Zenium bzw. die Windows-11-Einstellungen: gleiche Farbwerte (#202020 / #2B2B2B dunkel, #F3F3F3 / #FBFBFB hell), Karten mit Radius 6, Knöpfe und Felder mit Radius 4, Schalter mit Ein/Aus, Segoe UI Variable und Segoe-Fluent-Symbole.
Die Einstellungsseite hat links eine Navigation wie das Zenium-Fenster.
Die Akzentfarbe ist die der Startseite (Darstellung → Akzentfarbe) und gilt auch in Popup und Einstellungen.
Im Anpassen-Panel unter „Darstellung“ setzt **Zenium-Stil → Übernehmen** Akzent, Schrift, Ecken und Acrylglas der Startseite auf Zenium-Werte. Hintergrund (auch „Durchsichtig mit Zenium-Glas“) und Elemente bleiben unverändert.

## Kein Überlappen bei kleinem Fenster (ab 1.9.1)

Wird das Fenster zu klein, überlappen sich Uhr, Suche, Schnellzugriff usw. nicht: Alle frei platzierten Elemente werden gleichmäßig kleiner (bis 30 %), ihre Positionen bleiben. Gespeichert bleibt immer deine Wunschposition und -größe.
Standardmäßig an, ausschaltbar im Anpassen-Panel (Darstellung) und auf der Einstellungsseite (Startseite).
Optional „Dabei zuerst ausweichen“ (Standard aus): Die Elemente schieben sich erst auseinander und werden nur kleiner, wenn das nicht reicht.

## Tastenkürzel

`Alt+Shift+S` (sortieren), `Alt+Shift+R` (gepinnten Tab zurücksetzen).
Weitere unter `helium://extensions/shortcuts` zuweisen.

## Grenzen

- Die Erweiterung **ersetzt** die Standard-Startseite. Die echte Adress- und Lesezeichenleiste des Browsers kann
  eine Erweiterung nicht steuern. Die Leiste und das Suchfeld hier sind eigene Nachbauten auf der Startseite.
- Beim Öffnen eines neuen Tabs setzt der Browser den Fokus oft in die Adressleiste. Dann landet der Cursor erst
  nach einem Klick im Suchfeld.
- Bookmarklets (`javascript:`-Lesezeichen) funktionieren auf dieser Seite nicht.

## Erkennung durch Zenium (ab 1.9.2)
Der Titel der Startseite endet mit zwei unsichtbaren Zeichen (U+2063 U+2060). Helium übernimmt
den Tab-Titel in den Fenstertitel; daran erkennt Zenium mit „Nur auf der Startseite“, dass gerade
die Startseite offen ist, und zeigt nur dann das Glas. Im Tab sieht man davon nichts.
