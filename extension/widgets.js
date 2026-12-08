// Elemente der Startseite: Uhr, Begrüßung, Suche, Lesezeichenleiste, Schnellzugriff, Notizen.
// Jedes Element rendert in einen eigenen Container (body) und kennt nur seine eigene Konfiguration.

import { fontCss, WIDGET_LABELS } from './shared.js';
import { t } from './i18n.js';

// ================================================================ DOM-Helfer

export function h(tag, props = {}, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props || {})) {
    if (v === undefined || v === null || v === false) continue;
    if (k === 'class') el.className = v;
    else if (k === 'text') el.textContent = v;
    else if (k === 'style') el.style.cssText = v;
    else if (k.startsWith('on') && typeof v === 'function') el.addEventListener(k.slice(2), v);
    else if (k === 'value' || k === 'checked' || k === 'hidden' || k === 'disabled') el[k] = v;
    else el.setAttribute(k, v === true ? '' : String(v));
  }
  for (const c of children.flat()) {
    if (c === undefined || c === null || c === false) continue;
    el.append(c instanceof Node ? c : String(c));
  }
  return el;
}

const SVG = {
  search: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.6-3.6"/></svg>',
  folder: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M3 7.5C3 6.7 3.7 6 4.5 6H9l2 2h8.5c.8 0 1.5.7 1.5 1.5v8c0 .8-.7 1.5-1.5 1.5h-15c-.8 0-1.5-.7-1.5-1.5z"/></svg>',
  chevrons: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 7 5 5-5 5M13 7l5 5-5 5"/></svg>',
  chevronRight: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6 6 6-6 6"/></svg>',
  sliders: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/></svg>',
  minus: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M6 12h12"/></svg>',
  plus: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M12 6v12M6 12h12"/></svg>',
  eyeOff: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3l18 18M10.6 6.1A9.8 9.8 0 0 1 12 6c5 0 8.5 4.2 9.5 6-.4.8-1.3 2.1-2.6 3.4M6.6 6.7C4.4 8 3 10.1 2.5 12c1 1.8 4.5 6 9.5 6 1.7 0 3.2-.5 4.5-1.2"/><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2"/></svg>',
  close: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M6 6l12 12M18 6 6 18"/></svg>',
  up: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 15 6-6 6 6"/></svg>',
  down: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>',
  trash: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7h16M9 7V4.5h6V7M6.5 7l1 13h9l1-13"/></svg>',
  swap: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M7 7h13l-3-3M17 17H4l3 3"/></svg>',
  tabs: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><rect x="3" y="7" width="14" height="13" rx="2"/><path d="M7 4h12a2 2 0 0 1 2 2v10"/></svg>',
  history: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 12a8.5 8.5 0 1 0 2.6-6.1"/><path d="M3.5 4.5v4h4"/><path d="M12 7.5V12l3 2"/></svg>',
  grip: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M20 11 11 20M20 16l-4 4"/></svg>'
};

export function icon(name, cls = 'ico') {
  const s = document.createElement('span');
  s.className = cls;
  s.setAttribute('aria-hidden', 'true');
  s.innerHTML = SVG[name] || '';
  return s;
}

export const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));

export const hostOf = (u) => {
  try {
    const url = new URL(u);
    return url.hostname.replace(/^www\./, '') || url.protocol.replace(':', '');
  } catch {
    return String(u || '');
  }
};

export function faviconUrl(pageUrl, size = 32) {
  try {
    const u = new URL(chrome.runtime.getURL('/_favicon/'));
    u.searchParams.set('pageUrl', pageUrl);
    u.searchParams.set('size', String(size));
    return u.href;
  } catch {
    return '';
  }
}

export function favImg(pageUrl, size = 32, cls = 'fav') {
  const letter = () => h('span', { class: cls + ' letter', text: (hostOf(pageUrl)[0] || '?').toUpperCase() });
  const src = faviconUrl(pageUrl, size);
  if (!src) return letter();
  const img = h('img', { class: cls, alt: '', src, draggable: 'false', decoding: 'async' });
  img.addEventListener('error', () => img.replaceWith(letter()), { once: true });
  return img;
}

const setText = (el, t) => {
  if (el.textContent !== t) el.textContent = t;
};

const isWeb = (url) => /^https?:/i.test(url);

// Links: normale Webseiten nutzen das native Verhalten (Strg-/Mittelklick usw.),
// Browser-Seiten (helium://, chrome:// …) werden über die Tab-API geöffnet.
function bindLink(a, url, newTabPref, ctx) {
  a.addEventListener('click', (e) => {
    if (e.button !== 0) return;
    if (/^javascript:/i.test(url)) {
      e.preventDefault();
      return;
    }
    const mod = e.ctrlKey || e.metaKey || e.shiftKey;
    if (isWeb(url) && (!newTabPref || mod)) return;
    e.preventDefault();
    closeMenus();
    ctx.open(url, { newTab: newTabPref || mod, background: mod && !e.shiftKey });
  });
  a.addEventListener('auxclick', (e) => {
    if (e.button !== 1 || isWeb(url)) return;
    e.preventDefault();
    ctx.open(url, { newTab: true, background: true });
  });
}

