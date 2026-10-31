# CSS standard

Version 1.

## Foundations

| Variable | Token | Kind |
| --- | --- | --- |
| `--bg` | `color.paper` | color |
| `--fg` | `color.ink` | color |
| `--accent` | `color.accent` | color |
| `--muted` | `color.muted` | color |
| `--border` | `color.rule` | color |
| `--card-bg` | `color.panel` | color |
| `--font-display` | `type.font-display` | font |
| `--font-family` | `type.font-body` | font |
| `--font-meta` | `type.font-meta` | font |
| `--display-weight` | `type.display-weight` | number |
| `--display-style` | `type.display-style` | keyword: normal, italic |
| `--display-transform` | `type.display-transform` | keyword: none, uppercase, lowercase, capitalize |
| `--display-tracking` | `type.display-tracking` | length |
| `--font-size-body` | `type.body-size` | length |
| `--leading` | `type.leading` | number |
| `--radius` | `dimension.radius` | length |
| `--max-width` | `dimension.measure` | length |
| `--ornament` | `ornament.glyph` | text |

## Objects

### page

The full-page backdrop behind all content.

Class: `sakka-page`

#### Parts

- `sakka-page-backdrop`: The artwork at the top of the page.
- `sakka-page-decoration`: A decoration layer between the page background and the content.

### content

The main content column / article frame.

Class: `sakka-content`

#### Settings

| Setting | Variable or attribute | Kind | Responsive | Stateful |
| --- | --- | --- | --- | --- |
| max-width | `--max-width` | length | yes | no |
| grid-min-width | `--grid-min-width` | length | yes | no |

### card

A post or space card in listings and grids.

Class: `sakka-card`

#### Parts

- `sakka-card-media`: The image, video or animation element itself.
- `sakka-card-nameplate`: The space name shown in place of media when there is none.
- `sakka-card-nameplate-text`: The name inside the nameplate.
- `sakka-card-nameplate-tagline`: The description inside the nameplate.
- `sakka-card-chrome`: A window bar above the body.
- `sakka-card-eyebrow`: A small label above the title.
- `sakka-card-title`: The card heading.
- `sakka-card-desc`: The description or summary.
- `sakka-card-meta`: A line of details such as the date or read time.
- `sakka-card-footer`: A footer line such as the post count or space type.
- `sakka-card-body`: The media area that holds the cover, video or animation.
- `sakka-card-corner`: A corner ornament.
- `sakka-card-divider`: An ornament line between the title and the rest.
- `sakka-card-tags`: The post's tags.
- `sakka-card-space`: The name of the space a post belongs to.

#### Variants

- `sakka-card--dominant`: Media band above the text.
- `sakka-card--glass`: Media fills the card with a dark panel of text over it.
- `sakka-card--chapter`: Square media frame with the name on a plaque.
- `sakka-card--minimal`: Text only.
- `sakka-card--goo`: Tall poster with a merged-box title.
- `sakka-card--terminal`: A terminal window.
- `sakka-card--editorial`: A magazine card.
- `sakka-card--codex`: A manuscript page with corner ornaments.
- `sakka-card--editorial-item`: An item of an editorial post section.
- `sakka-card--grid-item`: An item of a grid post section.
- `sakka-card--list-item`: An item of a list post section.
- `sakka-card--masonry-item`: An item of a masonry post section.
- `sakka-card--columns-item`: An item of a columns post section.
- `sakka-card--hero-item`: An item of a hero post section.
- `sakka-card--lead-item`: An item of a lead post section.
- `sakka-card--featured`: A featured post.

#### Settings

| Setting | Variable or attribute | Kind | Responsive | Stateful |
| --- | --- | --- | --- | --- |
| accent | `--card-accent` | color | no | no |
| face | `data-face` | keyword: cover, og, video, animation, none | no | no |
| type | `data-type` | keyword: blog, wiki, notes | no | no |

### card-list

