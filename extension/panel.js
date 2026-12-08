// Anpassen-Panel der Startseite. Alle Bedienelemente sind deklarativ beschrieben
// und werden mit den Einstellungen synchron gehalten.

import { h, icon, WIDGETS } from './widgets.js';
import { FONT_PRESETS, SEARCH_ENGINES, getPath, zeniumLook } from './shared.js';

// ---------------------------------------------------------------- Bausteine

const toggle = (path, label, o = {}) => ({ kind: 'toggle', path, label, ...o });
const range = (path, label, min, max, step, unit = '', o = {}) => ({ kind: 'range', path, label, min, max, step, unit, ...o });
const select = (path, label, options, o = {}) => ({ kind: 'select', path, label, options, ...o });
const color = (path, label, o = {}) => ({ kind: 'color', path, label, ...o });
const text = (path, label, o = {}) => ({ kind: 'text', path, label, ...o });
const custom = (build, o = {}) => ({ kind: 'custom', build, ...o });
const note = (t, o = {}) => ({ kind: 'note', text: t, ...o });

const fontOptions = (withInherit) => [
  ...(withInherit ? [['inherit', 'Wie die Seite (Darstellung)']] : []),
  ...Object.entries(FONT_PRESETS).map(([k, p]) => [k, p.label])
];

const isImg = (s) => s.background.type === 'image' || s.background.type === 'url';
const isGlass = (s) => s.background.type === 'glass';
const scaleRow = (id, min = 50, max = 300) => range(`widgets.${id}.scale`, 'Größe', min, max, 5, ' %');

// Transparenz eines Elements: Deckkraft des ganzen Elements und optional eigene Deckkraft der Hinterlegung
const looks = (id, { surface = true } = {}) => [
  range(`widgets.${id}.opacity`, 'Deckkraft des Elements', 5, 100, 5, ' %'),
  ...(surface
    ? [
        toggle(`widgets.${id}.ownSurface`, 'Eigene Deckkraft der Hinterlegung'),
        range(`widgets.${id}.surfaceOpacity`, 'Deckkraft der Hinterlegung', 0, 100, 5, ' %', { when: (s) => s.widgets[id].ownSurface })
      ]
    : [])
];
const isVert = (s) => s.widgets.recent.orientation === 'vertical';
const isManual = (s) => s.widgets.recent.fit === 'manual';