// ================================================================ Menüs (Lesezeichen-Ordner)

const menuStack = [];

export function menusOpen() {
  return menuStack.length > 0;
}

export function closeMenus(level = 0) {
  while (menuStack.length > level) {
    const m = menuStack.pop();
    m.el.remove();
    m.anchor.classList.remove('open');
    m.anchor.setAttribute('aria-expanded', 'false');
  }
}

function placeMenu(el, anchor, level, preferUp) {
  const a = anchor.getBoundingClientRect();
  const m = el.getBoundingClientRect();
  const vw = innerWidth;
  const vh = innerHeight;
  let left;
  let top;
  if (level === 0) {
    left = a.left;
    top = preferUp ? a.top - m.height - 4 : a.bottom + 4;
    if (!preferUp && top + m.height > vh - 8 && a.top - m.height - 4 > 8) top = a.top - m.height - 4;
    if (preferUp && top < 8) top = a.bottom + 4;
  } else {
    left = a.right + 2;
    if (left + m.width > vw - 8) left = a.left - m.width - 2;
    top = a.top - 5;
  }
  left = clamp(left, 8, Math.max(8, vw - m.width - 8));
  top = clamp(top, 8, Math.max(8, vh - m.height - 8));
  el.style.left = `${Math.round(left)}px`;
  el.style.top = `${Math.round(top)}px`;
}

export function openMenu(anchor, nodes, opts, level = 0) {
  closeMenus(level);
  const menu = h('div', { class: 'menu', role: 'menu' });
  const links = nodes.filter((n) => n.url && !/^javascript:/i.test(n.url));

  if (!nodes.length) menu.append(h('div', { class: 'menu-empty', text: '(leer)' }));

  let hoverTimer = null;
  for (const n of nodes) {
    if (n.url) {
      const a = h(
        'a',
        { class: 'menu-item', href: n.url, role: 'menuitem', title: n.title ? `${n.title}\n${n.url}` : n.url },
        favImg(n.url, 32, 'fav'),
        h('span', { text: n.title || hostOf(n.url) })
      );
      bindLink(a, n.url, opts.newTab, opts.ctx);
      a.addEventListener('mouseenter', () => {
        clearTimeout(hoverTimer);
        hoverTimer = setTimeout(() => closeMenus(level + 1), 120);
      });
      menu.append(a);
    } else {
      const b = h(
        'button',
        { class: 'menu-item menu-folder', type: 'button', role: 'menuitem', 'aria-haspopup': 'true', 'aria-expanded': 'false' },
        icon('folder', 'ico fav'),
        h('span', { text: n.title || t('(ohne Name)') }),
        icon('chevronRight', 'ico sub')
      );
      const open = () => {
        const already = menuStack[level + 1] && menuStack[level + 1].anchor === b;
        if (!already) openMenu(b, n.children || [], opts, level + 1);
      };
      b.addEventListener('click', (e) => {
        e.stopPropagation();
        open();
      });
      b.addEventListener('mouseenter', () => {
        clearTimeout(hoverTimer);
        hoverTimer = setTimeout(open, 160);
      });
      menu.append(b);
    }
  }

  if (links.length > 1) {
    menu.append(
      h('div', { class: 'menu-sep' }),
      h(
        'button',
        {
          class: 'menu-item menu-all',
          type: 'button',
          onclick: () => {
            closeMenus();
            links.forEach((l) => chrome.tabs.create({ url: l.url, active: false }));
          }
        },
        icon('tabs', 'ico fav'),
        h('span', { text: `Alle ${links.length} in neuen Tabs öffnen` })
      )
    );
  }

  menu.style.left = '-9999px';
  menu.style.top = '0px';
  document.body.append(menu);
  placeMenu(menu, anchor, level, opts.preferUp);
  anchor.classList.add('open');
  anchor.setAttribute('aria-expanded', 'true');
  menuStack.push({ el: menu, anchor });
  return menu;
}

document.addEventListener(
  'pointerdown',
  (e) => {
    if (!menuStack.length) return;
    if (menuStack.some((m) => m.el.contains(e.target) || m.anchor.contains(e.target))) return;
    closeMenus();
  },
  true
);
window.addEventListener('blur', () => closeMenus());
window.addEventListener('resize', () => closeMenus());

// ================================================================ Uhr & Begrüßung

