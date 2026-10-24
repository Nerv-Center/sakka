// Theme toggle + mobile nav — loaded deferred at end of <body>.
(function () {
    // Theme toggle
    var btn = document.getElementById('theme-toggle');
    if (btn) {
        btn.addEventListener('click', function () {
            var d = document.documentElement;
            var cur = d.getAttribute('data-theme');
            if (!cur) cur = window.matchMedia('(prefers-color-scheme:dark)').matches ? 'dark' : 'light';
            var next = cur === 'dark' ? 'light' : 'dark';
            d.setAttribute('data-theme', next);
            try { localStorage.setItem('theme', next); } catch (_) {}
        });
    }

    // Mobile nav toggle
    var toggle = document.querySelector('.sakka-site-header-menu-toggle, .nav-toggle');
    if (toggle) {
        toggle.addEventListener('click', function () {
            var ul = this.parentNode.querySelector('ul');
            ul.classList.toggle('nav-open');
            this.setAttribute('aria-expanded', ul.classList.contains('nav-open'));
        });
    }
})();
