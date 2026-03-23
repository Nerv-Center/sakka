// Admin controls — injects into the reader UI when authenticated.
// Checks localStorage for sakka_token, validates via /api/auth/me,
// then populates #sakka-admin-slot created by reader.js.
(function () {
    'use strict';
    if (window !== window.top) return;

    var token = localStorage.getItem('sakka_token');
    if (!token) return;

    fetch('/api/auth/me', {
        headers: { Authorization: 'Bearer ' + token },
    })
        .then(function (res) {
            if (res.status === 401) {
                localStorage.removeItem('sakka_token');
                return null;
            }
            if (!res.ok) return null;
            return res.json();
        })
        .then(function (user) {
            if (!user) return;
            inject(user, token);
        })
        .catch(function () {});

    function inject(user, authToken) {
        var slot = document.getElementById('sakka-admin-slot');
        if (!slot) return;

        // Read edit/admin meta tags injected by the builder
        var editMeta = document.querySelector('meta[name="sakka-edit"]');
        var editPath = editMeta ? editMeta.content : null;
        var adminMeta = document.querySelector('meta[name="sakka-admin"]');
        var adminPath = adminMeta ? adminMeta.content : null;

        var editUrl, editLabel;
        if (editPath) {
            editUrl = '/_kanri/editor/' + editPath;
            editLabel = 'Edit this page';
        } else if (adminPath) {
            editUrl = '/_kanri/' + adminPath;
            editLabel = 'Space settings';
        } else {
            editUrl = '/_kanri/';
            editLabel = 'Dashboard';
        }

        var html = '<h4 class="sakka-reader-heading">Admin</h4>'
            + '<nav class="sakka-admin-nav">'
            + '<a href="' + editUrl + '" class="sakka-admin-link primary">' + editLabel + '</a>';

        if (editUrl !== '/_kanri/') {
            html += '<a href="/_kanri/" class="sakka-admin-link">Dashboard</a>';
        }

        html += '</nav>'
            + '<div class="sakka-admin-actions">'
            + '<button class="sakka-admin-rebuild">Rebuild</button>'
            + '<span class="sakka-admin-user">' + (user.username || 'admin') + '</span>'
            + '</div>'
            + '<div class="sakka-reader-divider"></div>';

        slot.innerHTML = html;

        // Mark the reader toggle as admin-enhanced
        var toggle = document.querySelector('.sakka-reader-toggle');
        if (toggle) toggle.classList.add('admin-active');

        // Wire rebuild button
        var btn = slot.querySelector('.sakka-admin-rebuild');
        if (btn) {
            btn.addEventListener('click', function () {
                btn.disabled = true;
                btn.textContent = 'Building\u2026';
                fetch('/api/build', {
                    method: 'POST',
                    headers: { Authorization: 'Bearer ' + authToken },
                })
                    .then(function (res) {
                        btn.textContent = res.ok ? 'Done' : 'Failed';
                        setTimeout(function () { btn.textContent = 'Rebuild'; btn.disabled = false; }, 2000);
                    })
                    .catch(function () {
                        btn.textContent = 'Error';
                        setTimeout(function () { btn.textContent = 'Rebuild'; btn.disabled = false; }, 2000);
                    });
            });
        }
    }
})();
