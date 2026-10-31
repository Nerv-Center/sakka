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

### space-header

The name and description of a space, above its sections.

Class: `sakka-space-header`

#### Parts

- `sakka-space-header-title`: The space name, a first-level heading.
- `sakka-space-header-desc`: The space description.
- `sakka-space-header-subnav`: Links to the categories of the space. It follows the header and also appears when a masthead or hero replaces the header.

### pagination

Links between the pages of a post list.

Class: `sakka-pagination`

#### Parts

- `sakka-pagination-prev`: The link to the previous page.
- `sakka-pagination-info`: The current page number and the number of pages.
- `sakka-pagination-next`: The link to the next page.

### directory

A page that lists every blog, wiki or notes space of the site.

Class: `sakka-directory`

#### Parts

- `sakka-directory-header`: The row with the heading, the count and the search box.
- `sakka-directory-count`: The number of spaces shown.
- `sakka-directory-search`: The box that filters the spaces by name and description.

## Stylesheet order

Styles apply in this order, later entries overriding earlier ones:

1. `theme`: the base theme's own rules sit in its `theme.base` sublayer; a theme's identity skin and rules written directly in `theme` beat them at any specificity
2. `sakka-tokens`
3. `sakka-settings`
4. `sakka-reader`
5. Custom CSS outside any layer: snippets, addons and page-builder CSS

## Legacy names

These class names are outside the objects above. CSS may still select them; where an object covers the same element, new CSS should use the object. A name ending in `-*` covers every class that starts with the text before it.

