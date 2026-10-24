// Reader-facing search — fetches /search-index.json, filters client-side.
// Triggered by Ctrl+K (Windows/Linux) or Cmd+K (Mac), or clicking the search button.
(function () {
  'use strict';

  var INDEX_URL = (document.querySelector('meta[name="base-url"]') || {}).content || '';
  INDEX_URL = INDEX_URL.replace(/\/$/, '') + '/search-index.json';

  var TYPE_LABELS = { blog: 'Post', wiki: 'Wiki', notes: 'Note' };

  var index = null;   // cached after first fetch
  var modal = null;
  var input = null;
  var results = null;

  // --- Build modal DOM ---
  function buildModal() {
    var overlay = document.createElement('div');
    overlay.id = 'search-overlay';
    overlay.setAttribute('role', 'dialog');
    overlay.setAttribute('aria-modal', 'true');
    overlay.setAttribute('aria-label', 'Search');
    overlay.innerHTML =
      '<div id="search-box">' +
        '<input id="search-input" type="search" placeholder="Search\u2026" autocomplete="off" spellcheck="false">' +
        '<ul id="search-results" role="listbox"></ul>' +
        '<p id="search-hint">Search posts, wiki pages, notes, tags, and spaces</p>' +
      '</div>';

    overlay.addEventListener('click', function (e) {
      if (e.target === overlay) close();
    });

    document.body.appendChild(overlay);
    modal   = overlay;
    input   = overlay.querySelector('#search-input');
    results = overlay.querySelector('#search-results');

    input.addEventListener('input', onInput);
    input.addEventListener('keydown', onKey);
  }

  // --- Open / close ---
  function open() {
    if (!modal) buildModal();
    modal.style.display = 'flex';
    input.value = '';
    results.innerHTML = '';
    document.getElementById('search-hint').style.display = '';
    input.focus();
    loadIndex();
  }

  function close() {
    if (modal) modal.style.display = 'none';
  }

  // --- Fetch index (once) ---
  function loadIndex() {
    if (index !== null) return;
    fetch(INDEX_URL)
      .then(function (r) { return r.json(); })
      .then(function (data) {
        index = data.map(function (e) {
          var typeLabel = TYPE_LABELS[e.type] || 'Post';
          return {
            title:    e.title    || '',
            url:      e.url      || '',
            summary:  e.summary  || '',
            tags:     (e.tags    || []).join(' '),
            space:    e.space    || '',
            type:     e.type     || 'blog',
            typeLabel: typeLabel,
            category: e.category || '',
            _lc:     ((e.title || '') + ' ' + (e.summary || '') + ' ' +
                      (e.tags || []).join(' ') + ' ' + (e.space || '') + ' ' +
                      typeLabel + ' ' + (e.category || '')).toLowerCase(),
          };
        });
        // Re-run filter if user already typed something
        if (input && input.value) onInput();
      })
      .catch(function () { index = []; });
  }

  // --- Filter & render ---
  function onInput() {
    var q = input.value.trim().toLowerCase();
    document.getElementById('search-hint').style.display = q ? 'none' : '';
    results.innerHTML = '';

    if (!q || !index) return;

    var words = q.split(/\s+/).filter(Boolean);
    var matched = index.filter(function (e) {
      return words.every(function (w) { return e._lc.indexOf(w) !== -1; });
    });

    if (!matched.length) {
      var li = document.createElement('li');
      li.className = 'search-no-results';
      li.textContent = 'No results for \u201c' + input.value + '\u201d';
      results.appendChild(li);
      return;
    }

    // Title-match entries sort first
    matched.sort(function (a, b) {
      var aTitle = words.every(function (w) { return a.title.toLowerCase().indexOf(w) !== -1; });
      var bTitle = words.every(function (w) { return b.title.toLowerCase().indexOf(w) !== -1; });
      if (aTitle && !bTitle) return -1;
      if (!aTitle && bTitle) return 1;
      return 0;
    });

    matched.slice(0, 20).forEach(function (e) {
      var li  = document.createElement('li');
      var a   = document.createElement('a');
      a.href  = e.url;
      a.setAttribute('role', 'option');

      var topRow = document.createElement('span');
      topRow.className = 'search-title-row';

      var titleEl = document.createElement('span');
      titleEl.className = 'search-title';
      titleEl.textContent = e.title;

      var typeEl = document.createElement('span');
      typeEl.className = 'search-type search-type--' + e.type;
      typeEl.textContent = e.typeLabel;

      topRow.appendChild(titleEl);
      topRow.appendChild(typeEl);

      var metaParts = [e.space];
      if (e.category) metaParts.push(e.category);
      if (e.summary) metaParts.push(e.summary);

      var metaEl = document.createElement('span');
      metaEl.className = 'search-meta';
      metaEl.textContent = metaParts.join(' \u2014 ');

      a.appendChild(topRow);
      a.appendChild(metaEl);
      li.appendChild(a);
      results.appendChild(li);
    });
  }

  // --- Keyboard navigation ---
  function onKey(e) {
    var items = results.querySelectorAll('a');
    var focused = results.querySelector('a:focus');
    var idx = Array.prototype.indexOf.call(items, focused);

    if (e.key === 'Escape') {
      close();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      var next = items[idx + 1] || items[0];
      if (next) next.focus();
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      var prev = items[idx - 1] || items[items.length - 1];
      if (prev) prev.focus();
    }
  }

  // --- Global keyboard shortcut ---
  document.addEventListener('keydown', function (e) {
    if ((e.ctrlKey || e.metaKey) && e.key === 'k') {
      e.preventDefault();
      if (modal && modal.style.display !== 'none') {
        close();
      } else {
        open();
      }
    }
    if (e.key === 'Escape' && modal && modal.style.display !== 'none') {
      close();
    }
  });

  // --- Search button in nav ---
  document.addEventListener('DOMContentLoaded', function () {
    var btn = document.querySelector('.sakka-site-header-search-trigger');
    if (btn) btn.addEventListener('click', open);
  });
}());
