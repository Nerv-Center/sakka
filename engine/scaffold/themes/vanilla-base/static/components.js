// Sortable tables — hooks into <table class="sortable"> with <thead>/<th>.
// Uses data-enhanced to skip already-wired tables on re-render.
document.querySelectorAll('table.sortable:not([data-enhanced])').forEach(function(table) {
    table.dataset.enhanced = '1';
    var headerRow = table.querySelector('thead tr');
    if (!headerRow) return;
    var ths = Array.from(headerRow.children);
    var baseText = ths.map(function(th) { return th.textContent; });

    ths.forEach(function(th, colIdx) {
        th.style.cursor = 'pointer';
        th.style.userSelect = 'none';
        th.addEventListener('click', function() {
            var tbody = table.querySelector('tbody');
            if (!tbody) return;
            var rows = Array.from(tbody.querySelectorAll('tr'));
            var asc = th.dataset.sort !== 'asc';

            ths.forEach(function(h, i) { h.dataset.sort = ''; h.textContent = baseText[i]; });
            th.dataset.sort = asc ? 'asc' : 'desc';
            th.textContent = baseText[colIdx] + (asc ? ' \u25B2' : ' \u25BC');

            rows.sort(function(a, b) {
                var aText = a.children[colIdx] ? a.children[colIdx].textContent.trim() : '';
                var bText = b.children[colIdx] ? b.children[colIdx].textContent.trim() : '';
                var aNum = parseFloat(aText);
                var bNum = parseFloat(bText);
                if (!isNaN(aNum) && !isNaN(bNum)) {
                    return asc ? aNum - bNum : bNum - aNum;
                }
                return asc ? aText.localeCompare(bText) : bText.localeCompare(aText);
            });

            rows.forEach(function(row) { tbody.appendChild(row); });
        });
    });
});

// Spoiler — progressive enhancement.
// CSS checkbox hack handles show/hide; JS adds ARIA, i18n labels, click-to-rehide.

// Resolve the spoiler label from a JSON locale map + navigator.language.
// Falls back to "en", then to the first available key.
(function() {
    var lang = (navigator.language || 'en').split('-')[0].toLowerCase();

    document.querySelectorAll('.sakka-spoiler:not([data-label-set])').forEach(function(spoiler) {
        spoiler.dataset.labelSet = '1';
        var raw = spoiler.getAttribute('data-labels');
        if (!raw) return;

        try {
            var labels = JSON.parse(raw);
            var text = labels[lang] || labels['en'] || labels[Object.keys(labels)[0]] || '';
            if (text) {
                spoiler.querySelectorAll('.sp-btn-label').forEach(function(el) {
                    el.textContent = text;
                });
            }
        } catch (_) { /* malformed JSON — leave placeholder */ }
    });
}());

document.querySelectorAll('.sp-toggle:not([data-enhanced])').forEach(function(checkbox) {
    checkbox.dataset.enhanced = '1';
    var spoiler = checkbox.closest('.sakka-spoiler');
    var wrap = spoiler ? spoiler.querySelector('.sp-wrap') : checkbox.nextElementSibling;
    var btn  = wrap ? wrap.querySelector('.sp-btn') : null;
    var body = wrap ? wrap.querySelector('.sp-body') : null;

    // Keyboard access for the reveal button.
    if (btn) {
        btn.setAttribute('role', 'button');
        btn.setAttribute('tabindex', '0');
        btn.setAttribute('aria-expanded', 'false');
        btn.addEventListener('keydown', function(e) {
            if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                checkbox.checked = true;
                checkbox.dispatchEvent(new Event('change'));
            }
        });
        checkbox.addEventListener('change', function() {
            btn.setAttribute('aria-expanded', checkbox.checked ? 'true' : 'false');
        });
    }

    // Click revealed content to re-hide.
    // Bodies that contain a <video> are excluded entirely — video interaction
    // (play, seek, volume) must work normally when the spoiler is revealed.
    // pointer-events:none (CSS) makes the listener unreachable while hidden.
    if (body && !body.querySelector('video')) {
        body.addEventListener('click', function() {
            if (!checkbox.checked) return;
            checkbox.checked = false;
            checkbox.dispatchEvent(new Event('change'));
        });
    }
});

