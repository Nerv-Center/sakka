// Sakka background effects bootstrap.
//
// Delegates to SakkaEffects (sakka-effects.min.js) which must be loaded first.
//
// Two initialization modes:
//
// 1. Data-attribute (theme author places manually):
//   <div data-sakka-bg="starfield" data-stars="800" data-drift="left">
//     <canvas class="sakka-bg-canvas"></canvas>
//   </div>
//
// 2. Auto-init from per-page config (injected by builder from theme settings):
//   <script src="/static/bg-config.js"></script>
//   Sets window.__sakka_bg_scopes as a scope-keyed object dispatched off
//   <body data-scope>. Scope values: "default", "homepage", "space.<slug>".
//   Falls back to the "default" scope when the page's scope has no entry.
//
// Supported effects: starfield, topographic, camouflage, lava, prism,
//   mondrian, grain, pappi, sky
//   (keep SUPPORTED below in sync with the sakka-effects registry / the
//   editor's useThemeEffect effect list — an omission silently drops a
//   selectable, previewable effect on published pages)
// Respects prefers-reduced-motion (handled by each effect internally).

(function () {
  'use strict';

  if (typeof SakkaEffects === 'undefined' || !SakkaEffects.createEffect) {
    console.warn('sakka: SakkaEffects not loaded — backgrounds disabled');
    return;
  }

  function initEffect(container, effectName, config) {
    // Create canvas if not present (auto-init mode)
    var canvas = container.querySelector('.sakka-bg-canvas');
    if (!canvas) {
      canvas = document.createElement('canvas');
      canvas.className = 'sakka-bg-canvas';
      canvas.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;z-index:1;pointer-events:none;';
      container.style.position = container.style.position || 'relative';
      container.insertBefore(canvas, container.firstChild);
    }

    // Build options from data attributes and config
    var opts = { canvas: canvas };
    var cfg = config || {};

    // Copy all data-* attributes and config properties as options
    if (container.dataset) {
      for (var key in container.dataset) {
        if (key !== 'sakkaBg') opts[key] = container.dataset[key];
      }
    }
    for (var k in cfg) {
      if (k !== 'effect' && k !== 'target') opts[k] = cfg[k];
    }

    // Parse numeric values
    if (opts.stars) opts.stars = parseInt(opts.stars);
    if (opts.speed && !isNaN(parseInt(opts.speed))) opts.speed = parseInt(opts.speed);
    if (opts.density) opts.density = parseInt(opts.density);
    if (opts.scheme) opts.scheme = parseInt(opts.scheme);

    // Parse boolean values
    if (opts.shooting === 'false') opts.shooting = false;
    if (opts.shooting === 'true') opts.shooting = true;
    if (opts.parallax === 'false') opts.parallax = false;
    if (opts.parallax === 'true') opts.parallax = true;

    try {
      var effect = SakkaEffects.createEffect(effectName, opts);

      // Only run when visible (IntersectionObserver)
      if (window.IntersectionObserver) {
        var observer = new IntersectionObserver(function (entries) {
          if (entries[0].isIntersecting) {
            effect.start();
            observer.disconnect();
          }
        }, { threshold: 0.05 });
        observer.observe(container);
      } else {
        effect.start();
      }
    } catch (e) {
      console.warn('sakka: Failed to init effect "' + effectName + '":', e.message);
    }
  }

  // Backdrop: a document-anchored top artwork (image or looping muted video)
  // from the scope config's `backdrop` object - scrolls away under the content
  // and dissolves into the page background (mask fade), or ends on its own
  // authored edge (fade "none", the Steam-sale way). Values are defensively
  // clamped here; the server guards injection (appearance_value_is_safe).
  function initBackdrop(bd) {
    if (!bd || bd.visible === false) return;
    if (document.querySelector('.sakka-page-backdrop, .page-backdrop')) return;
    var img = typeof bd.image === 'string' ? bd.image : '';
    var vid = typeof bd.video === 'string' ? bd.video : '';
    if (!img && !vid) return;

    var MODES = ['scroll', 'parallax', 'fixed'];
    var FADES = { none: '', short: '18%', medium: '34%', long: '55%' };
    var mode = MODES.indexOf(bd.mode) !== -1 ? bd.mode : 'scroll';
    var fade = Object.prototype.hasOwnProperty.call(FADES, bd.fade) ? bd.fade : 'medium';
    var reduced = window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;

    var el = document.createElement('div');
    el.className = 'page-backdrop sakka-page-backdrop';
    el.setAttribute('aria-hidden', 'true');
    el.setAttribute('data-mode', mode);

    // height: vh|px|rem only, vh clamped to 20..200; a resolved 0 (px/rem -
    // vh can never reach 0, it's floor-clamped to 20 below) is not a valid
    // backdrop height - it would render an invisible layer while has-backdrop
    // still strips main's background, so fall back to 92vh.
    var h = typeof bd.height === 'string' && /^\d{1,4}(\.\d+)?(vh|px|rem)$/.test(bd.height) ? bd.height : '92vh';
    if (h.slice(-2) === 'vh') h = Math.min(200, Math.max(20, parseFloat(h))) + 'vh';
    if (parseFloat(h) === 0) h = '92vh';
    el.style.height = h;

    var op = typeof bd.opacity === 'number' ? Math.min(100, Math.max(10, bd.opacity)) : 100;
    if (op !== 100) el.style.opacity = String(op / 100);

    if (fade !== 'none') {
      var m = 'linear-gradient(to bottom, #000 calc(100% - ' + FADES[fade] + '), transparent 100%)';
      el.style.webkitMaskImage = m;
      el.style.maskImage = m;
    }

    // stored values are media-relative (same contract as the hero mascot);
    // absolute URLs (S3/CDN) and root-relative paths pass through unchanged -
    // mirrors mediaDisplayUrl in web/src/composables/useMediaUrls.ts.
    var mediaUrl = function (p) { return /^(https?:|\/)/.test(p) ? p : '/media/' + p; };
    // Offscreen-pause machinery, assigned below for scroll/parallax modes; kept
    // in function scope so a failed load can tear them down.
    var backdropObserver = null;
    var onParallaxScroll = null;
    // Rolls back the layer + has-backdrop if the artwork 404s or fails to decode,
    // and stops observing/scrolling the now-detached element.
    var handleMediaError = function () {
      if (el.parentNode) el.parentNode.removeChild(el);
      document.body.classList.remove('has-backdrop');
      if (backdropObserver) backdropObserver.disconnect();
      if (onParallaxScroll) window.removeEventListener('scroll', onParallaxScroll);
    };
    var media;
    if (vid && !reduced) {
      media = document.createElement('video');
      media.muted = true; media.loop = true; media.autoplay = true;
      media.setAttribute('muted', ''); media.setAttribute('playsinline', '');
      media.preload = 'metadata';
      if (img) media.poster = mediaUrl(img);
      media.onerror = handleMediaError; // attach before src so a failed load is always caught
      media.src = mediaUrl(vid);
    } else {
      if (!img) return; // video-only under reduced motion with no still: skip
      media = document.createElement('img');
      media.alt = '';
      media.decoding = 'async';
      media.onerror = handleMediaError; // attach before src so a failed load is always caught
      media.src = mediaUrl(img);
    }
    media.className = 'backdrop-media';
    el.appendChild(media);
    document.body.insertBefore(el, document.body.firstChild);
    // Content surfaces yield to the artwork (main's opaque background would
    // otherwise cover the layer entirely - see .has-backdrop in style.css).
    document.body.classList.add('has-backdrop');

    // Pause offscreen work: an autoplaying <video loop> keeps decoding after
    // being scrolled past, and the parallax listener would otherwise keep
    // scheduling rAF forever. "fixed" backdrops stay visible by design, so
    // they're exempt (no work to pause).
    var isVisible = true;
    if (mode !== 'fixed' && window.IntersectionObserver) {
      backdropObserver = new IntersectionObserver(function (entries) {
        isVisible = entries[0].isIntersecting;
        if (media.tagName === 'VIDEO') {
          if (isVisible) {
            var playing = media.play();
            if (playing && playing.catch) playing.catch(function () {});
          } else {
            media.pause();
          }
        }
      }, { threshold: 0 });
      backdropObserver.observe(el);
    }

    if (mode === 'parallax' && !reduced) {
      media.style.willChange = 'transform';
      var raf = false;
      onParallaxScroll = function () {
        if (raf || !isVisible) return;
        raf = true;
        requestAnimationFrame(function () {
          media.style.transform = 'translateY(' + (window.scrollY * 0.45) + 'px)';
          raf = false;
        });
      };
      window.addEventListener('scroll', onParallaxScroll, { passive: true });
    }
  }

  // Mode 1: data-attribute elements
  document.querySelectorAll('[data-sakka-bg]').forEach(function (el) {
    var bg = el.dataset.sakkaBg;
    if (bg) initEffect(el, bg);
  });

  // Mode 2: auto-init from global config (injected by builder)
  // Supports both legacy single-scope and new per-page scopes.
  var scopes = window.__sakka_bg_scopes;
  var legacy = window.__sakka_bg;

  if (scopes) {
    var SUPPORTED = ['starfield', 'topographic', 'camouflage', 'lava', 'prism', 'mondrian', 'grain', 'pappi', 'sky'];
    var scope = document.body.getAttribute('data-scope') || 'default';
    var cfg = scopes[scope] || scopes['default'];
    if (cfg) initBackdrop(cfg.backdrop);
    if (cfg && cfg.effect && cfg.effect !== 'none' && SUPPORTED.indexOf(cfg.effect) !== -1) {
      var target = document.querySelector(cfg.target || 'body');
      if (target) {
        target.classList.add('sakka-bg-' + cfg.effect);
        target.setAttribute('data-sakka-bg', cfg.effect);
        initEffect(target, cfg.effect, cfg);
      }
    }
  } else if (legacy && legacy.effect) {
    // Legacy single-config format (backwards compat)
    var target = document.querySelector(legacy.target || '.home');
    if (target) {
      target.classList.add('sakka-bg-' + legacy.effect);
      target.setAttribute('data-sakka-bg', legacy.effect);
      initEffect(target, legacy.effect, legacy);
    }
  }
})();