function sections() {
  return [
    {
      id: 'background',
      title: 'Hintergrund',
      rows: [
        select('background.type', 'Art', [
          ['auto', 'Automatisch (hell/dunkel)'],
          ['color', 'Farbe'],
          ['gradient', 'Farbverlauf'],
          ['image', 'Eigenes Bild'],
          ['url', 'Bild aus dem Internet (URL)'],
          ['glass', 'Durchsichtig (mit Zenium-Glas)']
        ]),
        note(
          'Die Seite wird exakt in der Leistenfarbe gefüllt. Durchsichtig wird sie nur, wenn Zenium mit genau dieser Farbe läuft. Ohne Zenium siehst du nur eine Fläche in Leistenfarbe.',
          { when: isGlass }
        ),
        color('background.key', 'Leistenfarbe (wie in Zenium)', { when: isGlass }),
        custom(keyPicker, { when: isGlass }),
        color('background.color', 'Farbe', { when: (s) => s.background.type === 'color' || s.background.type === 'gradient' }),
        color('background.color2', 'Zweite Farbe', { when: (s) => s.background.type === 'gradient' }),
        range('background.angle', 'Winkel', 0, 360, 5, '°', { when: (s) => s.background.type === 'gradient' }),
        custom(imageUpload, { when: (s) => s.background.type === 'image' }),
        text('background.url', 'Bild-URL', { placeholder: 'https://…', when: (s) => s.background.type === 'url' }),
        select(
          'background.fit',
          'Bildanpassung',
          [
            ['cover', 'Füllen'],
            ['contain', 'Einpassen'],
            ['center', 'Originalgröße, mittig'],
            ['tile', 'Kacheln']
          ],
          { when: isImg }
        ),
        range('background.blur', 'Unschärfe', 0, 40, 1, ' px', { when: isImg }),
        range('background.dim', 'Abdunkeln', 0, 90, 5, ' %', { when: (s) => !isGlass(s) })
      ]
    },
    {
      id: 'theme',
      title: 'Darstellung',
      rows: [
        custom(zeniumButton),
        select('page.scheme', 'Farbschema', [
          ['auto', 'Wie das System'],
          ['light', 'Hell'],
          ['dark', 'Dunkel']
        ]),
        toggle('page.textAuto', 'Textfarbe passend zum Farbschema'),
        color('page.textColor', 'Textfarbe', { when: (s) => !s.page.textAuto }),
        color('page.accent', 'Akzentfarbe'),
        select('page.fontPreset', 'Schriftart', fontOptions(false)),
        text('page.customFont', 'Name der Schrift (muss installiert sein)', { placeholder: 'z. B. Inter', when: (s) => s.page.fontPreset === 'custom' }),
        select('page.surface', 'Hinterlegung der Elemente', [
          ['glass', 'Glas (unscharf)'],
          ['solid', 'Fläche'],
          ['none', 'Keine']
        ]),
        range('page.surfaceOpacity', 'Deckkraft der Hinterlegung (alle Elemente)', 0, 100, 5, ' %', { when: (s) => s.page.surface !== 'none' }),
        range('page.surfaceBlur', 'Unschärfe des Glases', 0, 60, 1, ' px', { when: (s) => s.page.surface === 'glass' }),
        note('Jedes Element kann in seinem Abschnitt eine eigene Deckkraft bekommen.'),
        range('page.menuOpacity', 'Deckkraft von Menüs, Vorschlägen und diesem Panel', 20, 100, 5, ' %'),
        range('page.radius', 'Eckenradius', 0, 32, 1, ' px'),
        toggle('page.textShadow', 'Textschatten (besser lesbar auf Bildern)'),
        range('page.padding', 'Randabstand', 0, 120, 4, ' px'),
        toggle('page.snap', 'Beim Verschieben einrasten'),
        toggle('page.avoidOverlap', 'Kein Überlappen bei kleinem Fenster (Elemente werden kleiner)'),
        toggle('page.overlapPush', 'Dabei zuerst ausweichen (auseinanderschieben)', { when: (s) => s.page.avoidOverlap }),
        note('Tipp: Alt gedrückt halten, um ohne Einrasten zu verschieben. Pfeiltasten verschieben ein ausgewähltes Element fein, mit Shift in großen Schritten.'),
        select('page.editButton', 'Anpassen-Knopf unten rechts', [
          ['hover', 'Beim Überfahren der Ecke'],
          ['always', 'Immer sichtbar'],
          ['hidden', 'Ausgeblendet (über das Popup erreichbar)']
        ])
      ]
    },
    {
      id: 'clock',
      widget: true,
      title: WIDGETS.clock.label,
      rows: [
        toggle('widgets.clock.enabled', 'Anzeigen'),
        toggle('widgets.clock.show24h', '24-Stunden-Format'),
        toggle('widgets.clock.showSeconds', 'Sekunden anzeigen'),
        select('widgets.clock.dateMode', 'Datum', [
          ['long', 'Mittwoch, 14. Oktober'],
          ['full', 'Mittwoch, 14. Oktober 2026'],
          ['short', 'Mi., 14. Okt.'],
          ['numeric', '14.10.2026'],
          ['off', 'Ausblenden']
        ]),
        select('widgets.clock.locale', 'Sprache', [
          ['auto', 'Wie der Browser'],
          ['de-DE', 'Deutsch'],
          ['en-GB', 'Englisch (UK)'],
          ['en-US', 'Englisch (US)']
        ]),
        select('widgets.clock.fontPreset', 'Schriftart', fontOptions(true)),
        text('widgets.clock.customFont', 'Name der Schrift', { placeholder: 'z. B. JetBrains Mono', when: (s) => s.widgets.clock.fontPreset === 'custom' }),
        range('widgets.clock.size', 'Größe', 24, 400, 2, ' px'),
        range('widgets.clock.weight', 'Stärke', 100, 900, 100, ''),
        range('widgets.clock.letterSpacing', 'Zeichenabstand', -10, 40, 1, ' px'),
        toggle('widgets.clock.colorAuto', 'Farbe wie Text'),
        color('widgets.clock.color', 'Farbe', { when: (s) => !s.widgets.clock.colorAuto }),
        range('widgets.clock.opacity', 'Deckkraft des Elements', 5, 100, 5, ' %')
      ]
    },
    {
      id: 'greeting',
      widget: true,
      title: WIDGETS.greeting.label,
      rows: [
        toggle('widgets.greeting.enabled', 'Anzeigen'),
        text('widgets.greeting.name', 'Dein Name', { placeholder: 'optional' }),
        text('widgets.greeting.template', 'Text', { placeholder: '{gruss}, {name}' }),
        note('<code>{gruss}</code> wird je nach Tageszeit zu „Guten Morgen“, „Guten Tag“, „Guten Abend“ oder „Gute Nacht“, <code>{name}</code> zu deinem Namen.', { html: true }),
        scaleRow('greeting'),
        ...looks('greeting', { surface: false })
      ]
    },
    {
      id: 'search',
      widget: true,
      title: WIDGETS.search.label,
      rows: [
        toggle('widgets.search.enabled', 'Anzeigen'),
        select('widgets.search.engine', 'Suchmaschine', Object.entries(SEARCH_ENGINES).map(([k, e]) => [k, e.label])),
        text('widgets.search.customUrl', 'Such-URL', { placeholder: 'https://example.com/?q=%s', when: (s) => s.widgets.search.engine === 'custom' }),
        note('<code>%s</code> wird durch den Suchbegriff ersetzt.', { html: true, when: (s) => s.widgets.search.engine === 'custom' }),
        text('widgets.search.placeholder', 'Platzhaltertext'),
        range('widgets.search.width', 'Breite', 200, 1000, 10, ' px'),
        scaleRow('search'),
        toggle('widgets.search.directUrl', 'Adressen direkt öffnen (z. B. „github.com“)'),
        toggle('widgets.search.suggestBookmarks', 'Vorschläge aus Lesezeichen'),
        toggle('widgets.search.newTab', 'Ergebnisse in neuem Tab öffnen'),
        toggle('widgets.search.autofocus', 'Suchfeld automatisch fokussieren'),
        note('Der Browser setzt den Fokus bei neuen Tabs oft selbst in die Adressleiste. Dann greift das automatische Fokussieren erst nach einem Klick auf die Seite. Alt+Enter öffnet immer in einem neuen Tab.'),
        toggle('widgets.search.remember', 'Suchbegriffe merken (für „Letzte Suchen“)'),
        toggle('widgets.search.showRecent', 'Letzte Suchen / Seiten unter dem Suchfeld anzeigen'),
        toggle('widgets.search.suggestRecent', 'Beim Tippen passende Einträge vorschlagen'),
        custom(searchRecentSource, { when: (s) => s.widgets.search.showRecent || s.widgets.search.suggestRecent }),
        toggle('widgets.search.recentPerDomain', 'Besuchte Seiten: nur eine pro Domain', {
          when: (s) => (s.widgets.search.showRecent || s.widgets.search.suggestRecent) && s.widgets.search.recentSource !== 'searches'
        }),
        range('widgets.search.recentCount', 'Anzahl unter dem Suchfeld', 1, 12, 1, '', { when: (s) => s.widgets.search.showRecent }),
        note('Tastatur: Tab springt vom Suchfeld zu den Einträgen darunter, Pfeiltasten wechseln, Enter öffnet, Entf entfernt, Esc springt zurück ins Suchfeld.', {
          when: (s) => s.widgets.search.showRecent
        }),
        toggle('widgets.search.suggestOwn', 'Eigene Deckkraft für das Vorschlagsfenster'),
        range('widgets.search.suggestOpacity', 'Deckkraft des Vorschlagsfensters', 0, 100, 5, ' %', { when: (s) => s.widgets.search.suggestOwn }),
        note('Ohne eigene Einstellung folgt das Vorschlagsfenster „Darstellung → Deckkraft von Menüs, Vorschlägen und diesem Panel“.'),
        ...looks('search')
      ]
    },
    {
      id: 'bookmarks',
      widget: true,
      title: WIDGETS.bookmarks.label,
      rows: [
        toggle('widgets.bookmarks.enabled', 'Anzeigen'),
        select('widgets.bookmarks.dock', 'Platzierung', [
          ['top', 'Oben angedockt (wie die Browser-Leiste)'],
          ['bottom', 'Unten angedockt'],
          ['free', 'Frei verschiebbar']
        ]),
        select('widgets.bookmarks.folderId', 'Ordner', (api) => [
          ['', 'Lesezeichenleiste'],
          ...api
            .folders()
            .filter((f) => f.id !== api.barId())
            .map((f) => [f.id, `${' '.repeat(f.depth)}${f.title}`])
        ]),
        select('widgets.bookmarks.display', 'Anzeige', [
          ['both', 'Symbol und Name'],
          ['icons', 'Nur Symbole'],
          ['text', 'Nur Namen']
        ]),
        select(
          'widgets.bookmarks.align',
          'Ausrichtung',
          [
            ['start', 'Links'],
            ['center', 'Mittig']
          ],
          { when: (s) => s.widgets.bookmarks.dock !== 'free' }
        ),
        toggle('widgets.bookmarks.barBackground', 'Leiste hinterlegen'),
        range('widgets.bookmarks.maxWidth', 'Maximale Breite', 20, 100, 5, ' %', { when: (s) => s.widgets.bookmarks.dock === 'free' }),
        range('widgets.bookmarks.scale', 'Größe', 70, 200, 5, ' %'),
        toggle('widgets.bookmarks.newTab', 'Lesezeichen in neuem Tab öffnen'),
        ...looks('bookmarks'),
        note('Ordner öffnen sich als Menü. Passt nicht alles in die Leiste, erscheint rechts ein »-Knopf.')
      ]
    },
    {
      id: 'links',
      widget: true,
      title: WIDGETS.links.label,
      rows: [
        toggle('widgets.links.enabled', 'Anzeigen'),
        select('widgets.links.source', 'Inhalt', [
          ['top', 'Meistbesuchte Seiten'],
          ['custom', 'Eigene Links']
        ]),
        custom(linksEditor, { when: (s) => s.widgets.links.source === 'custom' }),
        custom(hiddenReset, { when: (s) => s.widgets.links.source === 'top' }),
        range('widgets.links.count', 'Anzahl', 1, 24, 1, ''),
        range('widgets.links.columns', 'Spalten', 1, 12, 1, ''),
        select('widgets.links.shape', 'Form der Symbole', [
          ['rounded', 'Abgerundet'],
          ['circle', 'Rund']
        ]),
        toggle('widgets.links.showTitles', 'Namen anzeigen'),
        scaleRow('links'),
        toggle('widgets.links.newTab', 'In neuem Tab öffnen'),
        ...looks('links')
      ]
    },
    {
      id: 'recent',
      widget: true,
      title: WIDGETS.recent.label,
      rows: [
        toggle('widgets.recent.enabled', 'Anzeigen'),
        custom(recentSource),
        toggle('widgets.recent.perDomain', 'Nur eine Seite pro Domain', { when: (s) => s.widgets.recent.source === 'visited' }),
        select('widgets.recent.style', 'Darstellung', [
          ['tiles', 'Kacheln (wie Schnellzugriff)'],
          ['list', 'Liste mit vollem Suchbegriff']
        ]),
        select('widgets.recent.orientation', 'Anordnung', [
          ['horizontal', 'Horizontal (Zeile für Zeile)'],
          ['vertical', 'Vertikal (Spalte für Spalte)']
        ]),
        select('widgets.recent.fit', 'Spalten und Zeilen', [
          ['manual', 'Selbst festlegen'],
          ['auto', 'Automatisch an Rahmengröße anpassen']
        ]),
        range('widgets.recent.count', 'Maximale Anzahl', 1, 60, 1, ''),
        range('widgets.recent.cols', 'Einträge pro Zeile', 1, 16, 1, '', { when: (s) => isManual(s) && !isVert(s) }),
        range('widgets.recent.rows', 'Zeilen', 1, 16, 1, '', { when: (s) => isManual(s) && !isVert(s) }),
        range('widgets.recent.rows', 'Einträge pro Spalte', 1, 16, 1, '', { when: (s) => isManual(s) && isVert(s) }),
        range('widgets.recent.cols', 'Spalten', 1, 16, 1, '', { when: (s) => isManual(s) && isVert(s) }),
        range('widgets.recent.width', 'Rahmenbreite', 100, 1600, 10, ' px', { when: (s) => !isManual(s) }),
        range('widgets.recent.height', 'Rahmenhöhe', 60, 1200, 10, ' px', { when: (s) => !isManual(s) }),
        note('Im Bearbeiten-Modus kannst du den Rahmen an der Ecke unten rechts aufziehen. Es werden so viele Spalten und Zeilen gezeigt, wie hineinpassen.', { when: (s) => !isManual(s) }),
        select('widgets.recent.shape', 'Form der Symbole', [
          ['rounded', 'Abgerundet'],
          ['circle', 'Rund']
        ], { when: (s) => s.widgets.recent.style === 'tiles' }),
        scaleRow('recent'),
        toggle('widgets.recent.newTab', 'In neuem Tab öffnen'),
        ...looks('recent'),
        custom(recentClear)
      ]
    },
    {
      id: 'notes',
      widget: true,
      title: WIDGETS.notes.label,
      rows: [
        toggle('widgets.notes.enabled', 'Anzeigen'),
        scaleRow('notes'),
        ...looks('notes'),
        note('Die Notizen werden automatisch gespeichert. Die Größe änderst du durch Ziehen an der unteren rechten Ecke des Notizfelds.')
      ]
    },
    {
      id: 'data',
      title: 'Layout & Sicherung',
      rows: [custom(dataTools)]
    }
  ];
}

