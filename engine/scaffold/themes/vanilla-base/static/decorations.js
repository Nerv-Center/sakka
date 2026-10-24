// Sakka decoration layers bootstrap.
//
// Reads window.__sakka_deco_layers (injected by builder from theme settings)
// and creates DOM elements for each layer.
//
// window.__sakka_deco_layers is a scope-keyed object:
//   { "default": [...layers], "homepage": [...], "space.blog": [...] }
// The scope is read from <body data-scope>; falls back to "default".
//
// Layer types:
//   - wallpaper: fills background via a div with background-image CSS
//   - floating: absolute-positioned image (character illustration, ornament)
//
// Rendering order: layers are rendered bottom-to-top (first in array = back).
// All layers sit between .sakka-page and the effect canvas.
//
// Dark/light visibility is handled via data-deco-vis attribute + CSS.

(function () {
  'use strict';

  var decoMap = window.__sakka_deco_layers || {};
  var scope = document.body.getAttribute('data-scope') || 'default';
  var layers = decoMap[scope] || decoMap['default'] || [];
  if (!Array.isArray(layers) || layers.length === 0) return;

  // Film filter presets (grain layer can apply these to the page background)
  var FILM_PRESETS = {
    none: 'none',
    bw: 'grayscale(1) contrast(1.1)',
    desaturated: 'grayscale(0.6) contrast(1.1)',
    warm: 'grayscale(0.5) sepia(0.3) contrast(1.1)',
    cool: 'grayscale(0.5) saturate(1.2) hue-rotate(10deg) contrast(1.05)',
    faded: 'grayscale(0.4) contrast(0.85) brightness(1.1)'
  };

  // Container for all decoration layers — sits after .sakka-page
  var container = document.createElement('div');
  container.className = 'sakka-deco-container';
  container.setAttribute('aria-hidden', 'true');

  // Insert after .sakka-page, or .page-bg in older markup (or as first child of body)
  var pageBg = document.querySelector('.sakka-page, .page-bg');
  if (pageBg && pageBg.nextSibling) {
    pageBg.parentNode.insertBefore(container, pageBg.nextSibling);
  } else {
    document.body.insertBefore(container, document.body.firstChild);
  }

  for (var i = 0; i < layers.length; i++) {
    var layer = layers[i];

    // Grain layers don't need a URL — handle film filter then skip DOM element
    if (layer.placement === 'grain') {
      if (!layer.visible) continue;
      var preset = layer.filmPreset || 'none';
      if (preset !== 'none' && FILM_PRESETS[preset] && pageBg) {
        pageBg.style.filter = FILM_PRESETS[preset];
      }
      continue;
    }

    if (!layer.url || !layer.visible) continue;

    var el = document.createElement('div');
    el.className = 'sakka-deco-layer sakka-page-decoration';
    el.setAttribute('data-deco-vis', layer.visibility || 'both');
    el.style.zIndex = String(i);

    if (layer.placement === 'wallpaper') {
      el.classList.add('sakka-deco-wallpaper');
      // A quoted CSS string: media names may hold ' ( ) and the server keeps
      // " and \ out of layer urls, so the url can't end the string early.
      el.style.backgroundImage = 'url("' + layer.url + '")';
      el.style.backgroundSize = layer.size || 'cover';
      el.style.backgroundPosition = layer.position || 'center center';
      el.style.backgroundRepeat = layer.repeat || 'no-repeat';
      el.style.backgroundAttachment = layer.attachment || 'scroll';
      el.style.opacity = String((layer.opacity || 100) / 100);
      el.style.mixBlendMode = layer.blend || 'normal';
    } else if (layer.placement === 'floating') {
      el.classList.add('sakka-deco-floating');
      el.style.left = (layer.x != null ? layer.x : 50) + '%';
      el.style.top = (layer.y != null ? layer.y : 50) + '%';
      el.style.width = (layer.width || 300) + 'px';
      el.style.transform =
        'translate(-50%, -50%)' +
        ' scale(' + (layer.scale != null ? layer.scale : 1) + ')' +
        ' rotate(' + (layer.rotate || 0) + 'deg)';
      el.style.opacity = String((layer.opacity || 100) / 100);
      el.style.mixBlendMode = layer.blend || 'normal';

      var img = document.createElement('img');
      img.src = layer.url;
      img.alt = '';
      img.style.width = '100%';
      img.style.height = 'auto';
      img.draggable = false;
      el.appendChild(img);
    }

    container.appendChild(el);
  }
})();
