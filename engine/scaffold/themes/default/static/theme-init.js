// Runs synchronously before first paint to prevent flash of wrong theme.
// Loaded render-blocking (no defer/async) in <head>.
(function() {
    var t = localStorage.getItem('theme');
    if (t) document.documentElement.setAttribute('data-theme', t);
})();