// ---------------------------------------------------------------- Bedienelemente

let uid = 0;
const nextId = () => `pn-${++uid}`;

function makeControl(spec, api) {
  if (spec.kind === 'custom') return spec.build(api);

  if (spec.kind === 'note') {
    const p = h('p', { class: 'pn-note' });
    if (spec.html) p.innerHTML = spec.text;
    else p.textContent = spec.text;
    return { el: p };
  }

  const id = nextId();

  if (spec.kind === 'toggle') {
    const input = h('input', { type: 'checkbox', id });
    input.addEventListener('change', () => api.update(spec.path, input.checked));
    const el = h(
      'div',
      { class: 'pn-row' },
      h('label', { class: 'pn-label', for: id, text: spec.label }),
      h('label', { class: 'switch' }, input, h('span', { class: 'track' }))
    );
    return { el, sync: (s) => (input.checked = Boolean(getPath(s, spec.path))) };
  }

  if (spec.kind === 'range') {
    const input = h('input', { type: 'range', id, min: spec.min, max: spec.max, step: spec.step });
    const out = h('output', { class: 'pn-out', for: id });
    const show = (v) => (out.textContent = `${v}${spec.unit}`);
    input.addEventListener('input', () => {
      show(input.value);
      api.update(spec.path, Number(input.value));
    });
    const el = h(
      'div',
      { class: 'pn-col' },
      h('div', { class: 'pn-labelrow' }, h('label', { class: 'pn-label', for: id, text: spec.label }), out),
      input
    );
    return {
      el,
      sync: (s) => {
        const v = getPath(s, spec.path);
        if (document.activeElement !== input) input.value = String(v);
        show(v);
      }
    };
  }

  if (spec.kind === 'select') {
    const sel = h('select', { id });
    let sig = '';
    const fill = () => {
      const opts = typeof spec.options === 'function' ? spec.options(api) : spec.options;
      const next = JSON.stringify(opts);
      if (next === sig) return;
      sig = next;
      sel.replaceChildren(...opts.map(([v, l]) => h('option', { value: v, text: l })));
    };
    fill();
    sel.addEventListener('change', () => api.update(spec.path, sel.value));
    const el = h('div', { class: 'pn-col' }, h('label', { class: 'pn-label', for: id, text: spec.label }), sel);
    return {
      el,
      sync: (s) => {
        fill();
        const v = String(getPath(s, spec.path));
        if (![...sel.options].some((o) => o.value === v)) sel.append(h('option', { value: v, text: '(nicht mehr vorhanden)' }));
        sel.value = v;
      }
    };
  }

  if (spec.kind === 'color') {
    const input = h('input', { type: 'color', id });
    input.addEventListener('input', () => api.update(spec.path, input.value));
    const el = h('div', { class: 'pn-row' }, h('label', { class: 'pn-label', for: id, text: spec.label }), input);
    return { el, sync: (s) => (input.value = getPath(s, spec.path)) };
  }

  if (spec.kind === 'text') {
    const input = h('input', { type: 'text', id, placeholder: spec.placeholder || '', spellcheck: 'false' });
    input.addEventListener('input', () => api.update(spec.path, input.value));
    const el = h('div', { class: 'pn-col' }, h('label', { class: 'pn-label', for: id, text: spec.label }), input);
    return {
      el,
      sync: (s) => {
        if (document.activeElement !== input) input.value = getPath(s, spec.path);
      }
    };
  }

  throw new Error('Unbekanntes Bedienelement: ' + spec.kind);
}

