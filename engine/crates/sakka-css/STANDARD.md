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

None.

#### Variants

None.

#### Settings

None.

#### States

None.

### content

The main content column / article frame.

Class: `sakka-content`

#### Parts

None.

#### Variants

None.

#### Settings

None.

#### States

None.

### card

A post or space card in listings and grids.

Class: `sakka-card`

#### Parts

None.

#### Variants

None.

#### Settings

None.

#### States

None.

### masthead

The hero / title block at the top of a page.

Class: `sakka-masthead`

#### Parts

None.

#### Variants

None.

#### Settings

None.

#### States

None.

### site-header

The site-wide navigation header.

Class: `sakka-site-header`

#### Parts

None.

#### Variants

None.

#### Settings

None.

#### States

None.

### site-footer

The site-wide footer.

Class: `sakka-site-footer`

#### Parts

None.

#### Variants

None.

#### Settings

None.

#### States

None.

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