A list or grid of cards.

Class: `sakka-card-list`

#### Variants

- `sakka-card-list--spaces`: A list of space cards on the home page.
- `sakka-card-list--posts`: A list of post cards.
- `sakka-card-list--editorial`: The editorial post section.
- `sakka-card-list--grid`: The grid post section.
- `sakka-card-list--list`: The list post section.
- `sakka-card-list--masonry`: The masonry post section.
- `sakka-card-list--columns`: The columns post section.
- `sakka-card-list--hero`: The hero post section.
- `sakka-card-list--lead`: The lead post section.

#### Settings

| Setting | Variable or attribute | Kind | Responsive | Stateful |
| --- | --- | --- | --- | --- |
| layout | `data-layout` | keyword: cards, magazine, masonry, list, broadsheet | no | no |

### masthead

The title block at the top of a page.

Class: `sakka-masthead`

#### Parts

- `sakka-masthead-dateline`: The line of text under the masthead title.

### hero

The featured posts section at the top of a space or home page.

Class: `sakka-hero`

#### Parts

- `sakka-hero-stage`: The element that holds the items.
- `sakka-hero-deco`: The decorator frame around the stage and its top bar.
- `sakka-hero-topbar`: The bar with the space name and category links.
- `sakka-hero-brand`: The space name in the top bar.
- `sakka-hero-nav`: The category links in the top bar.
- `sakka-hero-item`: One post in the hero.
- `sakka-hero-media`: The cover image area of an item.
- `sakka-hero-panel`: The coloured area beside the media on a carousel slide.
- `sakka-hero-caption`: The text card on a carousel slide.
- `sakka-hero-kicker`: The small label above an item title.
- `sakka-hero-title`: The title of an item.
- `sakka-hero-summary`: The summary of an item.
- `sakka-hero-cta`: The Read link on a carousel slide.
- `sakka-hero-meta`: The date of the lead item.
- `sakka-hero-scroll-cue`: The link that scrolls past the hero.
- `sakka-hero-mascot`: The decorator image.
- `sakka-hero-lead`: The first item of a focus hero.
- `sakka-hero-side`: The column beside the lead item.
- `sakka-hero-index`: The list of posts in the side column.
- `sakka-hero-index-item`: One post in the index list.

#### Variants

- `sakka-hero--carousel`: Items slide one at a time.
- `sakka-hero--focus`: A lead item with a list of posts beside it.

#### Settings

| Setting | Variable or attribute | Kind | Responsive | Stateful |
| --- | --- | --- | --- | --- |
| decorator | `data-decorator` | text | no | no |
| panel | `--hero-panel` | color | no | no |

### carousel

A row of slides shown one at a time, in a hero, a post or a page.

Class: `sakka-carousel`

#### Parts

- `sakka-carousel-viewport`: The clipping area around the track of a hero carousel.
- `sakka-carousel-track`: The row of slides.
- `sakka-carousel-slide`: One slide.
- `sakka-carousel-prev`: The previous slide button.
- `sakka-carousel-next`: The next slide button.
- `sakka-carousel-dots`: The row of dots.
- `sakka-carousel-dot`: The button for one slide. The current one has aria-current="true".
- `sakka-carousel-pause`: The pause and play button of a carousel that autoplays.
- `sakka-carousel-thumbnail`: A dot that shows a thumbnail of its slide.

#### Settings

| Setting | Variable or attribute | Kind | Responsive | Stateful |
| --- | --- | --- | --- | --- |
| transition | `--carousel-transition` | duration | no | no |
| max-height | `--carousel-max-height` | length | no | no |
| object-fit | `--carousel-object-fit` | keyword: cover, contain, fill | no | no |

### site-header

The site-wide navigation header.

Class: `sakka-site-header`

#### Parts

