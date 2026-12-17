// sakka.typ — Sakka helper library for web-enriched Typst content.
//
// Usage: #import "sakka.typ": youtube, web-img, accordion, sort-table, spoiler, carousel, compare, media
//
// These helpers emit HTML via html.elem() for elements that have no
// native Typst equivalent. Theme CSS/JS handles styling and interactivity.

/// Embed a YouTube video via iframe.
///
/// ```typst
/// #youtube("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
/// #youtube("dQw4w9WgXcQ")                         // just the ID
/// #youtube("dQw4w9WgXcQ", width: "100%", height: "400")
/// ```
#let youtube(url-or-id, width: "560", height: "315") = {
  let id = if url-or-id.contains("youtu") {
    // Extract ID from full URL variants
    let parts = if url-or-id.contains("v=") {
      url-or-id.split("v=").last()
    } else {
      url-or-id.split("/").last()
    }
    // Strip any query params after the ID
    if parts.contains("&") { parts.split("&").first() }
    else if parts.contains("?") { parts.split("?").first() }
    else { parts }
  } else {
    url-or-id
  }
  let src = "https://www.youtube.com/embed/" + id
  html.elem("div", attrs: (class: "video-embed"),
    html.elem("iframe", attrs: (
      src: src,
      width: width,
      height: height,
      style: "border:none; border-radius:8px; max-width:100%",
      allowfullscreen: "",
      loading: "lazy",
    ))
  )
}

// ── Media ────────────────────────────────────────────────────────────────────

#let _video-exts = (".mp4", ".webm", ".mov", ".ogg", ".ogv")

#let _is-video(src) = {
  let lower = lower(src)
  _video-exts.any(ext => lower.ends-with(ext))
}

/// Convert a Typst value to a CSS string.
/// Accepts: str ("100%"), ratio (100%), length (300pt), relative (100% + 2pt),
/// or auto. Returns a CSS-compatible string.
#let _to-css(val) = {
  if type(val) == str { val }
  else if val == auto { "auto" }
  else { repr(val) }
}

/// Include an image or video from the media library or an external URL.
///
/// Accepts a media filename *or* a full URL. Filenames are resolved to the
/// configured media URL — `/media/{name}` for local storage or the S3 CDN.
/// Full URLs (`http://` / `https://`) are used as-is.
///
/// Video files (`.mp4`, `.webm`, `.mov`, `.ogg`, `.ogv`) automatically
/// render as `<video>` with playback controls. Everything else renders
/// as `<img>`.
///
/// Unlike Typst's native `#image()`, this outputs HTML tags directly
/// with no base64 embedding — much better for web performance.
///
/// Parameters mirror Typst's `#image()` where applicable:
/// - `width`: CSS width (default "100%")
/// - `height`: CSS height (default "auto")
/// - `fit`: "cover" | "contain" | "stretch" — maps to CSS object-fit (default "cover")
/// - `scaling`: "smooth" | "pixelated" — maps to CSS image-rendering (default none)
/// - `alt`: alt text for images
/// - `caption`: wraps in <figure> with <figcaption>
///
/// ```typst
/// #import "sakka.typ": media
///
/// #media("photo.jpg")                                      // basic
/// #media("clip.mp4")                                       // video
/// #media("photo.jpg", alt: "A scenic view")                // with alt
/// #media("photo.jpg", caption: [Photo by Someone])         // with caption
/// #media("banner.png", width: 60%, height: 300pt)          // sized (native)
/// #media("banner.png", width: "60%", height: "300px")      // sized (strings)
/// #media("banner.png", fit: "contain", height: 200pt)      // contain
/// #media("pixel-art.png", scaling: "pixelated")            // crisp pixels
/// #media("hero.jpg", width: 100%, height: 400pt, fit: "cover") // hero
/// ```
#let media(src, alt: "", decorative: false, caption: none, width: 100%, height: auto, fit: "cover", scaling: none, align: left) = {
  let url = if src.starts-with("http://") or src.starts-with("https://") {
    src
  } else {
    "__MEDIA_BASE__/" + src
  }

  // Convert Typst native values to CSS strings
  let w = _to-css(width)
  let h = _to-css(height)
  let has-height = h != "auto"

  // Convert alignment to CSS text-align value.
  // Accepts native Typst alignment (left, center, right) or string fallback.
  let css-align = if type(align) == str { align }
    else if align == center { "center" }
    else if align == right { "right" }
    else { "left" }

  // Build style string
  let style = "width:" + w + "; height:" + h + "; border-radius:8px"
  if fit != "cover" or has-height {
    let css-fit = if fit == "stretch" { "fill" } else { fit }
    style = style + "; object-fit:" + css-fit
    if css-fit == "cover" {
      style = style + "; object-position:var(--focal, 50% 50%)"
    }
  }
  if scaling == "pixelated" {
    style = style + "; image-rendering:pixelated"
  }
  // Alignment via margin (works inside any container, including spoilers)
  if css-align == "center" {
    style = style + "; display:block; margin-left:auto; margin-right:auto"
  } else if css-align == "right" {
    style = style + "; display:block; margin-left:auto"
  }

  let image-alt = if decorative {
    ""
  } else if alt.trim() == "" {
    "\u{e000}library-alt\u{e000}"
  } else {
    alt
  }
  let elem = if _is-video(src) {
    html.elem("video", attrs: (
      src: url,
      controls: "",
      preload: "metadata",
      style: style,
    ))
  } else {
    html.elem("img", attrs: (
      src: url,
      alt: image-alt,
      style: style,
      loading: "lazy",
    ))
  }
  let result = if caption != none {
    html.elem("figure", attrs: (class: "sakka-figure"),
      elem + html.elem("figcaption", caption)
    )
  } else {
    elem
  }
  result
}