// ── Redacted (inline spoiler) — click to toggle ────────────────────────────
document.querySelectorAll('.sp-redacted:not([data-enhanced])').forEach(function(el) {
    el.dataset.enhanced = '1';
    el.setAttribute('role', 'button');
    el.setAttribute('tabindex', '0');
    el.setAttribute('aria-label', 'Redacted — click to reveal');
    el.addEventListener('click', function() {
        el.classList.toggle('revealed');
        el.setAttribute('aria-label',
            el.classList.contains('revealed') ? 'Click to re-hide' : 'Redacted — click to reveal');
    });
    el.addEventListener('keydown', function(e) {
        if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault();
            el.click();
        }
    });
});

// ── Carousel — progressive enhancement ─────────────────────────────────────
// Without JS slides stack vertically (graceful degradation via CSS).
// JS adds sliding, dots, arrows, swipe, keyboard, and optional autoplay.

document.querySelectorAll('.sakka-carousel:not([data-enhanced])').forEach(function(carousel) {
    carousel.dataset.enhanced = '1';
    var track  = carousel.querySelector('.carousel-track');
    var slides = Array.from(carousel.querySelectorAll('.carousel-slide'));
    var prevBtn = carousel.querySelector('.carousel-prev');
    var nextBtn = carousel.querySelector('.carousel-next');
    var dotsEl = carousel.querySelector('.carousel-dots');
    if (!track || slides.length < 2) return;

    var total    = slides.length;
    var loop     = carousel.dataset.loop !== 'false';
    var autoplay = carousel.dataset.autoplay === 'true'
        && !window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    var interval = parseInt(carousel.dataset.interval) || 5000;
    var timer    = null;
    var transitioning = false;

    // Clone first and last slides for seamless infinite loop
    if (loop) {
        var firstClone = slides[0].cloneNode(true);
        var lastClone  = slides[total - 1].cloneNode(true);
        firstClone.classList.add('carousel-clone');
        lastClone.classList.add('carousel-clone');
        track.appendChild(firstClone);
        track.insertBefore(lastClone, slides[0]);
    }

    var pos = loop ? 1 : 0;
    track.style.transition = 'transform 0.4s ease';
    track.style.transform = 'translateX(-' + (pos * 100) + '%)';

    // Build dots
    var dots = [];
    if (dotsEl) {
        slides.forEach(function(_, i) {
            var dot = document.createElement('button');
            dot.className = 'carousel-dot' + (i === 0 ? ' carousel-dot-active' : '');
            dot.setAttribute('aria-label', 'Go to slide ' + (i + 1));
            dot.addEventListener('click', function() { goTo(i); });
            dotsEl.appendChild(dot);
            dots.push(dot);
        });
    }

    function updateDots() {
        var realIdx = loop ? pos - 1 : pos;
        dots.forEach(function(d, i) {
            d.classList.toggle('carousel-dot-active', i === realIdx);
        });
    }

    function goTo(realIdx) {
        if (transitioning) return;
        pos = loop ? realIdx + 1 : Math.max(0, Math.min(total - 1, realIdx));
        transitioning = true;
        track.style.transition = 'transform 0.4s ease';
        track.style.transform = 'translateX(-' + (pos * 100) + '%)';
        updateDots();
        resetAutoplay();
    }

    function slideNext() {
        if (transitioning) return;
        pos++;
        transitioning = true;
        track.style.transition = 'transform 0.4s ease';
        track.style.transform = 'translateX(-' + (pos * 100) + '%)';
        updateDots();
        resetAutoplay();
    }

    function slidePrev() {
        if (transitioning) return;
        pos--;
        transitioning = true;
        track.style.transition = 'transform 0.4s ease';
        track.style.transform = 'translateX(-' + (pos * 100) + '%)';
        updateDots();
        resetAutoplay();
    }

    // After transition ends, silently jump if on a clone
    track.addEventListener('transitionend', function() {
        transitioning = false;
        if (!loop) return;
        if (pos >= total + 1) {
            pos = 1;
            track.style.transition = 'none';
            track.style.transform = 'translateX(-' + (pos * 100) + '%)';
        }
        if (pos <= 0) {
            pos = total;
            track.style.transition = 'none';
            track.style.transform = 'translateX(-' + (pos * 100) + '%)';
        }
        updateDots();
    });

    if (prevBtn) prevBtn.addEventListener('click', slidePrev);
    if (nextBtn) nextBtn.addEventListener('click', slideNext);

    // Keyboard
    carousel.setAttribute('tabindex', '0');
    carousel.addEventListener('keydown', function(e) {
        if (e.key === 'ArrowLeft')  { e.preventDefault(); slidePrev(); }
        if (e.key === 'ArrowRight') { e.preventDefault(); slideNext(); }
    });

    // Swipe
    var startX = 0;
    carousel.addEventListener('touchstart', function(e) {
        startX = e.touches[0].clientX;
    }, { passive: true });
    carousel.addEventListener('touchend', function(e) {
        var dx = e.changedTouches[0].clientX - startX;
        if (Math.abs(dx) > 40) { dx < 0 ? slideNext() : slidePrev(); }
    }, { passive: true });

    // Autoplay
    function resetAutoplay() {
        if (timer) clearInterval(timer);
        if (autoplay) timer = setInterval(slideNext, interval);
    }
    resetAutoplay();
});

