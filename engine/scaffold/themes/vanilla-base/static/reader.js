// Unified site controls: reader settings + admin tools.
// One floating button OR one top bar (user picks via localStorage).
// Admin section only appears when authenticated.
// Also handles TOC scroll spy on pages with a table of contents.
(function () {
    'use strict';
    if (window !== window.top) return; // skip iframes

    var SETTINGS_KEY = 'reader-settings';
    var root = document.documentElement;
    var toc = document.querySelector('.sakka-toc, .toc-float');
    // Page content is prose too, so a post body is prose inside a post.
    var isPostPage = !!document.querySelector('.sakka-post .sakka-prose, .post-body, .wiki-body');
    var isMobile = window.innerWidth < 768;

    // ── Settings persistence ──────────────────────────────────────────

    function load() {
        try { return JSON.parse(localStorage.getItem(SETTINGS_KEY) || '{}'); }
        catch (_) { return {}; }
    }
    function save(obj) { localStorage.setItem(SETTINGS_KEY, JSON.stringify(obj)); }

    var settings = load();
    // The visitor's own stored choice always wins. If they've never chosen,
    // the instance default (site.admin_bar_style, baked in by the server as
    // a data attribute) fills in. An unrecognized/empty value — including no
    // instance default at all — falls through to 'floating'.
    var instanceBarStyle = root.getAttribute('data-admin-bar');
    if (instanceBarStyle !== 'strip' && instanceBarStyle !== 'floating') instanceBarStyle = null;
    var mode = settings['bar-style'] || instanceBarStyle || 'floating';
    // Force strip on small screens — FAB popover is too cramped on mobile
    if (window.innerWidth < 768) mode = 'strip';

    // Apply reader settings immediately (before UI builds)
    applyAll(settings);

    // ── Build content ──────────────────────────────────────────────────

    function buildReaderContent() {
        // Reader settings + style toggle (used in floating panel and strip dropdown)
        var html = '';
        if (isPostPage) {
            html += '<div class="sakka-bar-section-label">Reader</div>';
            if (toc && toc.offsetParent !== null) {
                html += row('Content nav', 'toc', [
                    { val: 'on', label: 'On' }, { val: 'off', label: 'Off' }
                ]);
            }
            html += row('Font', 'font', [
                { val: 'sans', label: 'Sans' }, { val: 'serif', label: 'Serif' }
            ]);
            html += row('Size', 'fontsize', [
                { val: 'small', label: 'A', style: 'font-size:10px' },
                { val: 'medium', label: 'A', style: 'font-size:14px' },
                { val: 'large', label: 'A', style: 'font-size:19px' }
            ]);
            html += row('Width', 'width', [
                { val: 'narrow', label: 'Narrow' },
                { val: 'normal', label: 'Normal' },
                { val: 'wide', label: 'Wide' }
            ]);
            html += '<div class="sakka-bar-divider"></div>';
        }
        html += '<div class="sakka-bar-section-label">Bar Style</div>';
        html += row('Style', 'bar-style', [
            { val: 'floating', label: 'Float' }, { val: 'strip', label: 'Strip' }
        ]);
        return html;
    }

    function buildFloatContent() {
        // Floating popover: admin slot + reader + style toggle
        return '<div id="sakka-admin-slot"></div>' + buildReaderContent();
    }

    function row(label, setting, buttons) {
        var html = '<div class="sakka-bar-reader-row"><span class="label">' + label + '</span>';
        html += '<div class="sakka-bar-reader-toggle" data-setting="' + setting + '">';
        for (var i = 0; i < buttons.length; i++) {
            var b = buttons[i];
            var active = (settings[setting] || buttons[0].val) === b.val ? ' class="active"' : '';
            var style = b.style ? ' style="' + b.style + '"' : '';
            html += '<button data-val="' + b.val + '"' + active + style + '>' + b.label + '</button>';
        }
        html += '</div></div>';
        return html;
    }

    // ── Icons ────────────────────────────────────────────────────────
    // Post/wiki pages: T (typography) — reader context
    // Other pages: gear — admin/site controls context
    var ICON_READER = '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 7V4h16v3"/><path d="M9 20h6"/><path d="M12 4v16"/></svg>';
    var ICON_GEAR = '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>';
    var fabIcon = isPostPage ? ICON_READER : ICON_GEAR;
    var fabLabel = isPostPage ? 'Reader settings' : 'Site controls';

    // ── Render mode ───────────────────────────────────────────────────
    // On non-post pages, hide the bar until auth confirms admin.
    // Reader settings are only useful on post/wiki pages; on other pages
    // the bar is admin-only, so no point showing it to visitors.

    var container;
    var deferUntilAuth = !isPostPage;

    if (mode === 'strip') {
        buildStrip();
    } else {
        buildFloat();
    }
    // On post/wiki pages, add reader class for theme-aware accent colors
    if (isPostPage) container.classList.add('sakka-bar--reader');
    if (deferUntilAuth) container.setAttribute('hidden', '');

    // Wire all toggle buttons
    wireToggles();

    // ── Floating button ───────────────────────────────────────────────

    function buildFloat() {
        container = document.createElement('div');
        container.id = 'sakka-bar-floating';
        container.className = 'sakka-bar sakka-bar--floating';
        container.innerHTML =
            '<div class="sakka-bar-panel">' + buildFloatContent() + '</div>'
            + '<button class="sakka-bar-toggle" aria-label="' + fabLabel + '" title="' + fabLabel + '">'
            + fabIcon + '</button>';
        document.body.appendChild(container);

        var toggle = container.querySelector('.sakka-bar-toggle');
        var panel = container.querySelector('.sakka-bar-panel');
        var setOpen = wirePanelState(toggle, panel);
        toggle.addEventListener('click', function (e) {
            e.stopPropagation();
            setOpen(!panel.classList.contains('open'));
        });
        document.addEventListener('click', function (e) {
            if (panel.classList.contains('open') && !container.contains(e.target)) {
                setOpen(false);
            }
        });
    }

    // ── Top strip ─────────────────────────────────────────────────────

    function buildStrip() {
        container = document.createElement('div');
        container.id = 'sakka-bar-strip';
        container.className = 'sakka-bar sakka-bar--strip';
        container.innerHTML =
            '<div class="sakka-bar-strip-inner">'
            + '<div id="sakka-strip-admin-slot"></div>'
            + '<div class="sakka-bar-spacer"></div>'
            + '<div class="sakka-bar-reader-dropdown">'
            + '<button class="sakka-bar-reader-btn">'
            + fabIcon.replace(/width="16"/g, 'width="12"').replace(/height="16"/g, 'height="12"')
            + ' Settings</button>'
            + '<div class="sakka-bar-reader-panel">'
            + '<div class="sakka-bar-sheet-handle"></div>'
            + buildReaderContent()
            + '</div>'
            + '</div></div>';
        document.body.prepend(container);
        document.body.classList.add('sakka-bar-strip-active');

        var btn = container.querySelector('.sakka-bar-reader-btn');
        var panel = container.querySelector('.sakka-bar-reader-panel');

        // Backdrop for mobile bottom sheet
        var backdrop = document.createElement('div');
        backdrop.className = 'sakka-bar-backdrop';
        document.body.appendChild(backdrop);

        var setOpen = wirePanelState(btn, panel, backdrop);
        function openPanel() { setOpen(true); }
        function closePanel() { setOpen(false); }

        btn.addEventListener('click', function (e) {
            e.stopPropagation();
            if (panel.classList.contains('open')) closePanel();
            else openPanel();
        });
        backdrop.addEventListener('click', closePanel);
        document.addEventListener('click', function (e) {
            if (!isMobile && panel.classList.contains('open') && !panel.contains(e.target) && e.target !== btn) {
                closePanel();
            }
        });

        // Swipe-to-dismiss on mobile
        if (isMobile) wireSwipeDismiss(panel, closePanel);
    }

    function wirePanelState(button, panel, backdrop) {
        panel.id = container.id + '-settings';
        button.setAttribute('aria-controls', panel.id);
        function setOpen(open) {
            panel.classList.toggle('open', open);
            panel.toggleAttribute('inert', !open);
            button.setAttribute('aria-expanded', String(open));
            if (backdrop) backdrop.classList.toggle('open', open);
            if (!open && panel.contains(document.activeElement)) button.focus();
        }
        setOpen(false);
        document.addEventListener('keydown', function (event) {
            if (event.key === 'Escape' && panel.classList.contains('open')) {
                event.preventDefault();
                setOpen(false);
                button.focus();
            }
        });
        document.addEventListener('focusin', function (event) {
            if (panel.classList.contains('open') && !panel.contains(event.target) && event.target !== button) {
                setOpen(false);
            }
        });
        return setOpen;
    }

    function wireSwipeDismiss(panel, onClose) {
        var startY = 0, currentY = 0, dragging = false;
        panel.querySelector('.sakka-bar-sheet-handle').addEventListener('touchstart', function (e) {
            startY = e.touches[0].clientY;
            currentY = startY;
            dragging = true;
            panel.style.transition = 'none';
        }, { passive: true });
        panel.addEventListener('touchmove', function (e) {
            if (!dragging) return;
            currentY = e.touches[0].clientY;
            var dy = Math.max(0, currentY - startY); // only drag down
            panel.style.transform = 'translateY(' + dy + 'px)';
        }, { passive: true });
        panel.addEventListener('touchend', function () {
            if (!dragging) return;
            dragging = false;
            panel.style.transition = '';
            var dy = currentY - startY;
            if (dy > 80) { onClose(); panel.style.transform = ''; }
            else { panel.style.transform = ''; }
        });
    }

    // ── Wire toggle buttons ───────────────────────────────────────────

    function wireToggles() {
        container.querySelectorAll('.sakka-bar-reader-toggle').forEach(function (group) {
            group.querySelectorAll('button').forEach(function (b) {
                b.addEventListener('click', function () {
                    group.querySelectorAll('button').forEach(function (x) { x.classList.remove('active'); });
                    b.classList.add('active');
                    var setting = group.dataset.setting;
                    var val = b.dataset.val;
                    settings[setting] = val;
                    save(settings);
                    if (setting === 'bar-style') { location.reload(); }
                    else { apply(setting, val); }
                });
            });
        });
    }

    // ── Apply settings ────────────────────────────────────────────────

    function apply(setting, val) {
        switch (setting) {
            case 'toc': if (toc) toc.classList.toggle('hidden', val === 'off'); break;
            case 'font': root.setAttribute('data-font', val === 'serif' ? 'serif' : ''); break;
            case 'fontsize': root.setAttribute('data-fontsize', val === 'medium' ? '' : val); break;
            case 'width': root.setAttribute('data-width', val === 'normal' ? '' : val); break;
        }
    }

    function applyAll(s) {
        if (s.font) apply('font', s.font);
        if (s.fontsize) apply('fontsize', s.fontsize);
        if (s.width) apply('width', s.width);
        if (toc && s.toc === 'off') toc.classList.add('hidden');
    }

    // ── Auth check + admin injection ──────────────────────────────────

    // Auth is an httpOnly session cookie — send it with credentials and let the
    // server decide. A logged-out reader gets 401 and no admin tools; a
    // logged-in admin gets their profile and the admin section injected.
    fetch('/api/auth/me', { credentials: 'include' })
        .then(function (res) {
            if (!res.ok) return null;
            return res.json();
        })
        .then(function (user) { if (user) injectAdmin(user); })
        .catch(function () {});

    function injectAdmin(user) {
        // Show the bar on non-post pages now that we know user is admin
        if (deferUntilAuth) container.removeAttribute('hidden');
        var slot = document.getElementById('sakka-admin-slot');
        var stripSlot = document.getElementById('sakka-strip-admin-slot');

        var editMeta = document.querySelector('meta[name="sakka-edit"]');
        var editPath = editMeta ? editMeta.content : null;
        var adminMeta = document.querySelector('meta[name="sakka-admin"]');
        var adminPath = adminMeta ? adminMeta.content : null;
        // sakka-new: optional secondary "Add…" action (e.g. notes index → "Add note")
        var newMeta = document.querySelector('meta[name="sakka-new"]');
        var newPath = newMeta ? newMeta.content : null;

        var editUrl, editLabel;
        if (editPath) { editUrl = '/_kanri/write/' + editPath; editLabel = 'Edit this page'; }
        else if (adminPath) { editUrl = '/_kanri/' + adminPath; editLabel = 'Space settings'; }
        else { editUrl = '/_kanri/'; editLabel = 'Dashboard'; }

        var newUrl = newPath ? '/_kanri/' + newPath : null;
        var newLabel = newUrl ? 'Add note' : null;

        // Floating mode: admin section inside the popover
        if (slot) {
            var html = '<div class="sakka-bar-section-label">Admin</div>'
                + '<nav class="sakka-bar-nav">'
                + '<a href="' + editUrl + '" class="primary sakka-bar-edit-link">' + editLabel + '</a>';
            if (newUrl) {
                html += '<a href="' + newUrl + '" class="sakka-bar-new-link">' + newLabel + '</a>';
            }
            if (editUrl !== '/_kanri/') {
                html += '<a href="/_kanri/" class="sakka-bar-dashboard-link">Dashboard</a>';
            }
            html += '</nav><div class="sakka-bar-footer">'
                + '<span class="sakka-bar-user">' + (user.username || 'admin') + '</span>'
                + '<button class="sakka-bar-rebuild" title="Rebuild site">Rebuild</button>'
                + '</div><div class="sakka-bar-divider"></div>';
            slot.innerHTML = html;
        }

        // Strip mode: inline admin links in the strip
        if (stripSlot) {
            var shtml = '<a href="' + editUrl + '" class="sakka-bar-edit">' + editLabel + '</a>';
            if (newUrl) {
                shtml += '<a href="' + newUrl + '" class="sakka-bar-new-link">' + newLabel + '</a>';
            }
            if (editUrl !== '/_kanri/') {
                shtml += '<a href="/_kanri/" class="sakka-bar-brand">Dashboard</a>';
            }
            shtml += '<button class="sakka-bar-rebuild" title="Rebuild">Rebuild</button>'
                + '<span class="sakka-bar-user">' + (user.username || 'admin') + '</span>';
            stripSlot.innerHTML = shtml;
        }

        function waitForBuild(res) {
            if (!res.ok) throw new Error('Build request failed');
            return res.json().then(function (operation) {
                if (operation.status === 'succeeded' && operation.result) return true;
                if (operation.status === 'failed') return false;
                if ((operation.status !== 'queued' && operation.status !== 'building') || typeof operation.id !== 'string') {
                    throw new Error('Invalid build status');
                }
                return new Promise(function (resolve) { setTimeout(resolve, 1000); })
                    .then(function () {
                        return fetch('/api/build/' + encodeURIComponent(operation.id), { credentials: 'include', cache: 'no-store' });
                    }).then(waitForBuild);
            });
        }

        // Keep the action busy until the accepted generation actually finishes.
        container.querySelectorAll('.sakka-bar-rebuild').forEach(function (btn) {
            btn.addEventListener('click', function () {
                btn.disabled = true; btn.textContent = 'Building\u2026';
                fetch('/api/build', { method: 'POST', credentials: 'include' })
                    .then(waitForBuild)
                    .then(function (succeeded) {
                        btn.textContent = succeeded ? 'Done' : 'Failed';
                        setTimeout(function () { btn.textContent = 'Rebuild'; btn.disabled = false; }, 2000);
                    })
                    .catch(function () {
                        btn.textContent = 'Error';
                        setTimeout(function () { btn.textContent = 'Rebuild'; btn.disabled = false; }, 2000);
                    });
            });
        });
    }

    // ── TOC scroll spy ────────────────────────────────────────────────

    if (!toc) return;
    var headings = document.querySelectorAll('.sakka-post .sakka-prose :is(h2, h3, h4), .post-body h2, .post-body h3, .post-body h4');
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

// "Show all" buttons (wiki lane overflow)
document.addEventListener('click', function (e) {
    var btn = e.target.closest('[data-action="show-all"]');
    if (!btn) return;
    btn.parentElement.querySelectorAll('.wiki-lane-page--hidden').forEach(function (el) {
        el.classList.remove('wiki-lane-page--hidden');
    });
    btn.remove();
});
