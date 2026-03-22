// Sakka decoration layers bootstrap.
//
// Reads window.__sakka_deco_layers (injected by builder from theme settings)
// and creates DOM elements for each layer.
//
// Layer types:
//   - wallpaper: fills background via a div with background-image CSS
//   - floating: absolute-positioned image (character illustration, ornament)
//
// Rendering order: layers are rendered bottom-to-top (first in array = back).
// All layers sit between .page-bg and the effect canvas.
//
// Dark/light visibility is handled via data-deco-vis attribute + CSS.

(function () {
  'use strict';

  var layers = window.__sakka_deco_layers;
  if (!layers || !Array.isArray(layers) || layers.length === 0) return;

  // Container for all decoration layers — sits after .page-bg
  var container = document.createElement('div');
  container.className = 'sakka-deco-container';
  container.setAttribute('aria-hidden', 'true');

  // Insert after .page-bg (or as first child of body)
  var pageBg = document.querySelector('.page-bg');
  if (pageBg && pageBg.nextSibling) {
    pageBg.parentNode.insertBefore(container, pageBg.nextSibling);
  } else {
    document.body.insertBefore(container, document.body.firstChild);
  }

  for (var i = 0; i < layers.length; i++) {
    var layer = layers[i];
    if (!layer.url || !layer.visible) continue;

    var el = document.createElement('div');
    el.className = 'sakka-deco-layer';
    el.setAttribute('data-deco-vis', layer.visibility || 'both');
    el.style.zIndex = String(i);

    if (layer.placement === 'wallpaper') {
      el.classList.add('sakka-deco-wallpaper');
      el.style.backgroundImage = 'url(' + layer.url + ')';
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