/// Deprecated — use #media() instead, which handles both URLs and filenames.
#let web-img(url, alt: "", decorative: false, caption: none, width: "80%") = {
  media(url, alt: alt, decorative: decorative, caption: caption, width: width)
}

/// Create a collapsible accordion section using native <details>/<summary>.
///
/// ```typst
/// #accordion("What is Sakka?")[
///   Sakka is a Typst-based static blog engine.
/// ]
/// #accordion("More info", open: true)[Content shown by default.]
/// ```
#let accordion(title, open: false, body) = {
  let attrs = if open { (open: "") } else { (:) }
  html.elem("details", attrs: attrs,
    html.elem("summary", [#title]) + body
  )
}

/// Create a link to another page by its slug, resolved at build time.
///
/// Prefer the `[[slug]]` shorthand in content; use this function when you
/// need to embed a wikilink inside a Typst expression or code block.
///
/// ```typst
/// #import "sakka.typ": wikilink
/// See #wikilink("goku") for the character overview.
/// #wikilink("goku", [Son Goku])   // custom display text
/// ```
#let wikilink(slug, display: none) = {
  let label = if display != none { display } else { [#slug] }
  html.elem("a", attrs: (href: "__wikilink:" + slug, class: "wikilink"), label)
}

/// Create a table with proper <thead>, <tbody>, and optional <tfoot>.
///
/// Theme JS hooks into `table.sortable` to add click-to-sort.
///
/// ```typst
/// #sort-table(
///   headers: ([Language], [Year], [Typing]),
///   (
///     ([Rust],   [2015], [Static]),
///     ([Python], [1991], [Dynamic]),
///     ([Go],     [2012], [Static]),
///   ),
/// )
///
/// // With a footer row:
/// #sort-table(
///   headers: ([Item], [Price]),
///   footer: ([Total], [€42]),
///   (
///     ([Widget], [€12]),
///     ([Gadget], [€30]),
///   ),
/// )
/// ```
#let sort-table(headers: (), footer: none, rows) = {
  // Build header row
  let th-cells = headers.map(h => html.elem("th", h)).join()
  let thead = html.elem("thead",
    html.elem("tr", th-cells)
  )

  // Build body rows
  let body-rows = rows.map(row => {
    let td-cells = row.map(cell => html.elem("td", cell)).join()
    html.elem("tr", td-cells)
  }).join()
  let tbody = html.elem("tbody", body-rows)

  // Build optional footer
  let tfoot = if footer != none {
    let tf-cells = footer.map(f => html.elem("td", f)).join()
    html.elem("tfoot", html.elem("tr", tf-cells))
  }

  let table-content = thead + tbody
  if tfoot != none {
    table-content = table-content + tfoot
  }

  html.elem("table", attrs: (class: "sortable"), table-content)
}

#let _sp-counter = counter("sakka-spoiler")

/// Hide content behind a spoiler overlay. Click to reveal, re-hideable.
///
/// ```typst
/// #import "sakka.typ": spoiler
///
/// #spoiler[Snape kills Dumbledore.]
/// #spoiler(style: "mosaic")[#media("reveal.png")]
/// #spoiler(style: "censored")[#media("sensitive.png")]
/// #spoiler(style: "block")[Trigger warning content.]
/// #spoiler(style: "block",
///          bg: "radial-gradient(circle, rgba(255,255,255,.25) 2px, transparent 2px) center/18px 18px, #111",
///          label: "⚠ NSFW")[#media("nsfw.png")]
/// #spoiler(style: "redacted")[Inline censored text.]
/// ```
///
/// Styles: "blur" (default) | "mosaic" | "censored" | "block" | "redacted"
/// bg:    CSS background value for the block overlay (e.g. gradient or
///        pattern). Only used when style is "block". Defaults to
///        --spoiler-placeholder-bg.
#let spoiler(body, style: "blur", label: none, bg: "") = {
  _sp-counter.step()
  context {
    let id = "sp-" + str(_sp-counter.at(here()).first())

    let checkbox = html.elem("input", attrs: (
      type: "checkbox", id: id, class: "sp-toggle sakka-spoiler-toggle",
    ))

    // ── Redacted style: inline <span>, no checkbox/button ──
    if style == "redacted" {
      return html.elem("span", attrs: (class: "sp-redacted sakka-spoiler-redacted sakka-spoiler--redacted"),
        html.elem("span", attrs: (class: "sp-redacted-text sakka-spoiler-redacted-text"), body)
      )
    }

    // ── Block styles: checkbox + wrapper + overlay button ──
    let content-body = html.elem("div", attrs: (class: "sp-body sakka-spoiler-body"), body)
    let inner = if style == "block" {
      content-body
    } else {
      html.elem("div", attrs: (class: "sp-" + style), content-body)
    }

    let btn-class = if style == "block" { "sp-btn sp-btn-dark sakka-spoiler-button" } else { "sp-btn sakka-spoiler-button" }
    let btn-attrs = if bg != "" {
      ("for": id, class: btn-class, style: "background:" + bg)
    } else {
      ("for": id, class: btn-class)
    }

    // If author passes an explicit label, use it as-is (static).
    // Otherwise use a placeholder that reader JS replaces with the
    // locale-appropriate text from the data-labels JSON.
    let label-text = if label != none { label } else { "…" }

    let btn = html.elem("label", attrs: btn-attrs,
      html.elem("span", attrs: (class: "sp-btn-label sakka-spoiler-button-label"), [#label-text])
    )

    // Embed the i18n labels JSON on the outer wrapper so JS can read it.
    // __SPOILER_LABELS_JSON__ is replaced at compile time by the engine.
    let wrap-class = if ("blur", "mosaic", "censored").contains(style) {
      "sakka-spoiler sakka-spoiler--" + style
    } else {
      "sakka-spoiler"
    }
    let wrap-attrs = (class: wrap-class, "data-labels": "__SPOILER_LABELS_JSON__")
    let wrap-inner = html.elem("div", attrs: (class: "sp-wrap sakka-spoiler-wrap"), inner + btn)
    let rehide = html.elem("label", attrs: ("for": id, class: "sp-rehide sakka-spoiler-rehide"), [↩ Re-hide])

    html.elem("div", attrs: wrap-attrs, checkbox + wrap-inner + rehide)
  }
}

// ── Carousel ──────────────────────────────────────────────────────────────────

#let _cr-counter = counter("sakka-carousel")

/// Image carousel with navigation arrows, dot indicators, and swipe support.
///
/// ```typst
/// #import "sakka.typ": carousel
///
/// #carousel(media("photo1.jpg"), media("photo2.jpg"), media("photo3.jpg"))
/// #carousel(media("a.jpg"), media("b.jpg"), autoplay: true, interval: 3)
/// ```
///
/// Each positional argument is one slide (any content — images, text, mixed).
/// autoplay: start sliding automatically (default false)
/// interval: seconds between slides when autoplay is on (default 5)
/// loop:     wrap around at edges (default true)
#let carousel(..slides, autoplay: false, interval: 5, loop: true, fit: "cover") = {
  _cr-counter.step()
  context {
    let id = "cr-" + str(_cr-counter.at(here()).first())
    let items = slides.pos()
    let n = items.len()

    // Resolve fit to CSS class
    let fit-class = if type(fit) == str { fit } else { "cover" }

    // Build slides
    let track-children = items.map(slide =>
      html.elem("div", attrs: (class: "carousel-slide sakka-carousel-slide carousel-fit-" + fit-class), slide)
    ).join()
    let track = html.elem("div", attrs: (class: "carousel-track sakka-carousel-track"), track-children)

    // Navigation arrows
    let prev = html.elem("button", attrs: (
      class: "carousel-prev sakka-carousel-prev", "aria-label": "Previous slide",
    ), [‹])
    let next = html.elem("button", attrs: (
      class: "carousel-next sakka-carousel-next", "aria-label": "Next slide",
    ), [›])

    // Dot container (dots are generated by JS based on slide count)
    let dots = html.elem("div", attrs: (class: "carousel-dots sakka-carousel-dots"))

    let attrs = (
      class: "sakka-carousel",
      id: id,
      "data-autoplay": if autoplay { "true" } else { "false" },
      "data-interval": str(interval * 1000),
      "data-loop": if loop { "true" } else { "false" },
    )
    html.elem("div", attrs: attrs, track + prev + next + dots)
  }
}

// ── Compare slider ───────────────────────────────────────────────────────────

#let _cm-counter = counter("sakka-compare")

/// Before/after image (or video) comparison slider with a drag handle.
///
/// ```typst
/// #import "sakka.typ": compare, media
///
/// #compare("before.jpg", "after.jpg")
/// #compare("old.jpg", "new.jpg", label-before: "2020", label-after: "2024")
/// #compare("raw.mp4", "graded.mp4")
/// #compare("https://example.com/a.jpg", "https://example.com/b.jpg",
///          alt-before: "Original", alt-after: "Edited", position: 30)
/// ```
///
/// Both positional args accept a media filename or full URL. Video files
/// are auto-detected by extension (.mp4, .webm, .mov, .ogg, .ogv).
///
/// position: initial handle position, 0–100 (default 50)
/// label-before / label-after: optional overlay text badges
/// alt-before / alt-after: alt text for images (ignored for video)
#let compare(before, after, position: 50, label-before: none, label-after: none, alt-before: "", alt-after: "") = {
  _cm-counter.step()
  context {
    let id = "cm-" + str(_cm-counter.at(here()).first())

    // Resolve URLs via media base
    let before-url = if before.starts-with("http://") or before.starts-with("https://") {
      before
    } else {
      "__MEDIA_BASE__/" + before
    }
    let after-url = if after.starts-with("http://") or after.starts-with("https://") {
      after
    } else {
      "__MEDIA_BASE__/" + after
    }

    // Build before element (base layer, sets aspect ratio)
    let before-elem = if _is-video(before) {
      html.elem("video", attrs: (
        class: "compare-before sakka-compare-before", src: before-url,
        muted: "", playsinline: "", loop: "", preload: "metadata",
      ))
    } else {
      html.elem("img", attrs: (
        class: "compare-before sakka-compare-before", src: before-url,
        alt: alt-before, loading: "lazy",
      ))
    }

    // Build after element (inside clipped overlay)
    let after-inner = if _is-video(after) {
      html.elem("video", attrs: (
        src: after-url, muted: "", playsinline: "", loop: "", preload: "metadata",
      ))
    } else {
      html.elem("img", attrs: (
        src: after-url, alt: alt-after, loading: "lazy",
      ))
    }
    let after-elem = html.elem("div", attrs: (class: "compare-after sakka-compare-after"), after-inner)

    // Optional labels
    let labels = {
      let l = []
      if label-before != none {
        l = l + html.elem("span", attrs: (class: "compare-label compare-label-before sakka-compare-label"), [#label-before])
      }
      if label-after != none {
        l = l + html.elem("span", attrs: (class: "compare-label compare-label-after sakka-compare-label"), [#label-after])
      }
      l
    }

    // Play button for video comparisons
    let play-btn = if _is-video(before) or _is-video(after) {
      html.elem("button", attrs: (
        class: "compare-play sakka-compare-play", "aria-label": "Play both videos",
      ),
        html.elem("svg", attrs: (viewBox: "0 0 24 24", fill: "currentColor", width: "24", height: "24"),
          html.elem("polygon", attrs: (points: "6,3 20,12 6,21"))
        )
      )
    }

    // Handle: line + thumb + line
    let thumb-svg = html.elem("svg", attrs: (
      viewBox: "0 0 24 24", fill: "none", stroke: "currentColor",
      "stroke-width": "2.5", "stroke-linecap": "round",
      width: "20", height: "20",
    ),
      html.elem("polyline", attrs: (points: "9,6 3,12 9,18"))
      + html.elem("polyline", attrs: (points: "15,6 21,12 15,18"))
    )
    let handle = html.elem("div", attrs: (
      class: "compare-handle sakka-compare-handle",
      role: "slider",
      tabindex: "0",
      "aria-label": "Image comparison slider",
      "aria-valuenow": str(position),
      "aria-valuemin": "0",
      "aria-valuemax": "100",
    ),
      html.elem("div", attrs: (class: "compare-handle-line sakka-compare-handle-line"))
      + html.elem("div", attrs: (class: "compare-handle-thumb sakka-compare-handle-thumb"), thumb-svg)
      + html.elem("div", attrs: (class: "compare-handle-line sakka-compare-handle-line"))
    )

    let attrs = (
      class: "sakka-compare",
      id: id,
      "data-position": str(position),
    )

    let children = before-elem + after-elem + labels
    if _is-video(before) or _is-video(after) {
      children = children + play-btn
    }
    children = children + handle

    html.elem("div", attrs: attrs, children)
  }
}
