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