// ── Compare slider — progressive enhancement ────────────────────────────────
// CSS-only shows a 50% split. JS adds drag, keyboard, touch, and video sync.

document.querySelectorAll('.sakka-compare:not([data-enhanced])').forEach(function(compare) {
    compare.dataset.enhanced = '1';
    var afterEl = compare.querySelector('.compare-after');
    var handle  = compare.querySelector('.compare-handle');
    if (!afterEl || !handle) return;

    var beforeMedia = compare.querySelector('.compare-before');
    var afterMedia  = afterEl.querySelector('video, img');
    var playBtn     = compare.querySelector('.compare-play');
    var isVideo     = beforeMedia && beforeMedia.tagName === 'VIDEO';
    var dragging    = false;

    function updatePosition(pct) {
        pct = Math.max(0, Math.min(100, pct));
        afterEl.style.clipPath = 'inset(0 ' + (100 - pct) + '% 0 0)';
        afterEl.style.width = '100%';
        handle.style.left = pct + '%';
        handle.setAttribute('aria-valuenow', Math.round(pct));
    }

    function pctFromEvent(e) {
        var x = e.type.indexOf('touch') !== -1 ? e.touches[0].clientX : e.clientX;
        var rect = compare.getBoundingClientRect();
        return ((x - rect.left) / rect.width) * 100;
    }

    // Initial position from data attribute
    updatePosition(parseFloat(compare.dataset.position) || 50);

    // Keep after-media width in sync with container
    function syncWidth() {
        if (afterMedia) afterMedia.style.width = compare.offsetWidth + 'px';
    }
    syncWidth();
    window.addEventListener('resize', syncWidth);

    // Mouse drag
    compare.addEventListener('mousedown', function(e) {
        if (playBtn && playBtn.contains(e.target)) return;
        dragging = true;
        updatePosition(pctFromEvent(e));
    });
    document.addEventListener('mousemove', function(e) {
        if (dragging) updatePosition(pctFromEvent(e));
    });
    document.addEventListener('mouseup', function() { dragging = false; });

    // Touch drag
    compare.addEventListener('touchstart', function(e) {
        if (playBtn && playBtn.contains(e.target)) return;
        dragging = true;
        updatePosition(pctFromEvent(e));
    }, { passive: true });
    document.addEventListener('touchmove', function(e) {
        if (dragging) updatePosition(pctFromEvent(e));
    }, { passive: true });
    document.addEventListener('touchend', function() { dragging = false; });

    // Keyboard (ArrowLeft/Right ±5%)
    handle.addEventListener('keydown', function(e) {
        var cur = parseFloat(handle.getAttribute('aria-valuenow')) || 50;
        if (e.key === 'ArrowLeft')  { e.preventDefault(); updatePosition(cur - 5); }
        if (e.key === 'ArrowRight') { e.preventDefault(); updatePosition(cur + 5); }
    });

    // Video sync: play/pause both sides together
    if (isVideo && playBtn) {
        var afterVideo = afterEl.querySelector('video');
        var playing = false;

        function togglePlay() {
            if (playing) {
                beforeMedia.pause();
                if (afterVideo) afterVideo.pause();
                playBtn.classList.remove('is-playing');
            } else {
                beforeMedia.play();
                if (afterVideo) afterVideo.play();
                playBtn.classList.add('is-playing');
            }
            playing = !playing;
        }

        playBtn.addEventListener('click', function(e) {
            e.stopPropagation();
            togglePlay();
        });

        // Drift correction every 500ms
        setInterval(function() {
            if (playing && afterVideo && Math.abs(beforeMedia.currentTime - afterVideo.currentTime) > 0.1) {
                afterVideo.currentTime = beforeMedia.currentTime;
            }
        }, 500);
    } else if (playBtn) {
        playBtn.style.display = 'none';
    }
});

