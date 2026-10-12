// Runs synchronously before first paint to prevent flash of wrong theme/font/size.
// Loaded render-blocking (no defer/async) in <head>.
(function() {
    var d = document.documentElement;
    try {
        var t = localStorage.getItem('theme');
        if (t) d.setAttribute('data-theme', t);
        var r = JSON.parse(localStorage.getItem('reader-settings') || '{}');
        if (r.font === 'serif') d.setAttribute('data-font', 'serif');
        if (r.fontsize && r.fontsize !== 'medium') d.setAttribute('data-fontsize', r.fontsize);
        if (r.width && r.width !== 'normal') d.setAttribute('data-width', r.width);
    } catch(_) {}
})();