// ---------------------------------------------------------------- Sonderelemente

function blobToDataUrl(blob) {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(r.result);
    r.onerror = () => reject(r.error);
    r.readAsDataURL(blob);
  });
}

// Verkleinert große Bilder, damit sie zuverlässig gespeichert werden können.
async function compressImage(file, max = 2560, quality = 0.86) {
  const bmp = await createImageBitmap(file);
  const scale = Math.min(1, max / Math.max(bmp.width, bmp.height));
  const w = Math.max(1, Math.round(bmp.width * scale));
  const hh = Math.max(1, Math.round(bmp.height * scale));
  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = hh;
  canvas.getContext('2d').drawImage(bmp, 0, 0, w, hh);
  bmp.close();
  const blob = await new Promise((res) => canvas.toBlob(res, 'image/jpeg', quality));
  if (!blob) throw new Error('encode');
  return blobToDataUrl(blob);
}

// Leistenfarbe für den Durchsichtig-Modus: RGB-Eingabe (wie Zenium sie anzeigt) und Pipette.
function keyPicker(api) {
  const id = nextId();
  const input = h('input', { type: 'text', id, placeholder: '30, 32, 32', spellcheck: 'false' });
  const status = h('div', { class: 'pn-status', role: 'status' });
  const toHex = (r, g, b) => '#' + [r, g, b].map((v) => v.toString(16).padStart(2, '0')).join('');
  const toRgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)).join(', ');
  input.addEventListener('change', () => {
    const p = input.value.split(/[^0-9]+/).filter(Boolean).map(Number);
    if (p.length === 3 && p.every((v) => v >= 0 && v <= 255)) {
      api.update('background.key', toHex(...p));
      status.textContent = '';
    } else {
      status.textContent = 'Bitte drei Zahlen von 0 bis 255 eingeben, z. B. 30, 32, 32.';
    }
  });
  const pick = h('button', {
    class: 'pn-btn',
    type: 'button',
    text: 'Aus der Tableiste aufnehmen …',
    onclick: async () => {
      if (!('EyeDropper' in window)) {
        status.textContent = 'Die Pipette wird von diesem Browser nicht unterstützt.';
        return;
      }
      try {
        const { sRGBHex } = await new EyeDropper().open();
        api.update('background.key', sRGBHex.toLowerCase());
        status.textContent = 'Übernommen. Prüfe, ob der Wert mit Zenium (Glas › Leistenfarbe) übereinstimmt.';
      } catch {
        /* abgebrochen */
      }
    }
  });
  const el = h(
    'div',
    { class: 'pn-col' },
    h('label', { class: 'pn-label', for: id, text: 'Leistenfarbe als RGB' }),
    input,
    h('div', { class: 'pn-btns' }, pick),
    h('p', {
      class: 'pn-note',
      text: 'Pipette nur bei ausgeschaltetem Glas benutzen (Strg+Alt+T), sonst nimmt sie die Glasfarbe statt der echten Leistenfarbe auf.'
    }),
    status
  );
  return {
    el,
    sync: (s) => {
      if (document.activeElement !== input) input.value = toRgb(s.background.key || '#1e2020');
    }
  };
}