// ── Fixture preview messages (sent by the admin component editor) ──────────

window.addEventListener('message', function(e) {
    if (!e.data) return;

    // Filter visible sections by spoiler mode when the editor tab changes.
    // Label tab ('text') shows all sections since the label appears on every button.
    if (e.data.type === 'highlight') {
        var mode = e.data.mode;
        var showAll = mode === 'text';
        document.querySelectorAll('.preview-section').forEach(function(el) {
            el.style.display = (showAll || el.dataset.mode === mode) ? '' : 'none';
        });
        if (!showAll) {
            var first = document.querySelector('[data-mode="' + mode + '"]');
            if (first) first.scrollIntoView({ behavior: 'smooth', block: 'start' });
        }
        return;
    }

    // Swap all preview images with a custom source (DataURL or blob URL).
    if (e.data.type === 'set-image') {
        document.querySelectorAll('.sp-body img').forEach(function(img) {
            img.src = e.data.src;
        });
        return;
    }

    // Swap all preview videos with a custom blob URL.
    if (e.data.type === 'set-video') {
        document.querySelectorAll('.sp-body video').forEach(function(video) {
            video.src = e.data.src;
            video.load();
        });
        return;
    }

    // Update all spoiler reveal button labels.
    if (e.data.type === 'set-label-text') {
        document.querySelectorAll('.sp-btn-label').forEach(function(el) {
            el.textContent = e.data.text;
        });
        return;
    }

    // Set a CSS custom property on the document root (replaces direct contentDocument access).
    if (e.data.type === 'set-css-var') {
        document.documentElement.style.setProperty(e.data.name, e.data.value);
        return;
    }

    // Update censored pre-blur stdDeviation (0 = disabled).
    if (e.data.type === 'set-censor-blur') {
        var el = document.getElementById('pfc-blur');
        if (el) el.setAttribute('stdDeviation', Math.max(0, Math.min(8, parseFloat(e.data.value) || 0)));
        return;
    }

    // Show/hide carousel arrows.
    if (e.data.type === 'set-carousel-arrows') {
        document.querySelectorAll('.carousel-prev, .carousel-next').forEach(function(el) {
            el.classList.toggle('carousel-hidden', e.data.value === 'false');
        });
        return;
    }

    // Show/hide carousel dots.
    if (e.data.type === 'set-carousel-dots') {
        document.querySelectorAll('.carousel-dots').forEach(function(el) {
            el.classList.toggle('carousel-hidden', e.data.value === 'false');
        });
        return;
    }

    // Show/hide compare labels.
    if (e.data.type === 'set-compare-labels') {
        document.querySelectorAll('.compare-label').forEach(function(el) {
            el.style.display = e.data.value === 'false' ? 'none' : '';
        });
        return;
    }

    // Set figure style class.
    if (e.data.type === 'set-figure-style') {
        document.querySelectorAll('figure').forEach(function(f) {
            f.className = e.data.value ? 'figure-' + e.data.value : '';
        });
        return;
    }

    // Set figure caption alignment.
    if (e.data.type === 'set-caption-align') {
        document.querySelectorAll('figcaption').forEach(function(fc) {
            fc.style.textAlign = e.data.value;
        });
        return;
    }

    // Update mosaic SVG filter block size.
    if (e.data.type === 'set-mosaic') {
        var v    = Math.max(4, Math.min(40, parseInt(e.data.size) || 10));
        var half = Math.max(1, Math.floor(v / 2));
        var xy   = half - 1;
        ['pf-flood', 'pfc-flood'].forEach(function(id) {
            var el = document.getElementById(id);
            if (el) { el.setAttribute('x', xy); el.setAttribute('y', xy); }
        });
        ['pf-tile', 'pfc-tile'].forEach(function(id) {
            var el = document.getElementById(id);
            if (el) { el.setAttribute('width', v); el.setAttribute('height', v); }
        });
        ['pf-dilate', 'pfc-dilate'].forEach(function(id) {
            var el = document.getElementById(id);
            if (el) el.setAttribute('radius', half);
        });
    }
});

