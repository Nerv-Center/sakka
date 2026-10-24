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

- `sakka-card-media`: The image, video or animation.
- `sakka-card-nameplate`: The space name shown in place of media when there is none.
- `sakka-card-nameplate-text`: The name inside the nameplate.
- `sakka-card-nameplate-tagline`: The description inside the nameplate.
- `sakka-card-chrome`: A window bar above the body.
- `sakka-card-eyebrow`: A small label above the title.
- `sakka-card-title`: The card heading.
- `sakka-card-desc`: The description or summary.
- `sakka-card-meta`: A line of details such as the date or read time.
- `sakka-card-footer`: A footer line such as the post count or space type.
- `sakka-card-body`: The card's main area: the media of a space card or section item, the text of a post card.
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

The hero / title block at the top of a page.

Class: `sakka-masthead`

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

### sidebar

A column beside the content.

Class: `sakka-sidebar`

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
| `sakka-carousel` | Modelled as an object in a later step. |
| `sakka-spoiler` | Modelled as an object in a later step. |
| `sakka-compare` | Modelled as an object in a later step. |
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