function imageUpload(api) {
  const file = h('input', { type: 'file', accept: 'image/*', hidden: true });
  const thumb = h('div', { class: 'pn-thumb' });
  const status = h('div', { class: 'pn-status', role: 'status' });
  const pick = h('button', { class: 'pn-btn', type: 'button', text: 'Bild auswählen …', onclick: () => file.click() });
  const remove = h('button', {
    class: 'pn-btn',
    type: 'button',
    text: 'Entfernen',
    onclick: async () => {
      await api.setBgImage('');
      status.textContent = '';
    }
  });
  file.addEventListener('change', async () => {
    const f = file.files && file.files[0];
    file.value = '';
    if (!f) return;
    status.textContent = 'Wird verarbeitet …';
    try {
      const data = await compressImage(f);
      await api.setBgImage(data);
      status.textContent = `Gespeichert (${Math.round((data.length * 0.75) / 1024)} KB).`;
    } catch {
      status.textContent = 'Das Bild konnte nicht geladen werden.';
    }
  });
  const el = h('div', { class: 'pn-col' }, h('span', { class: 'pn-label', text: 'Bild' }), thumb, h('div', { class: 'pn-btns' }, pick, remove), status, file);
  let last = null;
  return {
    el,
    sync: () => {
      const img = api.bgImage();
      if (img === last) return;
      last = img;
      thumb.style.backgroundImage = img ? `url(${JSON.stringify(img)})` : '';
      thumb.classList.toggle('empty', !img);
      remove.disabled = !img;
    }
  };
}

