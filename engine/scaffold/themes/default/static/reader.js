// Reader settings (font, size, width, TOC) + floating TOC scroll spy.
// Loaded deferred — only runs on pages with a .toc-float or .reader-settings-btn.
(function () {
    var KEY = 'reader-settings';
    var root = document.documentElement;
    var toc = document.querySelector('.toc-float');
    var btn = document.getElementById('reader-settings-btn');
    var pop = document.getElementById('reader-settings-popover');
    if (!btn) return;

    // ── Settings popover toggle ──────────────────────────────────────
    btn.addEventListener('click', function (e) {
        e.stopPropagation();
        pop.classList.toggle('open');
    });
    document.addEventListener('click', function (e) {
        if (pop.classList.contains('open') && !pop.contains(e.target)) {
            pop.classList.remove('open');
        }
    });

    // Hide TOC toggle row when page has no TOC
    if (!toc) {
        var tocRow = pop.querySelector('[data-setting="toc"]');
        if (tocRow) tocRow.closest('.setting-row').style.display = 'none';
    }

    // ── Apply saved settings (attributes already set by theme-init) ──
    var saved = load();
    syncButtons(saved);
    // Apply TOC hidden state from saved settings
    if (toc && saved.toc === 'off') toc.classList.add('hidden');

    // ── Handle setting changes ───────────────────────────────────────
    pop.querySelectorAll('.setting-toggle').forEach(function (group) {
        group.querySelectorAll('button').forEach(function (b) {
            b.addEventListener('click', function () {
                group.querySelectorAll('button').forEach(function (x) { x.classList.remove('active'); });
                b.classList.add('active');
                var setting = group.dataset.setting;
                var val = b.dataset.val;
                saved[setting] = val;
                save(saved);
                apply(setting, val);
            });
        });
    });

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

    function syncButtons(s) {
        pop.querySelectorAll('.setting-toggle').forEach(function (group) {
            var setting = group.dataset.setting;
            var val = s[setting];
            if (!val) return;
            group.querySelectorAll('button').forEach(function (b) {
                b.classList.toggle('active', b.dataset.val === val);
            });
        });
    }

    function load() {
        try { return JSON.parse(localStorage.getItem(KEY) || '{}'); }
        catch (_) { return {}; }
    }
    function save(obj) {
        localStorage.setItem(KEY, JSON.stringify(obj));
    }

    // ── Scroll spy for floating TOC ──────────────────────────────────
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