| Class | Reason |
| --- | --- |
| `sakka-deco-*` | Not part of the standard yet; decoration layers keep their current names. |
| `sakka-bg-*` | Not part of the standard yet; background effects keep their current names. |
| `sakka-card-glass-default` | Not part of the standard yet; card styles added by the cards script keep their current names. |
| `sakka-card-glass-shimmer` | Not part of the standard yet; card styles added by the cards script keep their current names. |
| `sakka-card-glass-frosted` | Not part of the standard yet; card styles added by the cards script keep their current names. |
| `sakka-card-glass-minimal` | Not part of the standard yet; card styles added by the cards script keep their current names. |
| `sakka-card-rounded-default` | Not part of the standard yet; card styles added by the cards script keep their current names. |
| `sakka-card-rounded-prism` | Not part of the standard yet; card styles added by the cards script keep their current names. |
| `sakka-card-rounded-lava` | Not part of the standard yet; card styles added by the cards script keep their current names. |
| `sakka-card-solid-default` | Not part of the standard yet; card styles added by the cards script keep their current names. |
| `sakka-card-solid-mondrian` | Not part of the standard yet; card styles added by the cards script keep their current names. |
| `sakka-card-sketch-pappi` | Not part of the standard yet; card styles added by the cards script keep their current names. |
| `wiki-*` | Not part of the standard yet; wiki pages keep their current names. |
| `subtree` | Not part of the standard yet; wiki page trees keep their current names. |
| `sep` | Not part of the standard yet; wiki breadcrumbs keep their current names. |
| `cat-icon` | Not part of the standard yet; wiki category icons keep their current names. |
| `cat-icon-*` | Not part of the standard yet; wiki category icons keep their current names. |
| `note-*` | Not part of the standard yet; notes pages keep their current names. |
| `notes-*` | Not part of the standard yet; notes pages keep their current names. |
| `contacts` | Not part of the standard yet; the contacts page keeps its current names. |
| `contacts-*` | Not part of the standard yet; the contacts page keeps its current names. |
| `contact-icon` | Not part of the standard yet; contact icons keep their current names. |
| `contact-icon-*` | Not part of the standard yet; contact icons keep their current names. |
| `error-*` | Not part of the standard yet; the error page keeps its current names. |
| `search-*` | Not part of the standard yet; the search overlay and its trigger keep these names. |
| `text-fg` | Utility class that authored content can use; it keeps its current name. |
| `text-muted` | Utility class that authored content can use; it keeps its current name. |
| `text-accent` | Utility class that authored content can use; it keeps its current name. |
| `bg-card` | Utility class that authored content can use; it keeps its current name. |
| `bg-code` | Utility class that authored content can use; it keeps its current name. |
| `text-xs` | Utility class that authored content can use; it keeps its current name. |
| `text-sm` | Utility class that authored content can use; it keeps its current name. |
| `text-base` | Utility class that authored content can use; it keeps its current name. |
| `text-lg` | Utility class that authored content can use; it keeps its current name. |
| `text-xl` | Utility class that authored content can use; it keeps its current name. |
| `text-2xl` | Utility class that authored content can use; it keeps its current name. |
| `font-bold` | Utility class that authored content can use; it keeps its current name. |
| `font-semi` | Utility class that authored content can use; it keeps its current name. |
| `text-center` | Utility class that authored content can use; it keeps its current name. |
| `uppercase` | Utility class that authored content can use; it keeps its current name. |
| `truncate` | Utility class that authored content can use; it keeps its current name. |
| `no-underline` | Utility class that authored content can use; it keeps its current name. |
| `leading-tight` | Utility class that authored content can use; it keeps its current name. |
| `leading-relaxed` | Utility class that authored content can use; it keeps its current name. |
| `flex` | Utility class that authored content can use; it keeps its current name. |
| `flex-col` | Utility class that authored content can use; it keeps its current name. |
| `flex-wrap` | Utility class that authored content can use; it keeps its current name. |
| `flex-1` | Utility class that authored content can use; it keeps its current name. |
| `inline-flex` | Utility class that authored content can use; it keeps its current name. |
| `grid` | Utility class that authored content can use; it keeps its current name. |
| `hidden` | Utility class that authored content can use; it keeps its current name. |
| `items-center` | Utility class that authored content can use; it keeps its current name. |
| `items-baseline` | Utility class that authored content can use; it keeps its current name. |
| `items-start` | Utility class that authored content can use; it keeps its current name. |
| `justify-center` | Utility class that authored content can use; it keeps its current name. |
| `justify-between` | Utility class that authored content can use; it keeps its current name. |
| `gap-xs` | Utility class that authored content can use; it keeps its current name. |
| `gap-sm` | Utility class that authored content can use; it keeps its current name. |
| `gap-md` | Utility class that authored content can use; it keeps its current name. |
| `gap-lg` | Utility class that authored content can use; it keeps its current name. |
| `gap-xl` | Utility class that authored content can use; it keeps its current name. |
| `gap-2xl` | Utility class that authored content can use; it keeps its current name. |
| `m-0` | Utility class that authored content can use; it keeps its current name. |
| `mt-sm` | Utility class that authored content can use; it keeps its current name. |
| `mt-md` | Utility class that authored content can use; it keeps its current name. |
| `mt-lg` | Utility class that authored content can use; it keeps its current name. |
| `mt-xl` | Utility class that authored content can use; it keeps its current name. |
| `mt-2xl` | Utility class that authored content can use; it keeps its current name. |
| `mb-sm` | Utility class that authored content can use; it keeps its current name. |
| `mb-md` | Utility class that authored content can use; it keeps its current name. |
| `mb-lg` | Utility class that authored content can use; it keeps its current name. |
| `mb-xl` | Utility class that authored content can use; it keeps its current name. |
| `mb-2xl` | Utility class that authored content can use; it keeps its current name. |
| `p-sm` | Utility class that authored content can use; it keeps its current name. |
| `p-md` | Utility class that authored content can use; it keeps its current name. |
| `p-lg` | Utility class that authored content can use; it keeps its current name. |
| `p-xl` | Utility class that authored content can use; it keeps its current name. |
| `px-sm` | Utility class that authored content can use; it keeps its current name. |
| `px-md` | Utility class that authored content can use; it keeps its current name. |
| `px-lg` | Utility class that authored content can use; it keeps its current name. |
| `py-sm` | Utility class that authored content can use; it keeps its current name. |
| `py-md` | Utility class that authored content can use; it keeps its current name. |
| `py-lg` | Utility class that authored content can use; it keeps its current name. |
| `border` | Utility class that authored content can use; it keeps its current name. |
| `border-t` | Utility class that authored content can use; it keeps its current name. |
| `border-b` | Utility class that authored content can use; it keeps its current name. |
| `rounded` | Utility class that authored content can use; it keeps its current name. |
| `rounded-sm` | Utility class that authored content can use; it keeps its current name. |
| `rounded-lg` | Utility class that authored content can use; it keeps its current name. |
| `rounded-full` | Utility class that authored content can use; it keeps its current name. |
| `shadow` | Utility class that authored content can use; it keeps its current name. |
| `shadow-lg` | Utility class that authored content can use; it keeps its current name. |
| `overflow-hidden` | Utility class that authored content can use; it keeps its current name. |
| `sr-only` | Utility class that authored content can use; it keeps its current name. |
| `w-full` | Utility class that authored content can use; it keeps its current name. |
| `max-w-content` | Utility class that authored content can use; it keeps its current name. |
| `hero-stage` | Old name of sakka-hero, kept on the same element. |
| `hero` | Old name of sakka-hero-stage, kept on the same element. |
| `carousel-dot-active` | Not part of the standard yet; the carousel script adds it to the current dot, and the carousel and hero styles select it. |
| `sp-btn-dark` | Not part of the standard yet; the overlay of a block spoiler also carries this old name, which the styles select. |
| `compare-label-before` | Not part of the standard yet; the label over the before side keeps this old name, which positions it. |
| `compare-label-after` | Not part of the standard yet; the label over the after side keeps this old name, which positions it. |
| `revealed` | Not part of the standard yet; the spoiler script adds it to a redacted span once the reader reveals it. |
| `page-button` | Not part of the standard yet; the call-to-action link above the buttons of a page section keeps its current name. |
| `post-nav-space` | Not part of the standard yet; marks a previous or next post link that leaves the current category, when the category has no post in that direction. |
| `toc-h3` | Not part of the standard yet; marks a third-level heading in the table of contents. |
| `toc-h4` | Not part of the standard yet; marks a fourth-level heading in the table of contents. |