const localeOf = (cfg) => (cfg.locale && cfg.locale !== 'auto' ? cfg.locale : undefined);

const DATE_FORMATS = {
  long: { weekday: 'long', day: 'numeric', month: 'long' },
  full: { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' },
  short: { weekday: 'short', day: 'numeric', month: 'short' },
  numeric: { day: '2-digit', month: '2-digit', year: 'numeric' }
};

function fmtTime(cfg, d) {
  const o = { hour: '2-digit', minute: '2-digit', hour12: !cfg.show24h };
  if (cfg.showSeconds) o.second = '2-digit';
  return new Intl.DateTimeFormat(localeOf(cfg), o).format(d);
}

function fmtDate(cfg, d) {
  return new Intl.DateTimeFormat(localeOf(cfg), DATE_FORMATS[cfg.dateMode] || DATE_FORMATS.long).format(d);
}

function gruss(d) {
  const hr = d.getHours();
  if (hr >= 5 && hr < 11) return t('Guten Morgen');
  if (hr >= 11 && hr < 18) return t('Guten Tag');
  if (hr >= 18 && hr < 23) return t('Guten Abend');
  return t('Gute Nacht');
}

export function greetingText(cfg, d = new Date()) {
  let text = String(cfg.template || '{greeting}');
  const name = String(cfg.name || '').trim();
  if (!name) text = text.replace(/[\s,]*\{name\}/g, '');
  return text.replace(/\{(greeting|gruss)\}/g, gruss(d)).replace(/\{name\}/g, name).trim();
}

const scaleResize = (cfg, dir) => ({ scale: clamp((cfg.scale || 100) + dir * 10, 50, 300) });
const em = (px) => `${px / 16}em`;

// ================================================================ Elemente

export const WIDGET_ORDER = ['greeting', 'clock', 'search', 'links', 'recent', 'notes', 'bookmarks'];

// Ein Eintrag der letzten Suchen: mit gespeicherter Such-URL wird genau diese Suche geöffnet,
// sonst wird mit den Einstellungen des Suchfelds erneut gesucht.
function recentIcon(r, size, cls) {
  return r.url ? favImg(r.url, size, cls) : icon('history', 'ico ' + cls + ' glyph');
}

function removeBtn(cls, label, fn) {
  return h(
    'button',
    {
      class: cls,
      type: 'button',
      title: 'Aus der Liste entfernen',
      'aria-label': `${label} entfernen`,
      onclick: (e) => {
        e.preventDefault();
        e.stopPropagation();
        fn();
      }
    },
    icon('close')
  );
}

function bindRecent(el, r, newTabPref, ctx) {
  el.addEventListener('click', (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const mod = e.ctrlKey || e.metaKey || e.shiftKey;
    ctx.runRecent(r, { newTab: newTabPref || mod, background: mod && !e.shiftKey });
  });
  el.addEventListener('auxclick', (e) => {
    if (e.button !== 1) return;
    e.preventDefault();
    ctx.runRecent(r, { newTab: true, background: true });
  });
}

export const WIDGETS = {
  clock: {
    label: WIDGET_LABELS.clock,
    render(body, cfg) {
      const time = h('div', { class: 'clock-time' });
      const date = h('div', { class: 'clock-date', hidden: cfg.dateMode === 'off' });
      const box = h('div', { class: 'clock' }, time, date);
      box.style.setProperty('--clock-size', `${cfg.size}px`);
      box.style.setProperty('--clock-weight', String(cfg.weight));
      box.style.setProperty('--clock-ls', `${cfg.letterSpacing}px`);
      box.style.fontFamily = fontCss(cfg);
      box.style.color = cfg.colorAuto ? 'var(--text)' : cfg.color;
      body.append(box);
      body._tick = (d = new Date()) => {
        setText(time, fmtTime(cfg, d));
        if (!date.hidden) setText(date, fmtDate(cfg, d));
      };
      body._tick();
    },
    resize: (cfg, dir) => ({ size: clamp(cfg.size + dir * 10, 24, 400) })
  },

  greeting: {
    label: WIDGET_LABELS.greeting,
    render(body, cfg) {
      const el = h('div', { class: 'greeting' });
      body.append(el);
      body._tick = (d = new Date()) => setText(el, greetingText(cfg, d));
      body._tick();
    },
    resize: scaleResize
  },

  search: {
    label: WIDGET_LABELS.search,
    render(body, cfg, ctx) {
      const input = h('input', {
        class: 'search-input',
        type: 'search',
        placeholder: cfg.placeholder || '',
        autocomplete: 'off',
        spellcheck: 'false',
        'aria-label': 'Suchen oder Adresse eingeben',
        enterkeyhint: 'search'
      });
      const list = h('div', { class: 'suggest', role: 'listbox', hidden: true });
      const form = h('form', { class: 'search surface', role: 'search' }, icon('search', 'ico search-ico'), input);
      if (cfg.suggestOwn) {
        list.style.setProperty('--menu-a', String(clamp(cfg.suggestOpacity, 0, 100) / 100));
        list.style.setProperty('--menu-blur', 'var(--surface-blur, 18px)');
        list.classList.add('own');
      }
      body.style.width = em(clamp(cfg.width, 160, 1400));
      body.append(form, list);

      // Letzte Suchen und/oder zuletzt besuchte Seiten als Chips unter dem Suchfeld.
      // Tastatur: Tab im Suchfeld springt zum ersten Chip, Pfeiltasten wechseln,
      // Entf entfernt, Esc springt zurück ins Suchfeld.
      let chips = [];
      if (cfg.showRecent) {
        const entries = ctx.searchRecent.slice(0, clamp(cfg.recentCount, 1, 12));
        if (entries.length) {
          const row = h('div', { class: 'search-recent', role: 'group', 'aria-label': 'Letzte Suchen und besuchte Seiten' });
          entries.forEach((r, i) => {
            const page = r.kind === 'page';
            const chip = h(
              'a',
              {
                class: 'rchip surface' + (page ? ' is-page' : ''),
                href: page ? r.url : '#',
                title: page ? `${r.q}\n${r.url}` : `${r.q}\nErneut suchen`,
                draggable: 'false'
              },
              recentIcon(r, 32, 'rchip-ico'),
              h('span', { class: 'rchip-text', text: r.q })
            );
            bindRecent(chip, r, cfg.newTab, ctx);
            const remove = () => {
              ctx.dismissRecent(r);
              // Nach dem Neuaufbau den Fokus an derselben Stelle halten
              requestAnimationFrame(() => {
                const next = body.querySelectorAll('.rchip');
                const target = next[i] || next[i - 1] || body.querySelector('.search-input');
                if (target) target.focus();
              });
            };
            chip.addEventListener('keydown', (e) => {
              const go = (j) => {
                e.preventDefault();
                if (j < 0) input.focus();
                else if (chips[j]) chips[j].focus();
              };
              if (e.key === 'ArrowRight' || e.key === 'ArrowDown') go(Math.min(i + 1, chips.length - 1));
              else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') go(i - 1);
              else if (e.key === 'Home') go(0);
              else if (e.key === 'End') go(chips.length - 1);
              else if (e.key === 'Escape') {
                e.stopPropagation();
                go(-1);
              } else if (e.key === 'Delete' || e.key === 'Backspace') {
                e.preventDefault();
                remove();
              }
            });
            const x = removeBtn('rchip-x', r.q, remove);
            x.tabIndex = -1;
            chips.push(chip);
            row.append(h('span', { class: 'rchip-wrap' }, chip, x));
          });
          body.append(row);
        }
      }

      // Vorschläge: zuerst passende letzte Suchen, dann Lesezeichen
      let items = [];
      let active = -1;
      let timer = null;
      const hide = () => {
        list.hidden = true;
        items = [];
        active = -1;
      };
      const choose = (it, opts) => {
        hide();
        if (it.kind === 'recent' || it.kind === 'page') ctx.runRecent(it.r, opts);
        else ctx.open(it.b.url, opts);
      };
      const paint = () => {
        list.replaceChildren(
          ...items.map((it, i) =>
            h(
              'div',
              {
                class: 'sg' + (i === active ? ' active' : '') + (it.kind === 'recent' ? ' sg-recent' : ''),
                role: 'option',
                'aria-selected': String(i === active),
                onmousedown: (e) => {
                  e.preventDefault();
                  const mod = e.ctrlKey || e.metaKey || e.button === 1;
                  choose(it, { newTab: cfg.newTab || mod, background: mod });
                }
              },
              it.kind === 'recent'
                ? [icon('history', 'ico fav'), h('span', { class: 'sg-title', text: it.r.q }), h('span', { class: 'sg-url', text: 'Letzte Suche' })]
                : it.kind === 'page'
                  ? [favImg(it.r.url, 32, 'fav'), h('span', { class: 'sg-title', text: it.r.q }), h('span', { class: 'sg-url', text: 'Besucht · ' + hostOf(it.r.url) })]
                  : [
                    favImg(it.b.url, 32, 'fav'),
                    h('span', { class: 'sg-title', text: it.b.title || it.b.url }),
                    h('span', { class: 'sg-url', text: hostOf(it.b.url) })
                  ]
            )
          )
        );
        list.hidden = !items.length;
      };

      // Passende Einträge aus derselben Quelle wie die Chips (Suchen, besuchte Seiten oder beides)
      const recentMatches = (q) => {
        if (!cfg.suggestRecent) return [];
        const ql = q.toLowerCase();
        const text = (r) => (r.kind === 'page' ? `${r.q} ${r.url.replace(/^https?:\/\/(www\.)?/i, '')}` : r.q).toLowerCase();
        const hits = ctx.suggestRecent.filter((r) => r.q.toLowerCase() !== ql && text(r).includes(ql));
        const starts = (r) => Number(r.q.toLowerCase().startsWith(ql) || (r.kind === 'page' && hostOf(r.url).toLowerCase().startsWith(ql)));
        hits.sort((a, b) => starts(b) - starts(a));
        return hits.slice(0, 4).map((r) => ({ kind: r.kind === 'page' ? 'page' : 'recent', r }));
      };

      input.addEventListener('input', () => {
        clearTimeout(timer);
        const q = input.value.trim();
        if (!q) return hide();
        const rec = recentMatches(q);
        const wantBm = cfg.suggestBookmarks && q.length >= 2 && chrome.bookmarks;
        // Eigene Einträge sofort zeigen, Lesezeichen kommen kurz danach dazu
        items = rec;
        active = -1;
        paint();
        if (!wantBm) return;
        timer = setTimeout(async () => {
          let res = [];
          try {
            res = await chrome.bookmarks.search(q);
          } catch {
            res = [];
          }
          if (input.value.trim() !== q) return;
          const bms = res.filter((b) => b.url && !/^javascript:/i.test(b.url)).slice(0, 6 - Math.min(rec.length, 3));
          items = [...rec, ...bms.map((b) => ({ kind: 'bm', b }))];
          active = -1;
          paint();
        }, 90);
      });

      input.addEventListener('keydown', (e) => {
        if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
          if (list.hidden || !items.length) return;
          e.preventDefault();
          const n = items.length;
          active = e.key === 'ArrowDown' ? (active + 1) % n : (active - 1 + n) % n;
          paint();
        } else if (e.key === 'Escape') {
          if (!list.hidden) {
            e.stopPropagation();
            hide();
          }
        } else if (e.key === 'Tab' && !e.shiftKey && chips.length) {
          // Tab springt vom Suchfeld direkt zum ersten Chip
          e.preventDefault();
          hide();
          chips[0].focus();
        } else if (e.key === 'Enter') {
          e.preventDefault();
          const newTab = cfg.newTab || e.altKey || e.ctrlKey || e.metaKey;
          if (active >= 0 && items[active]) {
            choose(items[active], { newTab });
            return;
          }
          const q = input.value.trim();
          if (q) {
            hide();
            ctx.search(q, cfg, newTab);
          }
        }
      });
      input.addEventListener('blur', () => setTimeout(hide, 120));
      form.addEventListener('submit', (e) => e.preventDefault());

      if (ctx.initial && cfg.autofocus) requestAnimationFrame(() => input.focus({ preventScroll: true }));
    },
    resize: scaleResize
  },

  bookmarks: {
    label: WIDGET_LABELS.bookmarks,
    render(body, cfg, ctx) {
      const docked = cfg.dock !== 'free';
      const bar = h('nav', {
        class:
          `bm-bar display-${cfg.display} align-${docked ? cfg.align : 'start'}` +
          (cfg.barBackground ? ' surface' : '') +
          (docked ? ` docked-${cfg.dock}` : ''),
        'aria-label': 'Lesezeichen'
      });
      const list = h('div', { class: 'bm-list' });
      const more = h('button', { class: 'bm-item bm-more', type: 'button', title: 'Weitere Lesezeichen', hidden: true }, icon('chevrons', 'ico bm-ico'));
      bar.append(list, more);
      if (!docked) body.style.maxWidth = `${clamp(cfg.maxWidth, 20, 100)}vw`;
      body.append(bar);

      const nodes = ctx.bookmarkChildren(cfg.folderId);
      if (nodes === null) {
        list.append(h('span', { class: 'bm-empty', text: 'Lesezeichen sind nicht verfügbar.' }));
        return;
      }
      if (!nodes.length) {
        list.append(h('span', { class: 'bm-empty', text: 'Keine Lesezeichen in diesem Ordner.' }));
        return;
      }

      const opts = { newTab: cfg.newTab, ctx, preferUp: cfg.dock === 'bottom' };
      const els = nodes.map((n) => {
        if (n.url) {
          const label = n.title || hostOf(n.url);
          const a = h(
            'a',
            { class: 'bm-item', href: n.url, title: n.title ? `${n.title}\n${n.url}` : n.url, draggable: 'false' },
            favImg(n.url, 32, 'bm-ico fav'),
            h('span', { class: 'bm-label', text: label })
          );
          if (cfg.display === 'icons') a.setAttribute('aria-label', label);
          bindLink(a, n.url, cfg.newTab, ctx);
          a.addEventListener('mouseenter', () => {
            if (menuStack.length && list.contains(menuStack[0].anchor)) closeMenus();
          });
          return a;
        }
        const b = h(
          'button',
          { class: 'bm-item bm-folder', type: 'button', title: n.title || '', 'aria-haspopup': 'true', 'aria-expanded': 'false' },
          icon('folder', 'ico bm-ico'),
          h('span', { class: 'bm-label', text: n.title || t('(ohne Name)') })
        );
        b.addEventListener('click', () => {
          if (menuStack.length && menuStack[0].anchor === b) closeMenus();
          else openMenu(b, n.children || [], opts);
        });
        // Ist bereits ein Menü der Leiste offen, wechselt es beim Überfahren (wie die echte Leiste).
        b.addEventListener('mouseenter', () => {
          if (menuStack.length && menuStack[0].anchor !== b && bar.contains(menuStack[0].anchor)) openMenu(b, n.children || [], opts);
        });
        return b;
      });
      list.append(...els);

      let overflowFrom = els.length;
      more.addEventListener('click', () => {
        if (menuStack.length && menuStack[0].anchor === more) closeMenus();
        else openMenu(more, nodes.slice(overflowFrom), opts);
      });

      const fit = () => {
        els.forEach((e) => (e.hidden = false));
        more.hidden = true;
        overflowFrom = els.length;
        if (list.scrollWidth <= list.clientWidth + 1) return;
        more.hidden = false;
        const avail = list.clientWidth;
        for (let i = 0; i < els.length; i++) {
          if (els[i].offsetLeft + els[i].offsetWidth > avail) {
            overflowFrom = i;
            break;
          }
        }
        els.slice(overflowFrom).forEach((e) => (e.hidden = true));
      };
      let raf = 0;
      const ro = new ResizeObserver(() => {
        cancelAnimationFrame(raf);
        raf = requestAnimationFrame(fit);
      });
      ro.observe(bar);
      body._cleanup.push(() => ro.disconnect());
      requestAnimationFrame(fit);
    },
    resize: (cfg, dir) => ({ scale: clamp((cfg.scale || 100) + dir * 10, 70, 200) })
  },

  links: {
    label: WIDGET_LABELS.links,
    render(body, cfg, ctx) {
      const valid = (i) => i && typeof i.url === 'string' && i.url.trim();
      let items =
        cfg.source === 'custom'
          ? cfg.items.filter(valid)
          : (ctx.topSites || []).filter((s) => !cfg.hidden.includes(s.url));
      items = items.slice(0, clamp(cfg.count, 1, 48));
      const cols = clamp(Math.min(cfg.columns, Math.max(items.length, 1)), 1, 16);
      const grid = h('div', { class: `tiles shape-${cfg.shape}` + (cfg.showTitles ? '' : ' no-titles') });
      grid.style.setProperty('--cols', String(cols));

      if (!items.length) {
        grid.append(
          h('div', {
            class: 'tiles-empty',
            text:
              cfg.source === 'custom'
                ? 'Noch keine Links. Füge sie unter „Anpassen → Schnellzugriff“ hinzu.'
                : 'Noch keine häufig besuchten Seiten.'
          })
        );
      }

      for (const it of items) {
        const url = it.url.trim();
        const title = (it.title || '').trim() || hostOf(url);
        const a = h(
          'a',
          { class: 'tile', href: url, title: `${title}\n${url}`, draggable: 'false' },
          h('span', { class: 'tile-icon surface' }, favImg(url, 64, 'tile-fav')),
          cfg.showTitles ? h('span', { class: 'tile-title', text: title }) : null
        );
        if (!cfg.showTitles) a.setAttribute('aria-label', title);
        bindLink(a, url, cfg.newTab, ctx);
        const wrap = h('div', { class: 'tile-wrap' }, a);
        if (cfg.source === 'top') {
          wrap.append(
            h(
              'button',
              {
                class: 'tile-hide',
                type: 'button',
                title: 'Diese Seite ausblenden',
                'aria-label': `${title} ausblenden`,
                onclick: () => ctx.update('widgets.links.hidden', [...cfg.hidden, it.url])
              },
              icon('close')
            )
          );
        }
        grid.append(wrap);
      }
      body.append(grid);
    },
    resize: scaleResize
  },

  recent: {
    label: WIDGET_LABELS.recent,
    render(body, cfg, ctx) {
      const auto = cfg.fit === 'auto';
      const vertical = cfg.orientation === 'vertical';
      const list = cfg.style === 'list';
      const pages = cfg.source === 'visited';
      const entries = (pages ? ctx.visited : ctx.recent).slice(0, clamp(cfg.count, 1, 60));
      const grid = h('div', { class: `rgrid ${list ? 'style-list' : 'style-tiles'} shape-${cfg.shape} ${vertical ? 'flow-col' : 'flow-row'}` });
      const frame = h('div', { class: 'recent' + (auto ? ' fit-auto' : '') }, grid);
      body.append(frame);

      if (!entries.length) {
        grid.classList.add('is-empty');
        grid.append(
          h('div', {
            class: 'tiles-empty',
            text:
              pages
                ? 'Noch keine besuchten Seiten (oder kein Zugriff auf den Verlauf).'
                : cfg.source === 'all'
                  ? 'Noch keine Suchen gefunden.'
                  : 'Noch keine Suchen. Was du über das Suchfeld suchst, erscheint hier.'
          })
        );
      }

      const els = entries.map((r) => {
        const a = h(
          'a',
          {
            class: list ? 'ritem surface' : 'tile',
            href: r.kind === 'page' ? r.url : '#',
            title: r.kind === 'page' ? `${r.q}\n${r.url}` : `${r.q}\nErneut suchen`,
            draggable: 'false'
          },
          list
            ? [recentIcon(r, 32, 'fav'), h('span', { class: 'ritem-text', text: r.q })]
            : [h('span', { class: 'tile-icon surface' }, recentIcon(r, 64, 'tile-fav')), h('span', { class: 'tile-title', text: r.q })]
        );
        bindRecent(a, r, cfg.newTab, ctx);
        return h('div', { class: 'tile-wrap' }, a, removeBtn('tile-hide', r.q, () => ctx.dismissRecent(r)));
      });
      grid.append(...els);
      body._recent = { frame, grid, els, vertical, auto };
      body._cfg = cfg;

      if (!auto) {
        // Feste Anzahl: horizontal = Einträge pro Zeile × Zeilen, vertikal = Einträge pro Spalte × Spalten
        const cols = clamp(cfg.cols, 1, 24);
        const rows = clamp(cfg.rows, 1, 24);
        const visible = Math.min(els.length, cols * rows);
        els.forEach((el, i) => (el.hidden = i >= visible));
        grid.style.setProperty('--cols', String(vertical ? cols : Math.max(1, Math.min(cols, visible))));
        grid.style.setProperty('--rows', String(vertical ? Math.max(1, Math.min(rows, visible)) : rows));
        return;
      }

      // Automatisch: so viele Spalten/Zeilen, wie in den Rahmen passen
      const fit = () => {
        if (!els.length) return;
        els.forEach((el) => (el.hidden = false));
        grid.style.setProperty('--cols', '1');
        grid.style.setProperty('--rows', '1');
        const cs = getComputedStyle(grid);
        const gx = parseFloat(cs.columnGap) || 0;
        const gy = parseFloat(cs.rowGap) || 0;
        const iw = els[0].offsetWidth || 1;
        const ih = els[0].offsetHeight || 1;
        const fcs = getComputedStyle(frame);
        const W = frame.clientWidth - (parseFloat(fcs.paddingLeft) || 0) - (parseFloat(fcs.paddingRight) || 0);
        const H = frame.clientHeight - (parseFloat(fcs.paddingTop) || 0) - (parseFloat(fcs.paddingBottom) || 0);
        const cols = Math.max(1, Math.floor((W + gx) / (iw + gx)));
        const rows = Math.max(1, Math.floor((H + gy) / (ih + gy)));
        const visible = Math.min(els.length, cols * rows);
        els.forEach((el, i) => (el.hidden = i >= visible));
        if (vertical) {
          grid.style.setProperty('--rows', String(Math.min(rows, visible)));
          grid.style.setProperty('--cols', String(cols));
        } else {
          grid.style.setProperty('--cols', String(Math.min(cols, visible)));
          grid.style.setProperty('--rows', String(rows));
        }
      };
      let raf = 0;
      const ro = new ResizeObserver(() => {
        cancelAnimationFrame(raf);
        raf = requestAnimationFrame(fit);
      });
      ro.observe(frame);
      body._cleanup.push(() => {
        ro.disconnect();
        cancelAnimationFrame(raf);
      });

      // Griff zum Ändern der Rahmengröße (im Bearbeiten-Modus sichtbar). Er sitzt an der Ecke,
      // die vom Ankerpunkt weg zeigt; Ziehen nach außen vergrößert, nach innen verkleinert.
      const handle = h('div', { class: 'rs-handle', title: 'Größe des Rahmens ändern', 'aria-hidden': 'true' }, icon('grip'));
      frame.append(handle);
      const placeHandle = (c) => {
        const left = clamp(c.x, 0, 100) > 50;
        const top = clamp(c.y, 0, 100) > 50;
        handle.className = `rs-handle ${left ? 'at-left' : 'at-right'} ${top ? 'at-top' : 'at-bottom'}`;
      };
      placeHandle(cfg);
      body._placeHandle = placeHandle;
      handle.addEventListener('pointerdown', (e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        e.stopPropagation();
        handle.setPointerCapture(e.pointerId);
        const cur = body._cfg;
        const unit = parseFloat(getComputedStyle(body).fontSize) / 16 || 1;
        const x = clamp(cur.x, 0, 100) / 100;
        const y = clamp(cur.y, 0, 100) / 100;
        const left = x > 0.5;
        const top = y > 0.5;
        // Anteil, um den sich die gezogene Kante bei wachsender Größe bewegt (Anker über x/y in %)
        const shareX = Math.max(0.5, left ? x : 1 - x);
        const shareY = Math.max(0.5, top ? y : 1 - y);
        let w = cur.width;
        let hh = cur.height;
        document.body.classList.add('resizing');
        const move = (ev) => {
          const dx = (ev.clientX - e.clientX) * (left ? -1 : 1);
          const dy = (ev.clientY - e.clientY) * (top ? -1 : 1);
          w = Math.round(clamp(cur.width + dx / shareX / unit, 100, 2400));
          hh = Math.round(clamp(cur.height + dy / shareY / unit, 60, 1600));
          WIDGETS.recent.apply(body, { ...cur, width: w, height: hh });
        };
        const up = () => {
          handle.removeEventListener('pointermove', move);
          handle.removeEventListener('pointerup', up);
          handle.removeEventListener('pointercancel', up);
          document.body.classList.remove('resizing');
          if (w !== cur.width || hh !== cur.height) {
            ctx.updateMany([
              ['widgets.recent.width', w],
              ['widgets.recent.height', hh]
            ]);
          }
        };
        handle.addEventListener('pointermove', move);
        handle.addEventListener('pointerup', up);
        handle.addEventListener('pointercancel', up);
      });

      WIDGETS.recent.apply(body, cfg);
    },
    // Rahmengröße ohne Neuaufbau anwenden (px bei 100 %, skaliert mit der Elementgröße)
    apply(body, cfg) {
      body._cfg = cfg;
      const r = body._recent;
      if (!r || !r.auto) return;
      if (body._placeHandle) body._placeHandle(cfg);
      const unit = parseFloat(getComputedStyle(body).fontSize) / 16 || 1;
      const w = `${Math.round(clamp(cfg.width, 100, 2400) * unit)}px`;
      const hh = `${Math.round(clamp(cfg.height, 60, 1600) * unit)}px`;
      if (r.frame.style.width !== w) r.frame.style.width = w;
      if (r.frame.style.height !== hh) r.frame.style.height = hh;
    },
    resize: scaleResize
  },

  notes: {
    label: WIDGET_LABELS.notes,
    render(body, cfg, ctx) {
      const ta = h('textarea', { class: 'notes surface', placeholder: 'Notizen …', spellcheck: 'true', 'aria-label': 'Notizen' });
      ta.value = ctx.notes;
      ta.addEventListener('input', () => ctx.saveNotes(ta.value));
      body.append(ta);
      body._notes = ta;
      body._setNotes = (t) => {
        if (document.activeElement !== ta && ta.value !== t) ta.value = t;
      };
      WIDGETS.notes.apply(body, cfg);

      // Nur speichern, wenn die Größe wirklich per Ziehen an der Ecke geändert wurde.
      // Gespeichert wird ohne Neuaufbau, damit Fokus und Cursor im Feld bleiben.
      ta.addEventListener('pointerdown', () => {
        const before = [ta.offsetWidth, ta.offsetHeight];
        window.addEventListener(
          'pointerup',
          () => {
            if (Math.abs(ta.offsetWidth - before[0]) < 2 && Math.abs(ta.offsetHeight - before[1]) < 2) return;
            const unit = parseFloat(getComputedStyle(body).fontSize) / 16 || 1;
            ctx.updateMany([
              ['widgets.notes.width', Math.round(ta.offsetWidth / unit)],
              ['widgets.notes.height', Math.round(ta.offsetHeight / unit)]
            ]);
          },
          { once: true }
        );
      });
    },
    // Wird bei jeder Änderung aufgerufen, ohne das Feld neu aufzubauen.
    // Breite/Höhe gelten in px bei 100 % Größe und skalieren mit der Elementgröße.
    apply(body, cfg) {
      const ta = body._notes;
      if (!ta) return;
      const unit = parseFloat(getComputedStyle(body).fontSize) / 16 || 1;
      const w = `${Math.round(cfg.width * unit)}px`;
      const hh = `${Math.round(cfg.height * unit)}px`;
      if (ta.style.width !== w) ta.style.width = w;
      if (ta.style.height !== hh) ta.style.height = hh;
    },
    resize: scaleResize
  }
};