// ── Figure lightbox — click figure images to view fullscreen ──────────────

(function() {
    document.addEventListener('click', function(e) {
        var img = e.target;
        if (img.tagName !== 'IMG' || !img.closest('figure')) return;
        e.preventDefault();
        var overlay = document.createElement('div');
        overlay.className = 'figure-lightbox';
        overlay.innerHTML = '<img src="' + img.src + '" alt="' + (img.alt || '') + '">';
        overlay.addEventListener('click', function() { overlay.remove(); });
        document.body.appendChild(overlay);
    });
    document.addEventListener('keydown', function(e) {
        if (e.key === 'Escape') {
            var lb = document.querySelector('.figure-lightbox');
            if (lb) lb.remove();
        }
    });
})();

// ── Code copy button — adds a "Copy" button to every <pre> block ─────────

document.querySelectorAll('pre:not([data-enhanced])').forEach(function(pre) {
    pre.dataset.enhanced = '1';
    pre.style.position = 'relative';
    var btn = document.createElement('button');
    btn.className = 'code-copy';
    btn.textContent = 'Copy';
    btn.setAttribute('aria-label', 'Copy code to clipboard');
    btn.addEventListener('click', function() {
        var code = pre.querySelector('code');
        var text = (code || pre).textContent;
        navigator.clipboard.writeText(text).then(function() {
            btn.textContent = 'Copied!';
            setTimeout(function() { btn.textContent = 'Copy'; }, 2000);
        });
    });
    pre.appendChild(btn);
});

// ── Wiki sidebar search — filters tree items by text match ───────────────

(function() {
    var input = document.querySelector('.wiki-search-input');
    if (!input) return;

    var sidebar = input.closest('.wiki-sidebar');
    var titles  = Array.from(sidebar.querySelectorAll('.wiki-sidebar-title'));
    var trees   = Array.from(sidebar.querySelectorAll('.wiki-tree'));

    input.addEventListener('input', function() {
        var q = input.value.trim().toLowerCase();

        titles.forEach(function(title, i) {
            var tree = trees[i];
            if (!tree) return;
            var items = Array.from(tree.querySelectorAll('li'));
            var anyVisible = false;

            items.forEach(function(li) {
                var link = li.querySelector('a');
                if (!link) return;
                var match = !q || link.textContent.toLowerCase().indexOf(q) !== -1;
                li.classList.toggle('filter-hidden', !match);
                if (match) anyVisible = true;
            });

            title.classList.toggle('filter-hidden', !anyVisible);
            tree.classList.toggle('filter-hidden', !anyVisible);
        });
    });
}());

// ── Notes filter — search text + tag chip toggles ────────────────────────

