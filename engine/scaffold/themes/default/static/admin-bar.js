// Admin bar — enhances the reader button with admin controls when logged in.
// Checks localStorage for sakka_token, validates via /api/auth/me,
// then injects admin links into the reader popover.
(function () {
    // Don't show admin bar inside iframes (e.g. homepage preview in admin UI)
    if (window !== window.top) return;

    var token = localStorage.getItem('sakka_token');
    if (!token) return;

    fetch('/api/auth/me', {
        headers: { Authorization: 'Bearer ' + token },
    })
        .then(function (res) {
            if (res.status === 401) {
                // Token is stale or invalid — clean it up so the admin
                // panel redirects to /login on next visit.
                localStorage.removeItem('sakka_token');
                return null;
            }
            if (!res.ok) return null;
            return res.json();
        })
        .then(function (user) {
            if (!user) return;
            injectAdminControls(user, token);
        })
        .catch(function () {
            // Network error — leave token alone, might work on next load
        });

    function injectAdminControls(user, authToken) {
        // Find the reader popover to inject admin controls into.
        // If no reader popover exists (e.g. homepage), create a standalone
        // floating admin button instead.
        var popover = document.getElementById('reader-settings-popover');
        if (!popover) {
            createStandaloneAdmin(user, authToken);
            return;
        }

        // Determine edit path from meta tag
        var editMeta = document.querySelector('meta[name="sakka-edit"]');
        var editPath = editMeta ? editMeta.content : null;
        var adminMeta = document.querySelector('meta[name="sakka-admin"]');
        var adminPath = adminMeta ? adminMeta.content : null;

        var editUrl;
        if (editPath) {
            editUrl = '/_kanri/editor/' + editPath;
        } else if (adminPath) {
            editUrl = '/_kanri/' + adminPath;
        } else {
            editUrl = '/_kanri/';
        }

        var editLabel = editPath ? 'Edit this page' : (adminPath ? 'Space settings' : 'Dashboard');

        // Build admin section HTML
        var adminHtml = '<div class="sakka-admin-section">'
            + '<h4>Admin</h4>'
            + '<nav class="sakka-admin-nav">'
            + '<a href="' + editUrl + '" class="sakka-admin-link primary">'
            + '<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M11 4H4a2 2 0 00-2 2v14a2 2 0 002 2h14a2 2 0 002-2v-7"/><path d="M18.5 2.5a2.121 2.121 0 013 3L12 15l-4 1 1-4 9.5-9.5z"/></svg> '
            + editLabel
            + '</a>';

        // Add dashboard link if edit link isn't already pointing there
        if (editUrl !== '/_kanri/') {
            adminHtml += '<a href="/_kanri/" class="sakka-admin-link">'
                + '<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M3 9l9-7 9 7v11a2 2 0 01-2 2H5a2 2 0 01-2-2z"/><polyline points="9 22 9 12 15 12 15 22"/></svg> '
                + 'Dashboard</a>';
        }

        adminHtml += '</nav>'
            + '<div class="sakka-admin-actions">'
            + '<button class="sakka-admin-rebuild" title="Rebuild site">'
            + '<svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><polyline points="23 4 23 10 17 10"/><path d="M20.49 15a9 9 0 11-2.12-9.36L23 10"/></svg> '
            + 'Rebuild</button>'
            + '<span class="sakka-admin-user">' + (user.username || 'admin') + '</span>'
            + '</div>'
            + '</div>';

        // Prepend admin section before reader settings
        popover.insertAdjacentHTML('afterbegin', adminHtml);

        // Mark the reader button as admin-enhanced (for CSS styling)
        var btn = document.getElementById('reader-settings-btn');
        if (btn) btn.classList.add('admin-active');

        // Wire up rebuild button
        var rebuildBtn = popover.querySelector('.sakka-admin-rebuild');
        if (rebuildBtn) setupRebuild(rebuildBtn, authToken);
    }

    // Create a standalone floating admin button when no reader popover
    // exists (homepage, space index, etc.)
    function createStandaloneAdmin(user, authToken) {
        var editMeta = document.querySelector('meta[name="sakka-edit"]');
        var editPath = editMeta ? editMeta.content : null;
        var adminMeta = document.querySelector('meta[name="sakka-admin"]');
        var adminPath = adminMeta ? adminMeta.content : null;

        var editUrl;
        if (editPath) {
            editUrl = '/_kanri/editor/' + editPath;
        } else if (adminPath) {
            editUrl = '/_kanri/' + adminPath;
        } else {
            editUrl = '/_kanri/';
        }
        var editLabel = editPath ? 'Edit this page' : (adminPath ? 'Space settings' : 'Dashboard');

        // Create floating button
        var wrapper = document.createElement('div');
        wrapper.className = 'sakka-standalone-admin';
        wrapper.innerHTML =
            '<button class="sakka-standalone-toggle" aria-label="Admin menu" title="Admin">'
            + '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M3 9l9-7 9 7v11a2 2 0 01-2 2H5a2 2 0 01-2-2z"/><polyline points="9 22 9 12 15 12 15 22"/></svg>'
            + '</button>'
            + '<div class="sakka-standalone-panel">'
            + '<nav class="sakka-admin-nav">'
            + '<a href="' + editUrl + '" class="sakka-admin-link primary">' + editLabel + '</a>'
            + (editUrl !== '/_kanri/' ? '<a href="/_kanri/" class="sakka-admin-link">Dashboard</a>' : '')
            + '</nav>'
            + '<div class="sakka-admin-actions">'
            + '<button class="sakka-admin-rebuild">Rebuild</button>'
            + '<span class="sakka-admin-user">' + (user.username || 'admin') + '</span>'
            + '</div>'
            + '</div>';
        document.body.appendChild(wrapper);

        // Toggle panel
        var toggle = wrapper.querySelector('.sakka-standalone-toggle');
        var panel = wrapper.querySelector('.sakka-standalone-panel');
        toggle.addEventListener('click', function (e) {
            e.stopPropagation();
            panel.classList.toggle('open');
        });
        document.addEventListener('click', function (e) {
            if (panel.classList.contains('open') && !wrapper.contains(e.target)) {
                panel.classList.remove('open');
            }
        });

        // Rebuild
        var rebuildBtn = wrapper.querySelector('.sakka-admin-rebuild');
        if (rebuildBtn) setupRebuild(rebuildBtn, authToken);
    }

    function setupRebuild(btn, authToken) {
        btn.addEventListener('click', function () {
            btn.disabled = true;
            var origText = btn.innerHTML;
            btn.textContent = 'Building\u2026';
            fetch('/api/build', {
                method: 'POST',
                headers: { Authorization: 'Bearer ' + authToken },
            })
                .then(function (res) {
                    btn.textContent = res.ok ? 'Done' : 'Failed';
                    setTimeout(function () {
                        btn.innerHTML = origText;
                        btn.disabled = false;
                    }, 2000);
                })
                .catch(function () {
                    btn.textContent = 'Error';
                    setTimeout(function () {
                        btn.innerHTML = origText;
                        btn.disabled = false;
                    }, 2000);
                });
        });
    }
})();
