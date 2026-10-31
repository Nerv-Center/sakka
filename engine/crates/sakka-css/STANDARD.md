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
| `carousel-dot-active` | Not part of the standard yet; the carousel script adds it to the current dot, and the carousel and hero styles select it. |
| `sp-btn-dark` | Not part of the standard yet; the overlay of a block spoiler also carries this old name, which the styles select. |
| `compare-label-before` | Not part of the standard yet; the label over the before side keeps this old name, which positions it. |
| `compare-label-after` | Not part of the standard yet; the label over the after side keeps this old name, which positions it. |
| `revealed` | Not part of the standard yet; the spoiler script adds it to a redacted span once the reader reveals it. |
| `page-button` | Not part of the standard yet; the call-to-action link above the buttons of a page section keeps its current name. |
| `post-nav-space` | Not part of the standard yet; marks a previous or next post link that leaves the current category, when the category has no post in that direction. |
| `toc-h3` | Not part of the standard yet; marks a third-level heading in the table of contents. |
| `toc-h4` | Not part of the standard yet; marks a fourth-level heading in the table of contents. |
| `active` | Not part of the standard yet; scripts add it to the current table of contents link, the chosen notes tag and the chosen reader option, and the wiki page tree marks the current page with it. |
| `backdrop-media` | Not part of the standard yet; the backgrounds script gives it to the image or video inside the page backdrop. |
| `breadcrumb` | A post breadcrumb also has sakka-post-breadcrumb; category and tag index pages have only this name. |
| `card-corner--bl` | Not part of the standard yet; places one corner ornament of a card. |
| `card-corner--br` | Not part of the standard yet; places one corner ornament of a card. |
| `card-corner--tl` | Not part of the standard yet; places one corner ornament of a card. |
| `card-corner--tr` | Not part of the standard yet; places one corner ornament of a card. |
| `card-fx-*` | Not part of the standard yet; a card style names its text effects with this prefix. |
| `carousel-fit-*` | Not part of the standard yet; sets how a carousel slide fits its image. |
| `carousel-hidden` | Not part of the standard yet; the settings preview script adds it to hide the carousel arrows or dots. |
| `category-index` | Not part of the standard yet; the wrapper of a category page. |
| `class_` | highlight.js adds it to highlighted code. |
| `code-copy` | Not part of the standard yet; the components script gives it to the copy button of a code block. |
| `current` | Not part of the standard yet; marks the current post in a series list. |
| `dir-search-input` | Not part of the standard yet; the search box of a directory page, which the directory search script finds by this name. |
| `feature-anim` | Not part of the standard yet; marks an animated card visual. |
| `figure-editorial` | Old name of sakka-figure--editorial; the figure settings preview script sets it on figures. |
| `figure-lightbox` | Not part of the standard yet; the components script gives it to the figure lightbox. |
| `figure-lightbox-close` | Not part of the standard yet; the components script gives it to the close button of the figure lightbox. |
| `figure-polaroid` | Old name of sakka-figure--polaroid; the figure settings preview script sets it on figures. |
| `figure-shadow` | Old name of sakka-figure--shadow; the figure settings preview script sets it on figures. |
| `figure-vintage` | Old name of sakka-figure--vintage; the figure settings preview script sets it on figures. |
| `filter-count` | Not part of the standard yet; the count on a notes tag chip, which the notes filter script updates. |
| `filter-empty` | Not part of the standard yet; the filter scripts give it to the message shown when nothing matches. |
| `filter-hidden` | Not part of the standard yet; the filter scripts add it to entries that do not match. |
| `footer-wrap` | Not part of the standard yet; the inner wrapper of the site footer. |
| `function_` | highlight.js adds it to highlighted code. |
| `fx-*` | Not part of the standard yet; names the animation of an animated card visual. |
| `has-backdrop` | Not part of the standard yet; the backgrounds script adds it to the body while a page backdrop shows. |
| `hero--carousel` | Sits on the element with sakka-hero-stage; sakka-hero--carousel is on the outer element with sakka-hero. |
| `hero--focus` | Sits on the element with sakka-hero-stage; sakka-hero--focus is on the outer element with sakka-hero. |
| `hero-deco--rune` | Not part of the standard yet; names the decoration of a hero. |
| `hljs` | highlight.js adds it to highlighted code. |
| `hljs-*` | highlight.js adds it to highlighted code. |
| `home` | Not part of the standard yet; the wrapper of the home page, which the backgrounds script finds by this name. |
| `home-hero` | The sample home page of the admin theme preview uses it; published pages do not. |
| `home-hero-cta` | The sample home page of the admin theme preview uses it; published pages do not. |
| `home-hero-inner` | The sample home page of the admin theme preview uses it; published pages do not. |
| `home-hero-subtitle` | The sample home page of the admin theme preview uses it; published pages do not. |
| `home-text-body` | Not part of the standard yet; the text of a home page text section. |
| `inherited__` | highlight.js adds it to highlighted code. |
| `is-open` | Not part of the standard yet; the hero script adds it to the open row of the hero index. |
| `item-media` | A section card pairs it with sakka-card-media and a hero with sakka-hero-media. |
| `item-meta` | A section card pairs it with sakka-card-meta and a hero with sakka-hero-meta. |
| `item-title` | A section card pairs it with sakka-card-title and a hero with sakka-hero-title. |
| `language_` | highlight.js adds it to highlighted code. |
| `lead-kicker` | Not part of the standard yet; the hero partial keeps this name for a piece with no standard part. |
| `lead-link` | Not part of the standard yet; the hero partial keeps this name for a piece with no standard part. |
| `m-anchor-*` | Not part of the standard yet; sets the size, layer or position of the hero mascot image. |
| `m-behind` | Not part of the standard yet; sets the size, layer or position of the hero mascot image. |
| `m-flip` | Not part of the standard yet; sets the size, layer or position of the hero mascot image. |
| `m-front` | Not part of the standard yet; sets the size, layer or position of the hero mascot image. |
| `m-lg` | Not part of the standard yet; sets the size, layer or position of the hero mascot image. |
| `m-md` | Not part of the standard yet; sets the size, layer or position of the hero mascot image. |
| `m-sm` | Not part of the standard yet; sets the size, layer or position of the hero mascot image. |
| `m-xl` | Not part of the standard yet; sets the size, layer or position of the hero mascot image. |
| `mascot-photo` | Not part of the standard yet; the hero partial keeps this name for a piece with no standard part. |
| `nav-open` | Not part of the standard yet; the menu script adds it to the header links while the menu is open. |
| `nav-type` | Not part of the standard yet; the label after a header link that says what kind of space it opens. |
| `np-marquee` | Not part of the standard yet; the hero partial keeps this name for a piece with no standard part. |
| `np-meta` | Not part of the standard yet; the hero partial keeps this name for a piece with no standard part. |
| `np-reveal` | Not part of the standard yet; the hero partial keeps this name for a piece with no standard part. |
| `np-row` | Not part of the standard yet; the hero partial keeps this name for a piece with no standard part. |
| `np-tick` | Not part of the standard yet; the hero partial keeps this name for a piece with no standard part. |
| `np-title` | Not part of the standard yet; the hero partial keeps this name for a piece with no standard part. |
| `post-body` | A post body also has sakka-prose; a wiki body has only this name. |
| `post-card-body` | Not part of the standard yet; the text column of a post card. |
| `post-cover` | A post cover also has sakka-post-cover; a wiki page cover has only this name. |
| `post-license` | A post license footer also has sakka-post-license; a wiki page license footer has only this name. |
| `read-time` | A post page read time also has sakka-post-read-time; a post card read time has only this name. |
| `section-full-bleed` | Not part of the standard yet; marks a home or space section that spans the page width. |
| `section-sticky` | Not part of the standard yet; marks a sticky home section. |
| `section-sticky-content` | Not part of the standard yet; the content of a sticky home section. |
| `section-wrap` | Not part of the standard yet; the wrapper of each home or space section. |
| `side-head` | Not part of the standard yet; the hero partial keeps this name for a piece with no standard part. |
| `site-logo--large` | Not part of the standard yet; sets the size of the site logo. |
| `site-logo--medium` | Not part of the standard yet; sets the size of the site logo. |
| `site-logo--small` | Not part of the standard yet; sets the size of the site logo. |
| `site-title--has-logo` | Not part of the standard yet; marks a header title that shows a logo. |
| `site-title--logo-right` | Not part of the standard yet; marks a header title with the logo on the right. |
| `solid` | Not part of the standard yet; marks a hero sidebar with a solid background. |
| `sortable` | Not part of the standard yet; the compiler marks sortable tables with it and the components script finds them by it. |
| `sp-blur` | Not part of the standard yet; the inner wrapper of a spoiler with this style. |
| `sp-censored` | Not part of the standard yet; the inner wrapper of a spoiler with this style. |
| `sp-mosaic` | Not part of the standard yet; the inner wrapper of a spoiler with this style. |
| `space-grid--glass` | Marks the spaces grid of a home section by its card style; sakka-card--glass is on the cards. |
| `space-grid--minimal` | Marks the spaces grid of a home section by its card style; sakka-card--minimal is on the cards. |
| `space-index` | Not part of the standard yet; the wrapper of a space page. |
| `tag` | A post page tag also has sakka-post-tag; tags on cards and wiki pages have only this name. |
| `tag-index` | Not part of the standard yet; the wrapper of a tag page. |
| `tags` | Post tags pair it with sakka-post-tags and card tags with sakka-card-tags; wiki page tags have only this name. |
| `thumb` | Not part of the standard yet; the hero partial keeps this name for a piece with no standard part. |
| `tk` | Not part of the standard yet; the hero partial keeps this name for a piece with no standard part. |
| `toc-float` | A post table of contents also has sakka-toc; a wiki page one has only this name. |
| `toc-float-label` | A post table of contents label also has sakka-toc-label; a wiki page one has only this name. |
| `wikilink` | Not part of the standard yet; the compiler marks links between wiki pages with it. |
| `backlinks` | Old name of sakka-post-backlinks, kept on the same element. |
| `broadsheet-masthead` | Old name of sakka-masthead, kept on the same element. |
| `card-body` | Old name of sakka-card-body, kept on the same element. |
| `card-chrome` | Old name of sakka-card-chrome, kept on the same element. |
| `card-corner` | Old name of sakka-card-corner, kept on the same element. |
| `card-desc` | Old name of sakka-card-desc, kept on the same element. |
| `card-divider` | Old name of sakka-card-divider, kept on the same element. |
| `card-eyebrow` | Old name of sakka-card-eyebrow, kept on the same element. |
| `card-footer` | Old name of sakka-card-footer, kept on the same element. |
| `card-media` | Old name of sakka-card-media, kept on the same element. |
| `card-meta` | Old name of sakka-card-meta, kept on the same element. |
| `card-nameplate` | Old name of sakka-card-nameplate, kept on the same element. |
| `card-nameplate-tagline` | Old name of sakka-card-nameplate-tagline, kept on the same element. |
| `card-nameplate-text` | Old name of sakka-card-nameplate-text, kept on the same element. |
| `card-title` | Old name of sakka-card-title, kept on the same element. |
| `carousel-dot` | Old name of sakka-carousel-dot, kept on the same element. |
| `carousel-dots` | Old name of sakka-carousel-dots, kept on the same element. |
| `carousel-next` | Old name of sakka-carousel-next, kept on the same element. |
| `carousel-pause` | Old name of sakka-carousel-pause, kept on the same element. |
| `carousel-prev` | Old name of sakka-carousel-prev, kept on the same element. |
| `carousel-slide` | Old name of sakka-carousel-slide, kept on the same element. |
| `carousel-thumbnail` | Old name of sakka-carousel-thumbnail, kept on the same element. |
| `carousel-track` | Old name of sakka-carousel-track, kept on the same element. |
| `carousel-viewport` | Old name of sakka-carousel-viewport, kept on the same element. |
| `cat-nav` | Old name of sakka-space-header-subnav, kept on the same element. |
| `compare-after` | Old name of sakka-compare-after, kept on the same element. |
| `compare-before` | Old name of sakka-compare-before, kept on the same element. |
| `compare-handle` | Old name of sakka-compare-handle, kept on the same element. |
| `compare-handle-line` | Old name of sakka-compare-handle-line, kept on the same element. |
| `compare-handle-thumb` | Old name of sakka-compare-handle-thumb, kept on the same element. |
| `compare-label` | Old name of sakka-compare-label, kept on the same element. |
| `compare-play` | Old name of sakka-compare-play, kept on the same element. |
| `content-wrap` | Old name of sakka-content, kept on the same element. |
| `dateline` | Old name of sakka-masthead-dateline, kept on the same element. |
| `dir-count` | Old name of sakka-directory-count, kept on the same element. |
| `dir-grid` | Old name of sakka-card-list, kept on the same element. |
| `dir-header` | Old name of sakka-directory-header, kept on the same element. |
| `dir-page` | Old name of sakka-directory, kept on the same element. |
| `dir-search` | Old name of sakka-directory-search, kept on the same element. |
| `focus-lead` | Old name of sakka-hero-lead, kept on the same element. |
| `focus-side` | Old name of sakka-hero-side, kept on the same element. |
| `footer-custom` | Old name of sakka-site-footer-text, kept on the same element. |
| `footer-powered` | Old name of sakka-site-footer-powered, kept on the same element. |
| `footer-title` | Old name of sakka-site-footer-text, kept on the same element. |
| `hero` | Old name of sakka-hero-stage, kept on the same element. |
| `hero-brand` | Old name of sakka-hero-brand, kept on the same element. |
| `hero-deco` | Old name of sakka-hero-deco, kept on the same element. |
| `hero-deco-image` | Old name of sakka-hero-mascot, kept on the same element. |
| `hero-nav` | Old name of sakka-hero-nav, kept on the same element. |
| `hero-scroll-cue` | Old name of sakka-hero-scroll-cue, kept on the same element. |
| `hero-stage` | Old name of sakka-hero, kept on the same element. |
| `hero-topbar` | Old name of sakka-hero-topbar, kept on the same element. |
| `item-body` | Old name of sakka-card-body, kept on the same element. |
| `item-cta` | Old name of sakka-hero-cta, kept on the same element. |
| `item-desc` | Old name of sakka-card-desc, kept on the same element. |
| `item-eyebrow` | Old name of sakka-card-eyebrow, kept on the same element. |
| `item-kicker` | Old name of sakka-hero-kicker, kept on the same element. |
| `item-summary` | Old name of sakka-hero-summary, kept on the same element. |
| `nav-toggle` | Old name of sakka-site-header-menu-toggle, kept on the same element. |
| `np-index` | Old name of sakka-hero-index, kept on the same element. |
| `np-item` | Old name of sakka-hero-index-item, kept on the same element. |
| `page-backdrop` | Old name of sakka-page-backdrop, kept on the same element. |
| `page-bg` | Old name of sakka-page, kept on the same element. |
| `pagination` | Old name of sakka-pagination, kept on the same element. |
| `pagination-info` | Old name of sakka-pagination-info, kept on the same element. |
| `pagination-next` | Old name of sakka-pagination-next, kept on the same element. |
| `pagination-prev` | Old name of sakka-pagination-prev, kept on the same element. |
| `post` | Old name of sakka-post, kept on the same element. |
| `post-card` | Old name of sakka-card, kept on the same element. |
| `post-card-cover` | Old name of sakka-card-body, kept on the same element. |
| `post-card-meta` | Old name of sakka-card-meta, kept on the same element. |
| `post-card-space` | Old name of sakka-card-space, kept on the same element. |
| `post-cards` | Old name of sakka-card-list--posts, kept on the same element. |
| `post-header` | Old name of sakka-post-header, kept on the same element. |
| `post-meta` | Old name of sakka-post-meta, kept on the same element. |
| `post-nav` | Old name of sakka-post-nav, kept on the same element. |
| `post-nav-next` | Old name of sakka-post-nav-next, kept on the same element. |
| `post-nav-prev` | Old name of sakka-post-nav-prev, kept on the same element. |
| `section--columns` | Old name of sakka-card-list--columns, kept on the same element. |
| `section--editorial` | Old name of sakka-card-list--editorial, kept on the same element. |
| `section--grid` | Old name of sakka-card-list--grid, kept on the same element. |
| `section--hero` | Old name of sakka-card-list--hero, kept on the same element. |
| `section--lead` | Old name of sakka-card-list--lead, kept on the same element. |
| `section--list` | Old name of sakka-card-list--list, kept on the same element. |
| `section--masonry` | Old name of sakka-card-list--masonry, kept on the same element. |
| `section-item` | Old name of sakka-card, kept on the same element. |
| `series-nav` | Old name of sakka-post-series, kept on the same element. |
| `site-footer` | Old name of sakka-site-footer, kept on the same element. |
| `site-header` | Old name of sakka-site-header, kept on the same element. |
| `site-logo` | Old name of sakka-site-header-logo, kept on the same element. |
| `site-nav` | Old name of sakka-site-header-nav, kept on the same element. |
| `site-title` | Old name of sakka-site-header-title, kept on the same element. |
| `slide-caption` | Old name of sakka-hero-caption, kept on the same element. |
| `slide-panel` | Old name of sakka-hero-panel, kept on the same element. |
| `sp-body` | Old name of sakka-spoiler-body, kept on the same element. |
| `sp-btn` | Old name of sakka-spoiler-button, kept on the same element. |
| `sp-btn-label` | Old name of sakka-spoiler-button-label, kept on the same element. |
| `sp-redacted` | Old name of sakka-spoiler-redacted, kept on the same element. |
| `sp-redacted-text` | Old name of sakka-spoiler-redacted-text, kept on the same element. |
| `sp-rehide` | Old name of sakka-spoiler-rehide, kept on the same element. |
| `sp-toggle` | Old name of sakka-spoiler-toggle, kept on the same element. |
| `sp-wrap` | Old name of sakka-spoiler-wrap, kept on the same element. |
| `space-card` | Old name of sakka-card, kept on the same element. |
| `space-card--chapter` | Old name of sakka-card--chapter, kept on the same element. |
| `space-card--codex` | Old name of sakka-card--codex, kept on the same element. |
| `space-card--dominant` | Old name of sakka-card--dominant, kept on the same element. |
| `space-card--editorial` | Old name of sakka-card--editorial, kept on the same element. |
| `space-card--glass` | Old name of sakka-card--glass, kept on the same element. |
| `space-card--goo` | Old name of sakka-card--goo, kept on the same element. |
| `space-card--minimal` | Old name of sakka-card--minimal, kept on the same element. |
| `space-card--terminal` | Old name of sakka-card--terminal, kept on the same element. |
| `space-grid` | Old name of sakka-card-list--spaces, kept on the same element. |
| `space-header` | Old name of sakka-space-header, kept on the same element. |
| `space-header-desc` | Old name of sakka-space-header-desc, kept on the same element. |
| `theme-toggle` | Old name of sakka-site-header-theme-toggle, kept on the same element. |