- `sakka-site-header-nav`: The navigation bar inside the header.
- `sakka-site-header-title`: The site title link.
- `sakka-site-header-logo`: The logo image inside the title.
- `sakka-site-header-links`: The list of navigation links.
- `sakka-site-header-link`: One navigation link.
- `sakka-site-header-menu-toggle`: The button that opens the links on a narrow screen.
- `sakka-site-header-theme-toggle`: The button that switches between light and dark.
- `sakka-site-header-search-trigger`: The button that opens search.

#### Variants

- `sakka-site-header--logo-right`: The logo sits after the title instead of before it.

### site-footer

The site-wide footer.

Class: `sakka-site-footer`

#### Parts

- `sakka-site-footer-links`: The footer navigation links.
- `sakka-site-footer-text`: The footer text.
- `sakka-site-footer-powered`: The Powered by Sakka line.

### post

A single post: its header, its navigation and what follows the body.

Class: `sakka-post`

#### Parts

- `sakka-post-cover`: The cover image above the header.
- `sakka-post-header`: The breadcrumb, title, meta line and tags.
- `sakka-post-breadcrumb`: The links to the space and category.
- `sakka-post-title`: The post title.
- `sakka-post-meta`: The date and reading time.
- `sakka-post-read-time`: The reading time.
- `sakka-post-tags`: The list of tags.
- `sakka-post-tag`: One tag link.
- `sakka-post-series`: The list of episodes in the post's series.
- `sakka-post-license`: The license footer.
- `sakka-post-nav`: The links to the previous and next post.
- `sakka-post-nav-prev`: The link to the previous post.
- `sakka-post-nav-next`: The link to the next post.
- `sakka-post-backlinks`: The list of posts that reference this one.

### prose

Written content: a post body, a block page's text block, or a page builder text or buttons section.

Class: `sakka-prose`

#### Parts

- `.sakka-prose blockquote`: A block quote.
- `.sakka-prose code`: Code, inline or inside a pre block.
- `.sakka-prose table`: A table.
- `.sakka-prose figure`: An image or other media with an optional caption.
- `.sakka-prose figcaption`: The caption of a figure.

#### Settings

| Setting | Variable or attribute | Kind | Responsive | Stateful |
| --- | --- | --- | --- | --- |
| measure | `--post-width` | length | yes | no |
| leading | `--leading` | number | no | no |

### toc

The table of contents beside a post.

Class: `sakka-toc`

#### Parts

- `sakka-toc-label`: The heading above the list.
- `sakka-toc-item`: One entry in the list.

### sidebar

A column beside the content.

Class: `sakka-sidebar`

### spoiler

Content hidden until the reader reveals it, in a post body.

Class: `sakka-spoiler`

#### Parts

- `sakka-spoiler-toggle`: The hidden checkbox that holds the revealed state.
- `sakka-spoiler-wrap`: The clipping box around the content and the button.
- `sakka-spoiler-body`: The hidden content.
- `sakka-spoiler-button`: The overlay that reveals the content.
- `sakka-spoiler-button-label`: The text on the overlay.
- `sakka-spoiler-rehide`: The control that hides the content again.
- `sakka-spoiler-redacted`: An inline redacted span. It has no block around it and does not carry the object class. It has aria-pressed="true" while revealed.
- `sakka-spoiler-redacted-text`: The covered text inside a redacted span.

#### Variants

- `sakka-spoiler--blur`: The content is blurred.
- `sakka-spoiler--mosaic`: The content is pixelated.
- `sakka-spoiler--censored`: The content is blurred and pixelated.
- `sakka-spoiler--redacted`: An inline span whose text is covered. It sits on the redacted part, with no object class.

#### Settings

| Setting | Variable or attribute | Kind | Responsive | Stateful |
| --- | --- | --- | --- | --- |
| blur | `--spoiler-blur` | length | no | no |
| placeholder-bg | `--spoiler-placeholder-bg` | color | no | no |
| placeholder-fg | `--spoiler-placeholder-fg` | color | no | no |