(function() {
    var input = document.querySelector('.notes-search-input');
    if (!input) return;

    var entries    = Array.from(document.querySelectorAll('.note-entry'));
    var chips      = Array.from(document.querySelectorAll('.note-tag-chip[data-tag]'));
    var countEl    = document.querySelector('.notes-count');
    var activeTags = [];

    // Tag chips: click toggles filter instead of navigating
    chips.forEach(function(chip) {
        chip.addEventListener('click', function(e) {
            e.preventDefault();
            var tag = chip.dataset.tag;
            var idx = activeTags.indexOf(tag);
            if (idx === -1) {
                activeTags.push(tag);
                chip.classList.add('active');
            } else {
                activeTags.splice(idx, 1);
                chip.classList.remove('active');
            }
            applyFilter();
        });
    });

    input.addEventListener('input', applyFilter);

    // Pre-compute per-entry tag lists once
    var entryTags = entries.map(function(entry) {
        return Array.from(entry.querySelectorAll('.note-tag')).map(function(el) {
            return el.textContent.trim();
        });
    });

    function applyFilter() {
        var q = input.value.trim().toLowerCase();
        var shown = 0;
        var tagHits = {};

        entries.forEach(function(entry, i) {
            var title   = (entry.querySelector('.note-title') || {}).textContent || '';
            var excerpt = (entry.querySelector('.note-excerpt') || {}).textContent || '';
            var tags    = entryTags[i];

            // Text match: title + excerpt + tags
            var textMatch = !q || (title + ' ' + excerpt + ' ' + tags.join(' ')).toLowerCase().indexOf(q) !== -1;

            // Tag match: entry must have ALL active tags
            var tagMatch = activeTags.every(function(t) { return tags.indexOf(t) !== -1; });

            var visible = textMatch && tagMatch;
            entry.classList.toggle('filter-hidden', !visible);
            if (visible) {
                shown++;
                tags.forEach(function(t) { tagHits[t] = (tagHits[t] || 0) + 1; });
            }
        });

        // Update per-chip counts to reflect visible entries
        chips.forEach(function(chip) {
            var el = chip.querySelector('.filter-count');
            if (el) el.textContent = '(' + (tagHits[chip.dataset.tag] || 0) + ')';
        });

        // Update count display
        if (countEl) {
            var total = entries.length;
            countEl.textContent = (shown < total) ? shown + ' of ' + total + ' notes' : total + ' notes';
        }
    }
}());

// ── Directory search — filters space cards by name + description ─────────

(function() {
    var input = document.querySelector('.dir-search-input');
    if (!input) return;

    var grid    = document.querySelector('.dir-grid');
    var cards   = Array.from(grid.querySelectorAll('.dir-card'));
    var countEl = document.querySelector('.dir-count');
    var emptyEl = null;

    input.addEventListener('input', function() {
        var q = input.value.trim().toLowerCase();
        var shown = 0;

        cards.forEach(function(card) {
            var name = (card.querySelector('h2') || {}).textContent || '';
            var desc = (card.querySelector('.dir-card-desc') || {}).textContent || '';
            var match = !q || (name + ' ' + desc).toLowerCase().indexOf(q) !== -1;
            card.classList.toggle('filter-hidden', !match);
            if (match) shown++;
        });

        // Empty state
        if (shown === 0 && q) {
            if (!emptyEl) {
                emptyEl = document.createElement('div');
                emptyEl.className = 'filter-empty';
                grid.appendChild(emptyEl);
            }
            emptyEl.textContent = 'No results for \u201c' + input.value + '\u201d';
            emptyEl.style.display = '';
        } else if (emptyEl) {
            emptyEl.style.display = 'none';
        }

        // Update count
        if (countEl) {
            var total = cards.length;
            var label = countEl.textContent.replace(/^[\d]+ of [\d]+ /, '').replace(/^[\d]+ /, '');
            countEl.textContent = (shown < total) ? shown + ' of ' + total + ' ' + label : total + ' ' + label;
        }
    });
}());

// ── Hero marquee sidebar — tap-to-expand on touch (desktop uses CSS :hover) ──
document.querySelectorAll('.np-item .np-row:not([data-enhanced])').forEach(function(row) {
    row.dataset.enhanced = '1';
    row.addEventListener('click', function(e) {
        if (window.matchMedia('(hover: hover)').matches) return; // desktop hover handles it
        e.preventDefault();
        var item = row.closest('.np-item');
        var open = item.classList.contains('is-open');
        item.parentNode.querySelectorAll('.np-item.is-open').forEach(function(o) { o.classList.remove('is-open'); });
        if (!open) item.classList.add('is-open');
    });
});