function normalizeLink(u) {
  const v = String(u || '').trim();
  if (!v) return '';
  if (/^[a-z][a-z0-9+.-]*:/i.test(v)) return v;
  return 'https://' + v;
}

function linksEditor(api) {
  const list = h('div', { class: 'pn-links' });
  const items = () => api.settings.widgets.links.items.map((i) => ({ title: i.title || '', url: i.url || '' }));
  const commit = (next) => api.update('widgets.links.items', next);
  let lastSig = '';

  const render = () => {
    const cur = items();
    lastSig = JSON.stringify(cur);
    list.replaceChildren(
      ...cur.map((it, i) => {
        const title = h('input', { type: 'text', value: it.title, placeholder: 'Name (optional)', 'aria-label': `Name von Link ${i + 1}` });
        const url = h('input', { type: 'text', value: it.url, placeholder: 'https://…', spellcheck: 'false', 'aria-label': `Adresse von Link ${i + 1}` });
        title.addEventListener('input', () => {
          const next = items();
          next[i].title = title.value;
          commit(next);
        });
        url.addEventListener('input', () => {
          const next = items();
          next[i].url = url.value;
          commit(next);
        });
        url.addEventListener('change', () => {
          const n = normalizeLink(url.value);
          if (n !== url.value) {
            url.value = n;
            const next = items();
            next[i].url = n;
            commit(next);
          }
        });
        const move = (d) => {
          const next = items();
          const j = i + d;
          if (j < 0 || j >= next.length) return;
          [next[i], next[j]] = [next[j], next[i]];
          commit(next);
          render();
        };
        const del = () => {
          const next = items();
          next.splice(i, 1);
          commit(next);
          render();
        };
        const btn = (ic, label, fn, disabled) =>
          h('button', { class: 'pn-btn icon', type: 'button', title: label, 'aria-label': label, onclick: fn, disabled }, icon(ic));
        return h(
          'div',
          { class: 'pn-link' },
          h('div', { class: 'pn-link-fields' }, title, url),
          h(
            'div',
            { class: 'pn-link-actions' },
            btn('up', 'Nach oben', () => move(-1), i === 0),
            btn('down', 'Nach unten', () => move(1), i === cur.length - 1),
            btn('trash', 'Entfernen', del)
          )
        );
      })
    );
  };

  const add = h('button', {
    class: 'pn-btn',
    type: 'button',
    onclick: () => {
      commit([...items(), { title: '', url: '' }]);
      render();
      const inputs = list.querySelectorAll('input');
      if (inputs.length) inputs[inputs.length - 1].focus();
    }
  }, icon('plus'), 'Link hinzufügen');
  const fromTop = h('button', {
    class: 'pn-btn',
    type: 'button',
    text: 'Meistbesuchte übernehmen',
    title: 'Ersetzt die Liste durch die aktuell meistbesuchten Seiten',
    onclick: () => {
      const top = api.topSites().slice(0, 12).map((s) => ({ title: s.title || '', url: s.url }));
      if (!top.length) return;
      commit(top);
      render();
    }
  });

  const el = h('div', { class: 'pn-col' }, h('span', { class: 'pn-label', text: 'Eigene Links' }), list, h('div', { class: 'pn-btns' }, add, fromTop));
  return {
    el,
    sync: (s) => {
      if (list.contains(document.activeElement)) return;
      const sig = JSON.stringify(s.widgets.links.items.map((i) => ({ title: i.title || '', url: i.url || '' })));
      if (sig !== lastSig) render();
    }
  };
}

