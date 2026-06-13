// Custom cards with a video background: play the looping video only while the
// card is on screen, and only when the visitor hasn't asked to reduce motion.
// Otherwise the poster (the space's cover image) stays. Keeps a feed of these
// cards from decoding many videos at once.
(function () {
  if (window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
    return; // honor reduced motion: leave every card on its poster
  }
  var vids = document.querySelectorAll('.space-card--custom video.space-card-cc-media, .space-card--feature video.feature-video');
  if (!vids.length || !('IntersectionObserver' in window)) return;

  var io = new IntersectionObserver(function (entries) {
    entries.forEach(function (entry) {
      var v = entry.target;
      if (entry.isIntersecting) {
        var p = v.play();
        if (p && typeof p.catch === 'function') p.catch(function () {});
      } else {
        v.pause();
      }
    });
  }, { threshold: 0.2 });

  vids.forEach(function (v) { io.observe(v); });
})();
