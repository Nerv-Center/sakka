// sakka.typ — LSP analysis stub.
//
// This file has identical function signatures to sakka_helpers.typ but uses
// dummy bodies instead of html.elem() calls. tinymist can't resolve the
// Typst HTML module, so the real implementation causes "unknown variable: html"
// errors that prevent type-checking of all sakka functions.
//
// This stub is injected into tinymist via textDocument/didOpen and written to
// disk as sakka.typ. The real implementation (with html.elem) is injected by
// the Typst compiler at compile time.
//
// IMPORTANT: Keep function signatures in sync with sakka_helpers.typ.

/// Embed a YouTube video via iframe.
///
/// ```typst
/// #youtube("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
/// #youtube("dQw4w9WgXcQ")                         // just the ID
/// #youtube("dQw4w9WgXcQ", width: "100%", height: "400")
/// ```
#let youtube(url-or-id, width: "560", height: "315") = {
  [YouTube: #url-or-id]
}

/// Display a media file (image or video) from the site's media directory.
///
/// ```typst
/// #media("photo.jpg")
/// #media("hero.png", width: 60%, fit: "contain")
/// #media("clip.mp4", width: 100%)
/// ```
///
/// - src: Filename relative to the post's media directory.
/// - alt: Alt text for accessibility.
/// - caption: Optional caption displayed below the media.
/// - width: CSS width value (default: 100%).
/// - height: CSS height value (default: auto).
/// - fit: CSS object-fit: "cover" (default) | "contain" | "fill" | "stretch" | "pixelated".
/// - scaling: Image rendering hint: none (default) | "pixelated".
/// - align: Horizontal alignment: left (default) | center | right.
#let media(src, alt: "", decorative: false, caption: none, width: 100%, height: auto, fit: "cover", scaling: none, align: left) = {
  [Media: #src]
}

/// Display an external image by URL (hotlinked, not uploaded).
///
/// ```typst
/// #web-img("https://example.com/photo.jpg", alt: "Example")
/// ```
#let web-img(url, alt: "", caption: none, width: "80%") = {
  [Image: #url]
}

/// Collapsible accordion section.
///
/// ```typst
/// #accordion("Click to expand")[Hidden content here.]
/// #accordion("Open by default", open: true)[Visible content.]
/// ```
#let accordion(title, open: false, body) = {
  [#title: #body]
}

/// Link to another post by slug (wiki-style internal link).
///
/// ```typst
/// #wikilink("my-post")
/// #wikilink("my-post", display: "Custom label")
/// ```
#let wikilink(slug, display: none) = {
  [#if display != none { display } else { slug }]
}

/// Sortable HTML table with optional header and footer rows.
///
/// ```typst
/// #sort-table(
///   headers: ([Name], [Score]),
///   ([Alice], [95]),
///   ([Bob], [87]),
/// )
/// ```
#let sort-table(headers: (), footer: none, rows) = {
  [Table]
}

/// Hide content behind a spoiler overlay. Click to reveal, re-hideable.
///
/// ```typst
/// #spoiler[Snape kills Dumbledore.]
/// #spoiler(style: "mosaic")[#media("reveal.png")]
/// #spoiler(style: "censored")[#media("sensitive.png")]
/// #spoiler(style: "block")[Trigger warning content.]
/// #spoiler(style: "block",
///          bg: "radial-gradient(circle, rgba(255,255,255,.25) 2px, transparent 2px) center/18px 18px, #111",
///          label: "NSFW")[#media("nsfw.png")]
/// #spoiler(style: "redacted")[Inline censored text.]
/// ```
///
/// Styles: "blur" (default) | "mosaic" | "censored" | "block" | "redacted"
/// bg:    CSS background value for the block overlay (e.g. gradient or
///        pattern). Only used when style is "block". Defaults to
///        --spoiler-placeholder-bg.
#let spoiler(body, style: "blur", label: none, bg: "") = {
  [Spoiler: #body]
}

/// Image carousel with optional autoplay.
///
/// ```typst
/// #carousel(
///   media("a.jpg"),
///   media("b.jpg"),
///   media("c.jpg"),
/// )
/// #carousel(media("a.jpg"), media("b.jpg"), autoplay: true, interval: 3)
/// ```
#let carousel(..slides, autoplay: false, interval: 5, loop: true, fit: "cover") = {
  [Carousel]
}

/// Before/after image comparison slider.
///
/// ```typst
/// #compare("before.jpg", "after.jpg")
/// #compare("old.png", "new.png", position: 30, label-before: "Old", label-after: "New")
/// ```
#let compare(before, after, position: 50, label-before: none, label-after: none, alt-before: "", alt-after: "") = {
  [Compare: #before vs #after]
}
