// Scroll-reveal animations — progressive enhancement.
// Elements with data-sakka-reveal are hidden and animated into view
// when they enter the viewport.
//
// Usage:
//   <div data-sakka-reveal="fade-up">         — single element
//   <div data-sakka-reveal="fade-up" data-sakka-delay="200">  — with delay (ms)
//
// Container + staggered children:
//   <div data-sakka-stagger="fade-up">
//     <div>child 1</div>   ← each child animates in sequence
//     <div>child 2</div>
//   </div>
//   Optional: data-sakka-stagger-delay="100" (ms between children, default 80)
//
// Presets: fade-up, fade-down, fade-left, fade-right, fade-in, zoom-in
//
// Respects prefers-reduced-motion: skips all animations if user prefers reduced motion.

(function() {
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;

    var DURATION = 600; // ms
    var STAGGER_DEFAULT = 80; // ms between children
    var THRESHOLD = 0.12;

    // CSS for each preset: [initial transform, initial opacity]
    var presets = {
        'fade-up':    { transform: 'translateY(30px)',  opacity: '0' },
        'fade-down':  { transform: 'translateY(-30px)', opacity: '0' },
        'fade-left':  { transform: 'translateX(30px)',  opacity: '0' },
        'fade-right': { transform: 'translateX(-30px)', opacity: '0' },
        'fade-in':    { transform: 'none',              opacity: '0' },
        'zoom-in':    { transform: 'scale(0.92)',       opacity: '0' },
    };

    function applyInitial(el, preset) {
        var p = presets[preset] || presets['fade-up'];
        el.style.opacity = p.opacity;
        el.style.transform = p.transform;
        el.style.transition = 'none';
    }

    function reveal(el, delay) {
        setTimeout(function() {
            el.style.transition = 'opacity ' + DURATION + 'ms cubic-bezier(0.16,1,0.3,1), transform ' + DURATION + 'ms cubic-bezier(0.16,1,0.3,1)';
            el.style.opacity = '1';
            el.style.transform = 'none';
        }, delay || 0);
    }

    var observer = new IntersectionObserver(function(entries) {
        entries.forEach(function(entry) {
            if (!entry.isIntersecting) return;
            var el = entry.target;
            observer.unobserve(el);

            // Stagger container: animate children sequentially
            if (el.hasAttribute('data-sakka-stagger')) {
                var staggerDelay = parseInt(el.getAttribute('data-sakka-stagger-delay')) || STAGGER_DEFAULT;
                var baseDelay = parseInt(el.getAttribute('data-sakka-delay')) || 0;
                Array.from(el.children).forEach(function(child, i) {
                    reveal(child, baseDelay + i * staggerDelay);
                });
                return;
            }

            // Single element
            var delay = parseInt(el.getAttribute('data-sakka-delay')) || 0;
            reveal(el, delay);
        });
    }, { threshold: THRESHOLD, rootMargin: '0px 0px -30px 0px' });

    // Wire single reveal elements
    document.querySelectorAll('[data-sakka-reveal]:not([data-enhanced])').forEach(function(el) {
        el.dataset.enhanced = '1';
        var preset = el.getAttribute('data-sakka-reveal');
        applyInitial(el, preset);
        observer.observe(el);
    });

    // Wire stagger containers: hide children, observe container
    document.querySelectorAll('[data-sakka-stagger]:not([data-enhanced])').forEach(function(el) {
        el.dataset.enhanced = '1';
        var preset = el.getAttribute('data-sakka-stagger');
        Array.from(el.children).forEach(function(child) {
            applyInitial(child, preset);
        });
        observer.observe(el);
    });
})();