// Auswahlfeld, das für bestimmte Werte erst die Berechtigung „Verlauf lesen“ anfragt.
function historySelect(path, label, options, needsHistory, noteText) {
  return (api) => {
    const id = nextId();
    const sel = h('select', { id }, options.map(([v, t]) => h('option', { value: v, text: t })));
    const status = h('div', { class: 'pn-status', role: 'status' });
    sel.addEventListener('change', async () => {
      const value = sel.value;
      if (needsHistory(value)) {
        let ok = false;
        try {
          ok = await chrome.permissions.request({ permissions: ['history'] });
        } catch {
          ok = false;
        }
        if (!ok) {
          sel.value = String(getPath(api.settings, path));
          status.textContent = 'Ohne Zugriff auf den Verlauf geht das nicht. Die bisherige Auswahl bleibt.';
          return;
        }
      }
      status.textContent = '';
      api.update(path, value);
    });
    const el = h(
      'div',
      { class: 'pn-col' },
      h('label', { class: 'pn-label', for: id, text: label }),
      sel,
      noteText ? h('p', { class: 'pn-note', text: noteText }) : null,
      status
    );
    return { el, sync: (st) => (sel.value = String(getPath(st, path))) };
  };
}

const HISTORY_NOTE =
  'Für den Verlauf fragt der Browser einmal nach der Berechtigung. Er wird nur auf diesem Rechner gelesen (letzte 30 Tage). Als Suchen erkannt werden Google, Bing, DuckDuckGo, Ecosia, Startpage, Brave, Perplexity, Kagi, Yahoo, Qwant und YouTube.';

const recentSource = historySelect(
  'widgets.recent.source',
  'Quelle',
  [
    ['page', 'Suchen über diese Startseite'],
    ['all', 'Suchen: zusätzlich aus dem Browserverlauf (auch Adressleiste)'],
    ['visited', 'Zuletzt besuchte Webseiten']
  ],
  (v) => v !== 'page',
  HISTORY_NOTE
);

const searchRecentSource = historySelect(
  'widgets.search.recentSource',
  'Unter dem Suchfeld und in den Vorschlägen zeigen',
  [
    ['searches', 'Letzte Suchen'],
    ['visited', 'Zuletzt besuchte Webseiten'],
    ['mixed', 'Beides gemischt (neueste zuerst)']
  ],
  (v) => v !== 'searches',
  'Letzte Suchen stammen aus der Quelle, die unter „Letzte Suchen“ eingestellt ist. Besuchte Seiten brauchen die Berechtigung „Verlauf lesen“.'
);

function recentClear(api) {
  const status = h('div', { class: 'pn-status', role: 'status' });
  const btn = h('button', {
    class: 'pn-btn',
    type: 'button',
    text: 'Liste leeren',
    onclick: async () => {
      await api.clearRecent();
      status.textContent = 'Liste geleert (Suchen und besuchte Seiten). Der Browserverlauf selbst bleibt unverändert.';
      clearTimeout(btn._t);
      btn._t = setTimeout(() => (status.textContent = ''), 4000);
    }
  });
  const el = h(
    'div',
    { class: 'pn-col' },
    h('p', { class: 'pn-note', text: 'Einzelne Einträge entfernst du über das ×, das beim Überfahren erscheint.' }),
    h('div', { class: 'pn-btns' }, btn),
    status
  );
  return { el };
}

function hiddenReset(api) {
  const btn = h('button', { class: 'pn-btn', type: 'button', onclick: () => api.update('widgets.links.hidden', []) });
  const el = h(
    'div',
    { class: 'pn-col' },
    h('p', { class: 'pn-note', text: 'Einzelne Seiten blendest du über das × aus, das beim Überfahren einer Kachel erscheint.' }),
    h('div', { class: 'pn-btns' }, btn)
  );
  return {
    el,
    sync: (s) => {
      const n = s.widgets.links.hidden.length;
      btn.textContent = n ? `${n} ausgeblendete wieder anzeigen` : 'Keine Seiten ausgeblendet';
      btn.disabled = !n;
    }
  };
}

// Startseite in einem Schritt wie Zenium aussehen lassen (Akzent, Schrift, Ecken, Glas).
// Ändert nur Darstellungswerte, Hintergrund und Elemente bleiben wie sie sind.
function zeniumButton(api) {
  const status = h('div', { class: 'pn-status', role: 'status' });
  const btn = h('button', {
    class: 'pn-btn primary',
    type: 'button',
    text: 'Übernehmen',
    onclick: () => {
      const dark = document.documentElement.dataset.scheme !== 'light';
      for (const [path, value] of Object.entries(zeniumLook(dark))) api.update(path, value);
      status.textContent = 'Zenium-Stil übernommen. Einzelwerte kannst du unten weiter anpassen.';
      clearTimeout(btn.t);
      btn.t = setTimeout(() => (status.textContent = ''), 5000);
    }
  });
  const el = h(
    'div',
    { class: 'pn-col' },
    h(
      'div',
      { class: 'pn-zen' },
      h('span', { class: 'pn-zen-badge', text: 'Z' }),
      h(
        'div',
        { class: 'pn-zen-text' },
        h('div', { class: 'pn-zen-title', text: 'Zenium-Stil' }),
        h('div', { class: 'pn-note', text: 'Windows-Akzent, Segoe UI, Ecken 8 px, Acrylglas' })
      ),
      btn
    ),
    status
  );
  return { el };
}

