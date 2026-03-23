// Reader controls — font, size, width, TOC toggle.
// Creates its own UI (floating button or top bar, user's choice in localStorage).
// Also handles TOC scroll spy on pages with a .toc-float element.
(function () {
    'use strict';
    if (window !== window.top) return; // skip iframes

    var KEY = 'reader-settings';
    var root = document.documentElement;
    var toc = document.querySelector('.toc-float');
    var isPostPage = !!document.querySelector('.post-body, .wiki-body');

    // ── Load/save ─────────────────────────────────────────────────────
    function load() {
        try { return JSON.parse(localStorage.getItem(KEY) || '{}'); }
        catch (_) { return {}; }
    }
    function save(obj) {
        localStorage.setItem(KEY, JSON.stringify(obj));
    }

    var settings = load();
    var mode = settings._mode || 'float'; // 'float' or 'bar'

    // ── Apply saved settings on load ──────────────────────────────────
    applyAll(settings);

    // ── Build UI ──────────────────────────────────────────────────────
    var container, popover;

    if (mode === 'bar') {
        buildBar();
    } else {
        buildFloat();
    }

    // ── Floating button mode ──────────────────────────────────────────
    function buildFloat() {
        container = document.createElement('div');
        container.id = 'sakka-reader';
        container.className = 'sakka-reader sakka-reader--float';
        container.innerHTML =
            '<button class="sakka-reader-toggle" aria-label="Reader settings" title="Reader settings">'
            + '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7V4h16v3"/><path d="M9 20h6"/><path d="M12 4v16"/></svg>'
            + '</button>'
            + '<div class="sakka-reader-popover">'
            + buildSettingsHTML()
            + '</div>';
        document.body.appendChild(container);

        popover = container.querySelector('.sakka-reader-popover');
        var toggle = container.querySelector('.sakka-reader-toggle');

        toggle.addEventListener('click', function (e) {
            e.stopPropagation();
            popover.classList.toggle('open');
        });
        document.addEventListener('click', function (e) {
            if (popover.classList.contains('open') && !container.contains(e.target)) {
                popover.classList.remove('open');
            }
        });

        wireToggles(popover);
    }

    // ── Top bar mode ──────────────────────────────────────────────────
    function buildBar() {
        container = document.createElement('div');
        container.id = 'sakka-reader';
        container.className = 'sakka-reader sakka-reader--bar';
        container.innerHTML =
            '<div class="sakka-reader-bar-inner">'
            + buildSettingsHTML()
            + '</div>';
        document.body.prepend(container);
        document.body.classList.add('sakka-reader-bar-active');

        popover = container; // bar mode: the bar IS the popover
        wireToggles(container);
    }

    // ── Settings HTML (shared between modes) ──────────────────────────
    function buildSettingsHTML() {
        var html = '';

        // Admin controls slot — admin-bar.js injects here
        html += '<div id="sakka-admin-slot"></div>';

        // Reader heading
        html += '<h4 class="sakka-reader-heading">Reader Settings</h4>';

        // TOC toggle (only on pages with TOC)
        if (toc) {
            html += settingRow('Contents', 'toc', [
                { val: 'on', label: 'On' },
                { val: 'off', label: 'Off' },
            ]);
        }

        // Only show reader controls on post/wiki pages
        if (isPostPage) {
            html += settingRow('Font', 'font', [
                { val: 'sans', label: 'Sans' },
                { val: 'serif', label: 'Serif' },
            ]);
            html += settingRow('Text size', 'fontsize', [
                { val: 'small', label: 'A', style: 'font-size:0.7em' },
                { val: 'medium', label: 'A' },
                { val: 'large', label: 'A', style: 'font-size:1.1em' },
            ]);
            html += settingRow('Width', 'width', [
                { val: 'narrow', label: 'Narrow' },
                { val: 'normal', label: 'Normal' },
                { val: 'wide', label: 'Wide' },
            ]);
        }

        // Mode toggle (float vs bar)
        html += '<div class="sakka-reader-divider"></div>';
        html += settingRow('Layout', '_mode', [
            { val: 'float', label: 'Float' },
            { val: 'bar', label: 'Bar' },
        ]);

        return html;
    }

    function settingRow(label, setting, buttons) {
        var html = '<div class="sakka-reader-row">'
            + '<span class="sakka-reader-label">' + label + '</span>'
            + '<div class="sakka-reader-toggle" data-setting="' + setting + '">';
        for (var i = 0; i < buttons.length; i++) {
            var b = buttons[i];
            var active = (settings[setting] || buttons[0].val) === b.val ? ' active' : '';
            var style = b.style ? ' style="' + b.style + '"' : '';
            html += '<button data-val="' + b.val + '" class="' + active + '"' + style + '>' + b.label + '</button>';
        }
        html += '</div></div>';
        return html;
    }

    // ── Wire toggle buttons ───────────────────────────────────────────
    function wireToggles(parent) {
        parent.querySelectorAll('.sakka-reader-toggle').forEach(function (group) {
            group.querySelectorAll('button').forEach(function (b) {
                b.addEventListener('click', function () {
                    group.querySelectorAll('button').forEach(function (x) { x.classList.remove('active'); });
                    b.classList.add('active');
                    var setting = group.dataset.setting;
                    var val = b.dataset.val;
                    settings[setting] = val;
                    save(settings);

                    if (setting === '_mode') {
                        // Reload to switch between float and bar
                        location.reload();
                    } else {
                        apply(setting, val);
                    }
                });
            });
        });
    }

    // ── Apply a single setting ────────────────────────────────────────
    function apply(setting, val) {
        switch (setting) {
            case 'toc':
                if (toc) toc.classList.toggle('hidden', val === 'off');
                break;
            case 'font':
                root.setAttribute('data-font', val === 'serif' ? 'serif' : '');
                break;
            case 'fontsize':
                root.setAttribute('data-fontsize', val === 'medium' ? '' : val);
                break;
            case 'width':
                root.setAttribute('data-width', val === 'normal' ? '' : val);
                break;
        }
    }

    function applyAll(s) {
        if (s.font) apply('font', s.font);
        if (s.fontsize) apply('fontsize', s.fontsize);
        if (s.width) apply('width', s.width);
        if (toc && s.toc === 'off') toc.classList.add('hidden');
    }

    // ── Scroll spy for floating TOC ───────────────────────────────────
    if (!toc) return;
    var headings = document.querySelectorAll('.post-body h2, .post-body h3, .post-body h4');
    var tocLinks = toc.querySelectorAll('a');
    var tocMap = {};
    tocLinks.forEach(function (a) {
        var id = a.getAttribute('href');
        if (id && id.charAt(0) === '#') tocMap[id.slice(1)] = a;
    });

    var ticking = false;
    function updateSpy() {
        var scrollY = window.scrollY + 120;
        var active = null;
        for (var i = 0; i < headings.length; i++) {
            if (headings[i].offsetTop <= scrollY) active = headings[i].id;
        }
        tocLinks.forEach(function (a) { a.classList.remove('active'); });
        if (active && tocMap[active]) tocMap[active].classList.add('active');
        ticking = false;
    }

    window.addEventListener('scroll', function () {
        if (!ticking) { requestAnimationFrame(updateSpy); ticking = true; }
    }, { passive: true });
    updateSpy();
})();
