// sakka.typ — Sakka helper library for web-enriched Typst content.
//
// Usage: #import "sakka.typ": youtube, web-img, accordion, sort-table, spoiler, media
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
/// ```typst
/// #import "sakka.typ": media
///
/// #media("photo.jpg")                                    // image
/// #media("clip.mp4")                                     // video
/// #media("https://example.com/photo.jpg", alt: "A photo") // external URL
/// #media("photo.jpg", alt: "A scenic view", caption: [Photo by Someone])
/// #media("banner.png", width: "60%")
/// ```
#let media(src, alt: "", caption: none, width: "100%") = {
  let url = if src.starts-with("http://") or src.starts-with("https://") {
    src
  } else {
    "__MEDIA_BASE__/" + src
  }
  let elem = if _is-video(src) {
    html.elem("video", attrs: (
      src: url,
      controls: "",
      preload: "metadata",
      style: "width:" + width + "; border-radius:8px",
    ))
  } else {
    html.elem("img", attrs: (
      src: url,
      alt: alt,
      style: "width:" + width + "; border-radius:8px",
      loading: "lazy",
    ))
  }
  if caption != none {
    html.elem("figure",
      elem + html.elem("figcaption", caption)
    )
  } else {
    elem
  }
}

/// Deprecated — use #media() instead, which handles both URLs and filenames.
#let web-img(url, alt: "", caption: none, width: "80%") = {
  media(url, alt: alt, caption: caption, width: width)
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
/// #spoiler(style: "black")[Trigger warning content.]
/// #spoiler(style: "black",
///          bg: "radial-gradient(circle, rgba(255,255,255,.25) 2px, transparent 2px) center/18px 18px, #111",
///          label: "⚠ NSFW")[#media("nsfw.png")]
/// ```
///
/// Styles: "blur" (default) | "mosaic" | "censored" | "black"
/// bg:    CSS background value for the black-box overlay (e.g. gradient or
///        pattern). Only used when style is "black". Defaults to
///        --spoiler-placeholder-bg.
#let spoiler(body, style: "blur", label: "__SPOILER_REVEAL_LABEL__", bg: "") = {
  _sp-counter.step()
  context {
    let id = "sp-" + str(_sp-counter.at(here()).first())

    let checkbox = html.elem("input", attrs: (
      type: "checkbox", id: id, class: "sp-toggle",
    ))

    let content-body = html.elem("div", attrs: (class: "sp-body"), body)
    let inner = if style == "black" {
      content-body
    } else {
      html.elem("div", attrs: (class: "sp-" + style), content-body)
    }

    let btn-class = if style == "black" { "sp-btn sp-btn-dark" } else { "sp-btn" }
    let btn-attrs = if bg != "" {
      ("for": id, class: btn-class, style: "background:" + bg)
    } else {
      ("for": id, class: btn-class)
    }
    let btn = html.elem("label", attrs: btn-attrs,
      html.elem("span", attrs: (class: "sp-btn-label"), [#label])
    )

    let wrap   = html.elem("div", attrs: (class: "sp-wrap"), inner + btn)
    let rehide = html.elem("label", attrs: ("for": id, class: "sp-rehide"), [↩ Re-hide])

    checkbox + wrap + rehide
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
#let carousel(..slides, autoplay: false, interval: 5, loop: true) = {
  _cr-counter.step()
  context {
    let id = "cr-" + str(_cr-counter.at(here()).first())
    let items = slides.pos()
    let n = items.len()

    // Build slides
    let track-children = items.map(slide =>
      html.elem("div", attrs: (class: "carousel-slide"), slide)
    ).join()
    let track = html.elem("div", attrs: (class: "carousel-track"), track-children)

    // Navigation arrows
    let prev = html.elem("button", attrs: (
      class: "carousel-prev", "aria-label": "Previous slide",
    ), [‹])
    let next = html.elem("button", attrs: (
      class: "carousel-next", "aria-label": "Next slide",
    ), [›])

    // Dot container (dots are generated by JS based on slide count)
    let dots = html.elem("div", attrs: (class: "carousel-dots"))

    let attrs = (
      class: "sakka-carousel",
      id: id,
      "data-autoplay": str(autoplay),
      "data-interval": str(interval * 1000),
      "data-loop": str(loop),
    )
    html.elem("div", attrs: attrs, track + prev + next + dots)
  }
}
