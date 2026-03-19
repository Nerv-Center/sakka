// Built-in background effects for Sakka homepage sections.
//
// Two initialization modes:
//
// 1. Data-attribute (theme author places manually):
//   <div data-sakka-bg="starfield" data-stars="800" data-drift="left">
//     <canvas class="sakka-bg-canvas"></canvas>
//   </div>
//
// 2. Auto-init from global config (injected by builder from theme settings):
//   <script>window.__sakka_bg={effect:"starfield",target:".home",stars:800,
//     drift:"left",speed:"slow",shooting:true,parallax:true};</script>
//   The script auto-creates the canvas and applies classes to the target element.
//
// Supported backgrounds: starfield
// Respects prefers-reduced-motion.

(function () {
  'use strict';

  var reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  // ── Starfield renderer ──

  function initStarfield(container, config) {
    var isBody = container === document.body || container === document.documentElement;

    // Create canvas if not present (auto-init mode)
    var canvas = container.querySelector('.sakka-bg-canvas');
    if (!canvas) {
      canvas = document.createElement('canvas');
      canvas.className = 'sakka-bg-canvas';
      // For body-level targets, use fixed positioning so canvas covers full viewport.
      // For other containers, use absolute positioning within the relative parent.
      if (isBody) {
        canvas.style.cssText = 'position:fixed;top:0;left:0;width:100vw;height:100vh;z-index:0;pointer-events:none;';
      } else {
        canvas.style.cssText = 'position:absolute;top:0;left:0;width:100%;height:100%;z-index:0;pointer-events:none;';
        container.style.position = 'relative';
      }
      container.insertBefore(canvas, container.firstChild);
      // Ensure all direct children sit above canvas
      for (var i = 0; i < container.children.length; i++) {
        var child = container.children[i];
        if (child !== canvas) {
          child.style.position = 'relative';
          child.style.zIndex = '1';
        }
      }
    }
    var ctx = canvas.getContext('2d');

    // Read config from data attributes OR passed config object
    var cfg = config || {};
    var starCount = parseInt(cfg.stars || container.dataset.stars) || 600;
    var drift = cfg.drift || container.dataset.drift || 'left';
    var speedPreset = cfg.speed || container.dataset.speed || 'normal';
    var showShooting = cfg.shooting !== undefined ? cfg.shooting : container.dataset.shooting !== 'false';
    var mouseParallax = cfg.parallax !== undefined ? cfg.parallax : container.dataset.parallax !== 'false';

    // Speed multiplier
    var speedMul = { slow: 0.5, normal: 1, fast: 2 }[speedPreset] || 1;

    // Drift direction vectors
    var driftVectors = {
      left:  { x: -1,   y: -0.3 },
      right: { x: 1,    y: 0.3  },
      up:    { x: 0.2,  y: -1   },
      down:  { x: -0.2, y: 1    },
      none:  { x: 0,    y: 0    },
    };
    var dv = driftVectors[drift] || driftVectors.left;

    // Star layers: dust, normal, bright, prominent
    var layerDefs = [
      { frac: 0.55, maxR: 0.6,  speed: 0.015, color: [255, 255, 255] },
      { frac: 0.28, maxR: 1.0,  speed: 0.025, color: [255, 255, 255] },
      { frac: 0.12, maxR: 1.4,  speed: 0.04,  color: [190, 210, 255] },
      { frac: 0.05, maxR: 2.0,  speed: 0.05,  color: [220, 230, 255] },
    ];

    var stars = [];
    var shootingStars = [];
    var mouseX = 0, mouseY = 0;
    var targetMouseX = 0, targetMouseY = 0;
    var frame = 0;
    var running = true;

    function resize() {
      var w, h;
      if (isBody) {
        w = window.innerWidth;
        h = window.innerHeight;
      } else {
        var rect = container.getBoundingClientRect();
        w = Math.round(rect.width);
        h = Math.round(rect.height);
      }
      if (w < 1 || h < 1) return; // not visible yet
      canvas.width = w;
      canvas.height = h;
    }

    function initStars() {
      stars = [];
      var w = container.offsetWidth;
      var h = container.offsetHeight;

      for (var li = 0; li < layerDefs.length; li++) {
        var layer = layerDefs[li];
        var count = Math.round(starCount * layer.frac);
        for (var i = 0; i < count; i++) {
          // Randomize twinkle behavior per star
          var style = Math.random();
          var twinkleSpeed, twinkleDepth;
          if (style < 0.4) {
            // Barely twinkle (steady)
            twinkleSpeed = Math.random() * 0.003 + 0.001;
            twinkleDepth = Math.random() * 0.15;
          } else if (style < 0.75) {
            // Gentle pulse
            twinkleSpeed = Math.random() * 0.01 + 0.004;
            twinkleDepth = Math.random() * 0.3 + 0.1;
          } else if (style < 0.92) {
            // Noticeable twinkle
            twinkleSpeed = Math.random() * 0.025 + 0.01;
            twinkleDepth = Math.random() * 0.4 + 0.2;
          } else {
            // Dramatic scintillation
            twinkleSpeed = Math.random() * 0.06 + 0.03;
            twinkleDepth = Math.random() * 0.5 + 0.4;
          }

          stars.push({
            x: Math.random() * (w + 200) - 100,
            y: Math.random() * (h + 200) - 100,
            r: Math.random() * layer.maxR + 0.2,
            baseAlpha: Math.random() * 0.5 + 0.2,
            twinkleSpeed: twinkleSpeed,
            twinkleDepth: twinkleDepth,
            twinkleOffset: Math.random() * Math.PI * 2,
            twinkleSpeed2: Math.random() * 0.007 + 0.002,
            twinkleOffset2: Math.random() * Math.PI * 2,
            speed: layer.speed * (0.7 + Math.random() * 0.6) * speedMul,
            color: layer.color,
            parallaxFactor: layer.speed * 15,
          });
        }
      }
    }

    function maybeSpawnShootingStar() {
      if (!showShooting || reducedMotion) return;
      if (Math.random() > 0.003) return;
      var w = container.offsetWidth;
      var h = container.offsetHeight;
      var angle = Math.random() * 0.4 + 0.3;
      shootingStars.push({
        x: Math.random() * w * 0.8,
        y: Math.random() * h * 0.3,
        vx: Math.cos(angle) * (6 + Math.random() * 4),
        vy: Math.sin(angle) * (6 + Math.random() * 4),
        life: 1,
        decay: 0.015 + Math.random() * 0.01,
        len: 40 + Math.random() * 60,
      });
    }

    function draw() {
      if (!running) return;
      var w = canvas.width;
      var h = canvas.height;
      if (w < 1 || h < 1) { requestAnimationFrame(draw); return; }
      ctx.clearRect(0, 0, w, h);

      // Smooth mouse tracking
      mouseX += (targetMouseX - mouseX) * 0.05;
      mouseY += (targetMouseY - mouseY) * 0.05;
      frame++;

      // Draw stars
      for (var i = 0; i < stars.length; i++) {
        var s = stars[i];

        // Drift
        if (!reducedMotion) {
          s.x += dv.x * s.speed;
          s.y += dv.y * s.speed;
          // Wrap around
          if (s.x < -100) s.x = w + 100;
          if (s.y < -100) s.y = h + 100;
          if (s.x > w + 100) s.x = -100;
          if (s.y > h + 100) s.y = -100;
        }

        // Mouse parallax offset
        var px = s.x + (mouseParallax ? mouseX * s.parallaxFactor : 0);
        var py = s.y + (mouseParallax ? mouseY * s.parallaxFactor : 0);

        // Twinkle — two overlapping sine waves
        var twinkle = 1;
        if (!reducedMotion) {
          var wave1 = Math.sin(frame * s.twinkleSpeed + s.twinkleOffset);
          var wave2 = Math.sin(frame * s.twinkleSpeed2 + s.twinkleOffset2);
          twinkle = 1 - s.twinkleDepth * (0.6 * wave1 + 0.4 * wave2 + 1) * 0.5;
        }
        var alpha = s.baseAlpha * twinkle;

        ctx.beginPath();
        ctx.arc(px, py, s.r, 0, Math.PI * 2);
        ctx.fillStyle = 'rgba(' + s.color[0] + ',' + s.color[1] + ',' + s.color[2] + ',' + alpha + ')';
        ctx.fill();
      }

      // Shooting stars
      maybeSpawnShootingStar();
      for (var j = shootingStars.length - 1; j >= 0; j--) {
        var ss = shootingStars[j];
        ss.x += ss.vx;
        ss.y += ss.vy;
        ss.life -= ss.decay;
        if (ss.life <= 0) { shootingStars.splice(j, 1); continue; }

        var tailX = ss.x - ss.vx * (ss.len / 6);
        var tailY = ss.y - ss.vy * (ss.len / 6);
        var grad = ctx.createLinearGradient(tailX, tailY, ss.x, ss.y);
        grad.addColorStop(0, 'rgba(255,255,255,0)');
        grad.addColorStop(1, 'rgba(255,255,255,' + (ss.life * 0.8) + ')');

        ctx.beginPath();
        ctx.moveTo(tailX, tailY);
        ctx.lineTo(ss.x, ss.y);
        ctx.strokeStyle = grad;
        ctx.lineWidth = 1.5;
        ctx.stroke();
      }

      requestAnimationFrame(draw);
    }

    // Mouse tracking (scoped to container)
    if (mouseParallax && !reducedMotion) {
      document.addEventListener('mousemove', function (e) {
        var cx = window.innerWidth / 2;
        var cy = window.innerHeight / 2;
        targetMouseX = (e.clientX - cx) / cx;
        targetMouseY = (e.clientY - cy) / cy;
      });
    }

    // Scroll parallax — canvas moves slower than scroll
    if (!reducedMotion) {
      var content = container.querySelector('.section-wrap > :not(.sakka-bg-canvas)') ||
                    container.querySelector(':not(.sakka-bg-canvas)');
      window.addEventListener('scroll', function () {
        var rect = container.getBoundingClientRect();
        var viewH = window.innerHeight;
        // Only parallax while container is in view
        if (rect.bottom < 0 || rect.top > viewH) return;
        var progress = -rect.top / (rect.height || 1);
        canvas.style.transform = 'translateY(' + (progress * 40) + 'px)';
      }, { passive: true });
    }

    // Visibility: pause when off-screen
    var visObserver = new IntersectionObserver(function (entries) {
      running = entries[0].isIntersecting;
      if (running) draw();
    }, { threshold: 0 });
    visObserver.observe(container);

    // Init
    resize();
    initStars();
    draw();

    // Handle resize
    var resizeTimer;
    window.addEventListener('resize', function () {
      clearTimeout(resizeTimer);
      resizeTimer = setTimeout(function () {
        resize();
        initStars();
      }, 200);
    });
  }

  // ── Bootstrap ──

  var renderers = {
    starfield: initStarfield,
  };

  // Mode 1: data-attribute elements
  document.querySelectorAll('[data-sakka-bg]').forEach(function (el) {
    var bg = el.dataset.sakkaBg;
    if (renderers[bg]) renderers[bg](el);
  });

  // Mode 2: auto-init from global config (injected by builder)
  var globalCfg = window.__sakka_bg;
  if (globalCfg && globalCfg.effect && renderers[globalCfg.effect]) {
    var target = document.querySelector(globalCfg.target || '.home');
    if (target) {
      // Apply classes and attribute for CSS styling
      target.classList.add('sakka-bg-' + globalCfg.effect);
      target.setAttribute('data-sakka-bg', globalCfg.effect);
      renderers[globalCfg.effect](target, globalCfg);
    }
  }
})();