### compare

Two images or videos with a slider between them, in a post body.

Class: `sakka-compare`

#### Parts

- `sakka-compare-before`: The image or video underneath, which sets the size.
- `sakka-compare-after`: The clipped box holding the image or video on top.
- `sakka-compare-label`: A text badge over one side.
- `sakka-compare-play`: The button that plays both videos. It takes the playing state.
- `sakka-compare-handle`: The slider.
- `sakka-compare-handle-line`: The line above and below the thumb.
- `sakka-compare-handle-thumb`: The round grip of the slider.

#### Settings

| Setting | Variable or attribute | Kind | Responsive | Stateful |
| --- | --- | --- | --- | --- |
| handle-color | `--compare-handle-color` | color | no | no |
| handle-width | `--compare-handle-width` | length | no | no |

#### States

- `is-playing`

### figure

An image with a caption in a post body. Figures written as raw HTML, freshly compiled Typst #figure(...) and figures in posts not yet recompiled have no object class; select them as the figure part of prose.

Class: `sakka-figure`

#### Variants

- `sakka-figure--shadow`: A soft shadow around the figure.
- `sakka-figure--polaroid`: A white photo frame, slightly rotated.
- `sakka-figure--editorial`: A thin border with a ruled caption.
- `sakka-figure--vintage`: An aged paper frame with a sepia image.

### tabs

Tabbed panels in a page section.

Class: `sakka-tabs`

#### Parts

- `sakka-tabs-list`: The row of tabs.
- `sakka-tabs-tab`: One tab.
- `sakka-tabs-panel`: The content of one tab.

### video

A video in a page section that loads when the visitor plays it.

Class: `sakka-video`

#### Parts

- `sakka-video-open`: The play button, with the poster.
- `sakka-video-link`: The link that opens the video elsewhere.
- `sakka-video-dialog`: The overlay the video plays in, added to the page body when it opens.
- `sakka-video-close`: The button that closes the overlay.

### gallery

A grid of images in a page section.

Class: `sakka-gallery`

#### Parts

- `sakka-gallery-item`: One image with its caption.

### button-row

A row of links shown as buttons, in a page section or a page hero.

Class: `sakka-button-row`

#### Parts

- `sakka-button-row-button`: One button.

## Stylesheet order

Styles apply in this order, later entries overriding earlier ones:

1. `theme`: the base theme's own rules sit in its `theme.base` sublayer; a theme's identity skin and rules written directly in `theme` beat them at any specificity
2. `sakka-tokens`
3. `sakka-settings`
4. `sakka-reader`
5. Custom CSS outside any layer: snippets, addons and page-builder CSS

## Legacy names

These class names are deprecated. CSS may still select them, but new CSS should use the objects above. A name ending in `-*` covers every class that starts with the text before it.

| Class | Reason |
| --- | --- |
| `sakka-deco-*` | Decoration layer classes, modelled in a later step. |
| `sakka-bg-*` | Background effect classes, modelled in a later step. |
| `sakka-card-glass-default` | Card style class added by the cards script, modelled in a later step. |
| `sakka-card-glass-shimmer` | Card style class added by the cards script, modelled in a later step. |
| `sakka-card-glass-frosted` | Card style class added by the cards script, modelled in a later step. |
| `sakka-card-glass-minimal` | Card style class added by the cards script, modelled in a later step. |
| `sakka-card-rounded-default` | Card style class added by the cards script, modelled in a later step. |
| `sakka-card-rounded-prism` | Card style class added by the cards script, modelled in a later step. |
| `sakka-card-rounded-lava` | Card style class added by the cards script, modelled in a later step. |
| `sakka-card-solid-default` | Card style class added by the cards script, modelled in a later step. |
| `sakka-card-solid-mondrian` | Card style class added by the cards script, modelled in a later step. |
| `sakka-card-sketch-pappi` | Card style class added by the cards script, modelled in a later step. |
