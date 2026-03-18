// Admin bar — only visible to authenticated admins.
// Checks localStorage for sakka_token, validates via /api/auth/me,
// then shows the appropriate bar style (floating or strip).
(function () {
    // Don't show admin bar inside iframes (e.g. homepage preview in admin UI)
    if (window !== window.top) return;

    var token = localStorage.getItem('sakka_token');
    if (!token) return;

    fetch('/api/auth/me', {
        headers: { Authorization: 'Bearer ' + token },
    })
        .then(function (res) {
            if (!res.ok) return null;
            return res.json();
        })
        .then(function (user) {
            if (!user) return;
            activateBar(user, token);
        })
        .catch(function () {
            // Network error or token invalid — stay hidden
        });

    function activateBar(user, authToken) {
        // Apply the preloaded admin-bar stylesheet (preloaded in <head> to
        // avoid render-blocking, applied here only when the admin is verified).
        var preloaded = document.querySelector('link[rel="preload"][href$="admin-bar.css"]');
        if (preloaded) preloaded.rel = 'stylesheet';

        // Determine bar style from meta tag
        var styleMeta = document.querySelector('meta[name="sakka-bar-style"]');
        var style = styleMeta ? styleMeta.content : 'floating';

        // Determine edit path from meta tag
        var editMeta = document.querySelector('meta[name="sakka-edit"]');
        var editPath = editMeta ? editMeta.content : null;
        var adminMeta = document.querySelector('meta[name="sakka-admin"]');
        var adminPath = adminMeta ? adminMeta.content : null;

        // Resolve the primary action URL
        var editUrl;
        if (editPath) {
            editUrl = '/_kanri/editor/' + editPath;
        } else if (adminPath) {
            editUrl = '/_kanri/' + adminPath;
        } else {
            editUrl = '/_kanri/';
        }

        var editLabel = editPath ? 'Edit this page' : (adminPath ? 'Space settings' : 'Dashboard');

        // Hide standalone reader settings button + popover
        var readerBtn = document.getElementById('reader-settings-btn');
        var readerPop = document.getElementById('reader-settings-popover');
        if (readerBtn) readerBtn.style.display = 'none';
        if (readerPop) readerPop.style.display = 'none';

        if (style === 'strip') {
            activateStrip(user, authToken, editUrl, editLabel, style);
        } else {
            activateFloating(user, authToken, editUrl, editLabel, style);
        }
    }

    // ── Floating merged button ───────────────────────────────────────
    function activateFloating(user, authToken, editUrl, editLabel, currentStyle) {
        var bar = document.getElementById('sakka-bar-floating');
        if (!bar) return;

        // Populate edit link
        var editLink = bar.querySelector('.sakka-bar-edit-link');
        if (editLink) {
            editLink.href = editUrl;
            editLink.textContent = editLabel;
        }

        // Hide Dashboard link when edit link already points to dashboard
        var dashLink = bar.querySelector('.sakka-bar-dashboard-link');
        if (dashLink && editUrl === '/_kanri/') {
            dashLink.style.display = 'none';
        }

        // Populate username
        var userEl = bar.querySelector('.sakka-bar-user');
        if (userEl) userEl.textContent = user.username || 'admin';

        // Sync reader settings into bar
        syncReaderSettings(bar);

        // Sync bar style toggle
        syncBarStyleToggle(bar, currentStyle);

        // Show bar
        bar.removeAttribute('hidden');

        // Toggle panel
        var toggle = bar.querySelector('.sakka-bar-toggle');
        var panel = bar.querySelector('.sakka-bar-panel');
        toggle.addEventListener('click', function (e) {
            e.stopPropagation();
            var open = panel.classList.toggle('open');
            toggle.setAttribute('aria-expanded', open);
        });
        document.addEventListener('click', function (e) {
            if (panel.classList.contains('open') && !bar.contains(e.target)) {
                panel.classList.remove('open');
                toggle.setAttribute('aria-expanded', 'false');
            }
        });

        // Rebuild button
        setupRebuild(bar.querySelector('.sakka-bar-rebuild'), authToken);

        // Reader setting toggles in the bar
        setupBarReaderToggles(bar);

        // Bar style toggle
        setupBarStyleToggle(bar, authToken);
    }

    // ── Top strip ────────────────────────────────────────────────────
    function activateStrip(user, authToken, editUrl, editLabel) {
        var bar = document.getElementById('sakka-bar-strip');
        if (!bar) return;

        // Populate edit link (hide when it duplicates the brand link to dashboard)
        var editLink = bar.querySelector('.sakka-bar-edit');
        if (editLink) {
            if (editUrl === '/_kanri/') {
                editLink.style.display = 'none';
            } else {
                editLink.href = editUrl;
                var editText = editLink.querySelector('.sakka-bar-edit-text');
                if (editText) editText.textContent = editLabel;
            }
        }

        // Populate username
        var userEl = bar.querySelector('.sakka-bar-user');
        if (userEl) userEl.textContent = user.username || 'admin';

        // Sync reader settings
        var readerPanel = bar.querySelector('.sakka-bar-reader-panel');
        if (readerPanel) syncReaderSettings(readerPanel);

        // Show bar + offset body
        bar.removeAttribute('hidden');
        document.body.classList.add('sakka-bar-strip-active');

        // Reader dropdown toggle
        var readerBtn = bar.querySelector('.sakka-bar-reader-btn');
        if (readerBtn && readerPanel) {
            readerBtn.addEventListener('click', function (e) {
                e.stopPropagation();
                readerPanel.classList.toggle('open');
            });
            document.addEventListener('click', function (e) {
                if (readerPanel.classList.contains('open') && !readerPanel.contains(e.target) && e.target !== readerBtn) {
                    readerPanel.classList.remove('open');
                }
            });
        }

        // Rebuild button
        setupRebuild(bar.querySelector('.sakka-bar-rebuild'), authToken);

        // Reader setting toggles in the strip
        if (readerPanel) setupBarReaderToggles(readerPanel);
    }

    // ── Rebuild button ───────────────────────────────────────────────
    function setupRebuild(btn, authToken) {
        if (!btn) return;
        btn.addEventListener('click', function () {
            btn.disabled = true;
            var origText = btn.innerHTML;
            btn.innerHTML = '<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><polyline points="23 4 23 10 17 10"/><path d="M20.49 15a9 9 0 11-2.12-9.36L23 10"/></svg> Building\u2026';
            fetch('/api/build', {
                method: 'POST',
                headers: { Authorization: 'Bearer ' + authToken },
            })
                .then(function (res) {
                    if (res.ok) {
                        btn.innerHTML = '<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><polyline points="20 6 9 17 4 12"/></svg> Done';
                        setTimeout(function () {
                            btn.innerHTML = origText;
                            btn.disabled = false;
                        }, 2000);
                    } else {
                        btn.innerHTML = 'Failed';
                        setTimeout(function () {
                            btn.innerHTML = origText;
                            btn.disabled = false;
                        }, 2000);
                    }
                })
                .catch(function () {
                    btn.innerHTML = 'Error';
                    setTimeout(function () {
                        btn.innerHTML = origText;
                        btn.disabled = false;
                    }, 2000);
                });
        });
    }

    // ── Reader settings sync ─────────────────────────────────────────
    var READER_KEY = 'reader-settings';

    function loadReaderSettings() {
        try { return JSON.parse(localStorage.getItem(READER_KEY) || '{}'); }
        catch (_) { return {}; }
    }

    function saveReaderSettings(obj) {
        localStorage.setItem(READER_KEY, JSON.stringify(obj));
    }

    function syncReaderSettings(container) {
        var saved = loadReaderSettings();
        container.querySelectorAll('.sakka-bar-reader-toggle:not(.sakka-bar-style-toggle)').forEach(function (group) {
            var setting = group.dataset.setting;
            var val = saved[setting];
            if (!val) return;
            group.querySelectorAll('button').forEach(function (b) {
                b.classList.toggle('active', b.dataset.val === val);
            });
        });
    }

    function setupBarReaderToggles(container) {
        container.querySelectorAll('.sakka-bar-reader-toggle:not(.sakka-bar-style-toggle)').forEach(function (group) {
            group.querySelectorAll('button').forEach(function (b) {
                b.addEventListener('click', function () {
                    group.querySelectorAll('button').forEach(function (x) {
                        x.classList.remove('active');
                    });
                    b.classList.add('active');
                    var setting = group.dataset.setting;
                    var val = b.dataset.val;
                    var saved = loadReaderSettings();
                    saved[setting] = val;
                    saveReaderSettings(saved);
                    applyReaderSetting(setting, val);
                });
            });
        });
    }

    function applyReaderSetting(setting, val) {
        var root = document.documentElement;
        switch (setting) {
            case 'toc':
                var toc = document.querySelector('.toc-float');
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

    // ── Bar style toggle ──────────────────────────────────────────────
    function syncBarStyleToggle(container, currentStyle) {
        var toggle = container.querySelector('.sakka-bar-style-toggle');
        if (!toggle) return;
        toggle.querySelectorAll('button').forEach(function (b) {
            b.classList.toggle('active', b.dataset.val === currentStyle);
        });
    }

    function setupBarStyleToggle(container, authToken) {
        var toggle = container.querySelector('.sakka-bar-style-toggle');
        if (!toggle) return;
        toggle.querySelectorAll('button').forEach(function (b) {
            b.addEventListener('click', function () {
                var newStyle = b.dataset.val;
                toggle.querySelectorAll('button').forEach(function (x) {
                    x.classList.remove('active');
                });
                b.classList.add('active');
                // Save via API, rebuild, then reload
                fetch('/api/settings', {
                    method: 'PUT',
                    headers: {
                        Authorization: 'Bearer ' + authToken,
                        'Content-Type': 'application/json',
                    },
                    body: JSON.stringify({ admin_bar_style: newStyle }),
                })
                    .then(function (res) {
                        if (!res.ok) return;
                        return fetch('/api/build', {
                            method: 'POST',
                            headers: { Authorization: 'Bearer ' + authToken },
                        });
                    })
                    .then(function () {
                        location.reload();
                    });
            });
        });
    }
})();