function dataTools(api) {
  const status = h('div', { class: 'pn-status', role: 'status' });
  const say = (t) => {
    status.textContent = t;
    clearTimeout(say.t);
    say.t = setTimeout(() => (status.textContent = ''), 4000);
  };

  const resetLayout = h('button', {
    class: 'pn-btn',
    type: 'button',
    text: 'Positionen und Größen zurücksetzen',
    onclick: () => {
      api.resetLayout();
      say('Positionen zurückgesetzt.');
    }
  });

  let armed = false;
  let armTimer = null;
  const resetAll = h('button', {
    class: 'pn-btn danger',
    type: 'button',
    text: 'Startseite komplett zurücksetzen',
    onclick: () => {
      if (!armed) {
        armed = true;
        resetAll.textContent = 'Wirklich zurücksetzen? Nochmal klicken';
        armTimer = setTimeout(() => {
          armed = false;
          resetAll.textContent = 'Startseite komplett zurücksetzen';
        }, 4000);
        return;
      }
      clearTimeout(armTimer);
      armed = false;
      resetAll.textContent = 'Startseite komplett zurücksetzen';
      api.resetAll();
      say('Startseite zurückgesetzt.');
    }
  });

  const exp = h('button', {
    class: 'pn-btn',
    type: 'button',
    text: 'Exportieren',
    onclick: async () => {
      await api.exportData();
      say('Sicherung heruntergeladen.');
    }
  });
  const file = h('input', { type: 'file', accept: 'application/json,.json', hidden: true });
  const imp = h('button', { class: 'pn-btn', type: 'button', text: 'Importieren …', onclick: () => file.click() });
  file.addEventListener('change', async () => {
    const f = file.files && file.files[0];
    file.value = '';
    if (!f) return;
    try {
      await api.importData(JSON.parse(await f.text()));
      say('Sicherung eingespielt.');
    } catch {
      say('Diese Datei ist keine gültige Sicherung.');
    }
  });

  const el = h(
    'div',
    { class: 'pn-col' },
    h('div', { class: 'pn-btns' }, resetLayout, resetAll),
    h('p', { class: 'pn-note', text: 'Die Sicherung enthält alle Einstellungen der Erweiterung, deine Notizen und das Hintergrundbild.' }),
    h('div', { class: 'pn-btns' }, exp, imp),
    status,
    file
  );
  return { el };
}

// ---------------------------------------------------------------- Panel

export function createPanel(el, api) {
  el.replaceChildren();
  const side = (() => {
    try {
      return localStorage.getItem('panelSide') === 'left';
    } catch {
      return false;
    }
  })();
  el.classList.toggle('left', side);

  const sideBtn = h(
    'button',
    {
      class: 'pn-btn icon',
      type: 'button',
      title: 'Panel auf die andere Seite',
      'aria-label': 'Panel auf die andere Seite verschieben',
      onclick: () => {
        const left = !el.classList.contains('left');
        el.classList.toggle('left', left);
        try {
          localStorage.setItem('panelSide', left ? 'left' : 'right');
        } catch {
          /* egal */
        }
      }
    },
    icon('swap')
  );
  const doneBtn = h('button', { class: 'pn-btn primary', type: 'button', text: 'Fertig', onclick: () => api.close() });

  el.append(
    h('div', { class: 'pn-head' }, h('h2', { text: 'Startseite anpassen' }), h('div', { class: 'pn-head-actions' }, sideBtn, doneBtn)),
    h('p', { class: 'pn-hint', text: 'Elemente auf der Seite anklicken und ziehen, um sie zu verschieben. Esc beendet die Bearbeitung.' })
  );
  const body = h('div', { class: 'pn-body' });
  el.append(body);

  const controls = [];
  const secs = {};
  for (const sec of sections()) {
    const badge = sec.widget ? h('span', { class: 'pn-badge' }) : null;
    const details = h(
      'details',
      { class: 'pn-sec', 'data-sec': sec.id },
      h('summary', {}, h('span', { class: 'pn-sec-title', text: sec.title }), badge, icon('chevronRight', 'ico pn-chev'))
    );
    const content = h('div', { class: 'pn-sec-body' });
    for (const spec of sec.rows) {
      const c = makeControl(spec, api);
      c.when = spec.when;
      content.append(c.el);
      controls.push(c);
    }
    details.append(content);
    body.append(details);
    secs[sec.id] = { details, badge, widget: sec.widget };
  }

  function refresh() {
    const s = api.settings;
    for (const c of controls) {
      if (c.when) c.el.hidden = !c.when(s);
      if (c.sync) c.sync(s);
    }
    for (const [id, sec] of Object.entries(secs)) {
      if (!sec.widget) continue;
      const on = s.widgets[id].enabled;
      sec.badge.textContent = on ? 'An' : 'Aus';
      sec.badge.classList.toggle('off', !on);
    }
  }

  function focusSection(id) {
    const sec = secs[id];
    if (!sec) return;
    sec.details.open = true;
    sec.details.classList.remove('flash');
    void sec.details.offsetWidth;
    sec.details.classList.add('flash');
    sec.details.scrollIntoView({ block: 'start', behavior: 'smooth' });
  }

  function setOpen(on) {
    el.hidden = !on;
    if (on) refresh();
  }

  refresh();
  return { refresh, focusSection, setOpen };
}
