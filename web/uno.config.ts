import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { defineConfig, presetWind, presetIcons, presetAttributify } from 'unocss'
import { ICON_COLLECTIONS, iconPackage } from './build/icon-collections'
import { LIST_ICONS } from './src/components/tag-lists/list-icons'

type IconSet = typeof import('@iconify-json/carbon').icons

const requireFromWeb = createRequire(import.meta.url)
// The icon sets the licence notices list too; each loads when UnoCSS first needs it.
const iconSets = Object.fromEntries(ICON_COLLECTIONS.map(name => [name, () => requireFromWeb(`${iconPackage(name)}/icons.json`) as IconSet]))

// ComponentsPage.vue applies each component's icon from /api/components
// through a dynamic :class, so no scanned source contains those names. Read
// them from the engine's registry, so a component added there gets its icon
// rule without an edit here.
const webRoot = dirname(fileURLToPath(import.meta.url)).replaceAll('\\', '/')
const componentRegistry = resolve(webRoot, '../engine/src/api/components.rs')
const componentRegistryIcons = Array.from(
  readFileSync(componentRegistry, 'utf8').matchAll(/\bicon:\s*"(i-[^"]+)"/g),
  (match) => match[1]!,
)

export default defineConfig({
  content: {
    pipeline: {
      include: [
        // UnoCSS default pipeline (templates only) — must be restated when
        // extending the include list.
        /\.(vue|svelte|[jt]sx|mdx?|astro|elm|php|phtml|html)($|\?)/,
        // Icon/utility classes also live in .ts data registries (atoms.ts,
        // kanri/shell-nav-map.ts, component-editors/*, settings sections,
        // mediaTypes, typstInsertions, ...), rendered via dynamic :class.
        // The default pipeline never scans .ts: in dev the sidebar renders
        // before any .vue that happens to share the class is loaded, and in
        // prod .ts literals are never extracted at all. Scanning src/**/*.ts
        // makes any in-repo registry Just Work; the safelist below remains
        // only for classes that arrive at runtime (API-sourced registries,
        // computed/concatenated :class values).
        'src/**/*.ts',
        // Relative patterns resolve against the Vite root. The same sources
        // from this file's directory, for builds rooted elsewhere (the e2e
        // fixture builds).
        `${webRoot}/src/**/*.ts`,
      ],
      exclude: [
        /[\\/]node_modules[\\/]/,
        'src/**/*.test.ts',
        `${webRoot}/src/**/*.test.ts`,
      ],
    },
  },
  // A class two groups both need is listed in both; the Set keeps one.
  safelist: [...new Set([
    // List icons: a list stores the bare name, so the classes come from data.
    ...LIST_ICONS.map(icon => `i-carbon-${icon}`),
    'i-carbon-color-palette',
    'i-sakka-img-align-left',
    'i-sakka-img-align-center',
    'i-sakka-img-align-right',
    'i-sakka-block-grab',
    'i-sakka-meta-collapse',
    'i-sakka-meta-expand',
    'i-carbon-text-font',
    'i-carbon-grid',
    'i-carbon-image',
    'i-carbon-star',
    'i-carbon-template',
    'i-carbon-accessibility',
    'i-carbon-search',
    'i-carbon-close',
    'i-sakka-body',
    'i-sakka-figure',
    'i-carbon-open-panel-top',
    'i-carbon-open-panel-bottom',
    'i-carbon-fit-to-width',
    // Block registry icons (applied via dynamic :class)
    'i-carbon-folder',
    'i-carbon-text-short-paragraph',
    'i-carbon-tag',
    'i-carbon-send',
    // Component registry icons (applied via dynamic :class from API)
    ...componentRegistryIcons,
    // Built-in snippet icons (rendered dynamically from /api/snippets)
    'i-carbon-table',
    'i-carbon-list',
    'i-carbon-code',
    'i-carbon-carousel-horizontal',
    // TypstToolbar icons (rendered dynamically from typstInsertions.ts)
    'i-carbon-text-bold',
    'i-carbon-text-italic',
    'i-carbon-text-strikethrough',
    'i-carbon-link',
    'i-sakka-heading-1',
    'i-sakka-heading-2',
    'i-sakka-heading-3',
    'i-carbon-list-numbered',
    'i-carbon-quotes',
    'i-carbon-subtract',
    'i-carbon-play',
    'i-carbon-chevron-down',
    'i-carbon-chevron-right',
    'i-carbon-chat',
    'i-carbon-function',
    // Component editor group icons (applied via dynamic :class)
    'i-sakka-blur-lines',
    'i-carbon-stop-filled',
    'i-carbon-opacity',
    'i-carbon-fit-to-screen',
    'i-carbon-touch-interaction',
    'i-carbon-movement',
    // Card editor panel-rail icons (applied via dynamic :class in UiEditor)
    'i-carbon-list-boxes',
    'i-carbon-magic-wand-filled',
    // Media type icons (applied via dynamic :class from mediaTypes.ts)
    'i-carbon-video',
    'i-carbon-music',
    'i-carbon-document-pdf',
    'i-carbon-zip',
    'i-carbon-document',
    // Left-rail theme cycle icons (applied via computed :class)
    'i-carbon-contrast',
    'i-carbon-sun',
    'i-carbon-asleep',
    // Settings tab icons (applied via dynamic :class from sections.ts)
    'i-carbon-settings',
    'i-carbon-settings-adjust',
    'i-carbon-recently-viewed',
    'i-carbon-send-alt',
    'i-carbon-bot',
    'i-carbon-api',
    // Bundle switcher destination icons (rendered via computed :class in
    // BundleSwitcher.vue based on the OTHER bundle).
    'i-carbon-pen',
    'i-carbon-arrow-right',
    // Contact page icon previews (Simple Icons, applied via dynamic :class)
    'i-simple-icons-github', 'i-simple-icons-gitlab', 'i-simple-icons-codeberg',
    'i-simple-icons-bitbucket', 'i-simple-icons-x', 'i-simple-icons-mastodon',
    'i-simple-icons-bluesky', 'i-simple-icons-threads', 'i-simple-icons-discord',
    'i-simple-icons-matrix', 'i-simple-icons-telegram', 'i-simple-icons-signal',
    'i-simple-icons-youtube', 'i-simple-icons-twitch', 'i-simple-icons-tiktok',
    'i-simple-icons-linkedin', 'i-simple-icons-reddit', 'i-simple-icons-ycombinator',
    'i-simple-icons-instagram', 'i-simple-icons-facebook', 'i-simple-icons-pinterest',
    'i-simple-icons-wordpress', 'i-simple-icons-medium', 'i-simple-icons-substack',
    'i-simple-icons-patreon', 'i-simple-icons-kofi', 'i-simple-icons-buymeacoffee',
    'i-simple-icons-steam', 'i-simple-icons-itchdotio',
    'i-simple-icons-keybase', 'i-simple-icons-gnuprivacyguard',
    // Admin theme utilities (some are used via dynamic :class bindings)
    'bg-admin-bg',
    'bg-admin-surface',
    'bg-admin-accent',
    'bg-admin-accent-soft',
    'text-admin-fg',
    'text-admin-muted',
    'text-admin-accent',
    'text-admin-accent-fg',
    'border-admin-border',
  ])],
  presets: [
    presetWind(),
    presetAttributify(),
    presetIcons({
      scale: 1.2,
      // An icon draws as a mask over its element's box, and an inline element
      // such as <span> ignores width and height. inline-block gives every icon
      // its size; middle centres it on a line of text. An icon that should sit
      // on its own line takes the `block` utility.
      extraProperties: { display: 'inline-block', 'vertical-align': 'middle' },
      collections: {
        ...iconSets,
        // Diagonal parallel lines — used for the Blur spoiler mode icon.
        // Fill-based rects (not strokes) so UnoCSS mask-image rendering works.
        // Wrapped in a function so UnoCSS recognises it as an IconifyJSON resolver.
        sakka: () => ({
          prefix: 'sakka',
          icons: {
            // Figure component icon — framed image (mountain+sun) with caption lines (16x16)
            'figure': {
              body: [
                // Outer frame
                '<rect x="1" y="1" width="14" height="14" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.2"/>',
                // Sun
                '<circle cx="11" cy="4.5" r="1.2" fill="currentColor"/>',
                // Mountains
                '<path d="M3 9l2.5-3.5L8 9z" fill="currentColor" opacity="0.7"/>',
                '<path d="M6 9l3-4.5L13 9z" fill="currentColor"/>',
                // Divider
                '<rect x="3" y="10.2" width="10" height="0.8" rx="0.4" fill="currentColor" opacity="0.3"/>',
                // Caption lines
                '<rect x="3" y="11.8" width="8" height="0.9" rx="0.45" fill="currentColor" opacity="0.5"/>',
                '<rect x="3" y="13.3" width="5.5" height="0.9" rx="0.45" fill="currentColor" opacity="0.5"/>',
              ].join(''),
              width: 16,
              height: 16,
            },
            // Body/content panel icon — card with image block + text lines (16x16 viewBox)
            'body': {
              body: '<path fill="currentColor" d="M2 4.5A2.5 2.5 0 0 1 4.5 2h7A2.5 2.5 0 0 1 14 4.5v7a2.5 2.5 0 0 1-2.5 2.5h-7A2.5 2.5 0 0 1 2 11.5zM4.5 3A1.5 1.5 0 0 0 3 4.5v7A1.5 1.5 0 0 0 4.5 13h7a1.5 1.5 0 0 0 1.5-1.5v-7A1.5 1.5 0 0 0 11.5 3zM4 11.5a.5.5 0 0 1 .5-.5h3a.5.5 0 0 1 0 1h-3a.5.5 0 0 1-.5-.5M4.5 9a.5.5 0 0 0 0 1h3a.5.5 0 0 0 0-1zM4 5a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1zm7 0H5v2h6zm-1 4a1 1 0 0 0-1 1v1a1 1 0 0 0 1 1h1a1 1 0 0 0 1-1v-1a1 1 0 0 0-1-1zm0 1h1v1h-1z"/>',
              width: 16,
              height: 16,
            },
            // Sparkle effects icon — 4-point stars + image frame (24x24 viewBox)
            'effects': {
              body: '<g fill="none"><path stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5" d="M13.177 3.5H16.5a4 4 0 0 1 4 4v9c0 .402-.06.79-.17 1.157M3.5 13.875v2.695m16.83 1.087l-.088-.104l-2.466-2.976a2 2 0 0 0-3.073-.008l-1.312 1.566l-.214.261m7.153 1.26a4 4 0 0 1-3.713 2.842m0 0l-.117.002h-9a4 4 0 0 1-4-3.93m13.117 3.928l-.093-.106l-3.347-3.996m-9.676.175l.177-.201l3.206-3.827a2 2 0 0 1 3.066 0l3.227 3.853"/><circle cx="15.091" cy="8.909" r="1.5" fill="currentColor"/><path fill="currentColor" d="M8.6 1.418a.64.64 0 0 0-1.2 0l-.167.45a4 4 0 0 1-2.366 2.365l-.449.166a.64.64 0 0 0 0 1.202l.45.166a4 4 0 0 1 2.365 2.366l.166.449a.64.64 0 0 0 1.202 0l.166-.45a4 4 0 0 1 2.366-2.365l.449-.166a.64.64 0 0 0 0-1.202l-.45-.166a4 4 0 0 1-2.365-2.366zM3.876 7.261a.4.4 0 0 0-.752 0l-.103.281a2.5 2.5 0 0 1-1.479 1.479l-.28.103a.4.4 0 0 0 0 .752l.28.103a2.5 2.5 0 0 1 1.479 1.479l.103.28a.4.4 0 0 0 .752 0l.103-.28a2.5 2.5 0 0 1 1.479-1.479l.28-.103a.4.4 0 0 0 0-.752l-.28-.103a2.5 2.5 0 0 1-1.479-1.479z"/></g>',
              width: 24,
              height: 24,
            },
            'blur-lines': {
              body: [
                '<rect x="-5.66" y="-1.25" width="11.31" height="2.5" rx="1.25" fill="currentColor" transform="translate(4,4) rotate(-45)"/>',
                '<rect x="-11.31" y="-1.25" width="22.63" height="2.5" rx="1.25" fill="currentColor" transform="translate(8,8) rotate(-45)"/>',
                '<rect x="-16.97" y="-1.25" width="33.94" height="2.5" rx="1.25" fill="currentColor" transform="translate(12,12) rotate(-45)"/>',
                '<rect x="-22.63" y="-1.25" width="45.25" height="2.5" rx="1.25" fill="currentColor" transform="translate(16,16) rotate(-45)"/>',
                '<rect x="-16.97" y="-1.25" width="33.94" height="2.5" rx="1.25" fill="currentColor" transform="translate(20,20) rotate(-45)"/>',
                '<rect x="-11.31" y="-1.25" width="22.63" height="2.5" rx="1.25" fill="currentColor" transform="translate(24,24) rotate(-45)"/>',
                '<rect x="-5.66" y="-1.25" width="11.31" height="2.5" rx="1.25" fill="currentColor" transform="translate(28,28) rotate(-45)"/>',
              ].join(''),
            },
            // Image alignment icons (Ant Design style — image block + text lines)
            'img-align-left': {
              body: [
                // Image block (left)
                '<rect x="2" y="4" width="12" height="10" rx="1.5" fill="currentColor"/>',
                // Text lines (right of image)
                '<rect x="16" y="5" width="14" height="2" rx="1" fill="currentColor" opacity="0.5"/>',
                '<rect x="16" y="9" width="10" height="2" rx="1" fill="currentColor" opacity="0.5"/>',
                // Full-width lines below
                '<rect x="2" y="17" width="28" height="2" rx="1" fill="currentColor" opacity="0.5"/>',
                '<rect x="2" y="22" width="22" height="2" rx="1" fill="currentColor" opacity="0.5"/>',
                '<rect x="2" y="27" width="28" height="2" rx="1" fill="currentColor" opacity="0.5"/>',
              ].join(''),
            },
            'img-align-center': {
              body: [
                // Text line above
                '<rect x="2" y="2" width="28" height="2" rx="1" fill="currentColor" opacity="0.5"/>',
                // Image block (centered)
                '<rect x="7" y="7" width="18" height="10" rx="1.5" fill="currentColor"/>',
                // Text lines below
                '<rect x="2" y="20" width="28" height="2" rx="1" fill="currentColor" opacity="0.5"/>',
                '<rect x="5" y="25" width="22" height="2" rx="1" fill="currentColor" opacity="0.5"/>',
              ].join(''),
            },
            'img-align-right': {
              body: [
                // Text lines (left of image)
                '<rect x="2" y="5" width="14" height="2" rx="1" fill="currentColor" opacity="0.5"/>',
                '<rect x="6" y="9" width="10" height="2" rx="1" fill="currentColor" opacity="0.5"/>',
                // Image block (right)
                '<rect x="18" y="4" width="12" height="10" rx="1.5" fill="currentColor"/>',
                // Full-width lines below
                '<rect x="2" y="17" width="28" height="2" rx="1" fill="currentColor" opacity="0.5"/>',
                '<rect x="2" y="22" width="22" height="2" rx="1" fill="currentColor" opacity="0.5"/>',
                '<rect x="2" y="27" width="28" height="2" rx="1" fill="currentColor" opacity="0.5"/>',
              ].join(''),
            },
            // Block mode: hand grabbing a dashed image block.
            // Hand + dashed rect (stroke-to-path via Inkscape).
            // Scaled to 32x32 viewBox (paths * 1.333 from 24x24 original).
            'block-grab': {
              body: [
                // Hand (fill paths, scaled from 24→32)
                '<g transform="scale(1.333)" fill="currentColor">',
                '<path d="m15.889 7c-1.079 0-1.949.876-1.992 1.945-.194-.063-.337-.229-.551-.229-1.105 0-2.023.909-2.023 2.016v2.387l-.617.197c-1.241.394-2.117 1.517-2.193 2.816l-.012.201c-.21 3.606 2.677 6.665 6.289 6.666h2.311c3.25 0 5.9-2.651 5.9-5.9v-4.65c0-1.107-.916-2.016-2.021-2.016-.212 0-.354.165-.547.227-.032-.573-.268-1.095-.645-1.422-.39-.339-.876-.494-1.354-.494-.195 0-.362.148-.553.201-.044-1.069-.914-1.945-1.992-1.945zm0 1.5c.298 0 .521.224.521.516v4.209a.75.75 0 001.5 0v-2.471c.006-.227.07-.311.154-.385.085-.073.222-.125.37-.125.147 0 .284.052.369.125.084.073.145.159.152.381v2.475a.75.75 0 001.5 0v-.775c0-.293.225-.516.523-.516.299 0 .522.224.522.516v4.65c0 2.439-1.962 4.4-4.4 4.4h-2.311c-2.771 0-4.952-2.312-4.791-5.078l.012-.199a.75.75 0 000-.002c.04-.684.495-1.267 1.148-1.475l.164-.053v2.84a.75.75 0 001.5 0v-6.801c0-.291.225-.516.524-.516.298 0 .521.224.521.516v2.492a.75.75 0 001.5 0v-4.209c0-.29.224-.516.522-.516z"/>',
                // Dashed rectangle
                '<path d="m6.75 3c-2.062 0-3.75 1.688-3.75 3.75v8.5c0 2.062 1.688 3.75 3.75 3.75a.75.75 0 000-1.5c-1.252 0-2.25-.998-2.25-2.25v-8.5c0-1.252.998-2.25 2.25-2.25h8.5c1.103 0 2.035.787 2.219 1.875a.75.75 0 001.48-.25c-.304-1.8-1.874-3.126-3.699-3.125z"/>',
                '</g>',
              ].join(''),
            },
            // Metadata collapse: 3 varied-length lines + down chevron (fill-based)
            'meta-collapse': {
              body: [
                // Line 1 — long (title)
                '<rect x="3" y="7" width="16" height="3" rx="1.5" fill="currentColor"/>',
                // Line 2 — medium (description)
                '<rect x="3" y="14.5" width="12" height="3" rx="1.5" fill="currentColor"/>',
                // Line 3 — short (tags)
                '<rect x="3" y="22" width="8" height="3" rx="1.5" fill="currentColor"/>',
                // Down chevron (fill triangle pointing down)
                '<path d="M22 13h10l-5 6z" fill="currentColor"/>',
              ].join(''),
            },
            // Storage/server rack icon (48x48 viewBox)
            'storage': {
              width: 48,
              height: 48,
              body: [
                '<path stroke="currentColor" stroke-linejoin="round" stroke-width="4" d="M44 29H4v13h40z" fill="none"/>',
                '<path fill="currentColor" d="M35.5 38a2.5 2.5 0 1 0 0-5a2.5 2.5 0 0 0 0 5"/>',
                '<path stroke="currentColor" stroke-linejoin="round" stroke-width="4" d="M4 29L9.038 4.999H39.02l4.98 24" fill="none"/>',
                '<path stroke="currentColor" stroke-linecap="round" stroke-width="4" d="M10 35.5h17" fill="none"/>',
              ].join(''),
            },
            // Heading icons — Lucide-style line work, distinct H1/H2/H3.
            // 24x24 viewBox so width/height below override the default 32x32.
            // Shared "H" glyph (M4 12h8m-8 6V6m8 12V6) + per-level digit shape.
            'heading-1': {
              width: 24,
              height: 24,
              body: '<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 12h8m-8 6V6m8 12V6m5 6l3-2v8"/>',
            },
            'heading-2': {
              width: 24,
              height: 24,
              body: '<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 12h8m-8 6V6m8 12V6m9 12h-4c0-4 4-3 4-6c0-1.5-2-2.5-4-1"/>',
            },
            'heading-3': {
              width: 24,
              height: 24,
              body: '<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 12h8m-8 6V6m8 12V6m5.5 4.5c1.7-1 3.5 0 3.5 1.5a2 2 0 0 1-2 2m-2 3.5c2 1.5 4 .3 4-1.5a2 2 0 0 0-2-2"/>',
            },
            // Metadata expand: 3 varied-length lines + left chevron (fill-based)
            'meta-expand': {
              body: [
                // Line 1 — long (title)
                '<rect x="3" y="7" width="16" height="3" rx="1.5" fill="currentColor"/>',
                // Line 2 — medium (description)
                '<rect x="3" y="14.5" width="12" height="3" rx="1.5" fill="currentColor"/>',
                // Line 3 — short (tags)
                '<rect x="3" y="22" width="8" height="3" rx="1.5" fill="currentColor"/>',
                // Left chevron (fill triangle, pointing left = collapsed)
                '<path d="M29 12l-6 4.5 6 4.5z" fill="currentColor"/>',
              ].join(''),
            },
          },
          width: 32,
          height: 32,
        }),
      },
    }),
  ],
  // The button reset removes the browser's focus outline, so keyboard focus
  // draws the admin ring instead. A component's own focus style still wins.
  // The ring is the accent unless a dark surface sets --admin-focus-ring to a
  // colour that shows on it; the accent is a navy in light mode.
  preflights: [{
    getCSS: () => `
      button, [type="button"], [type="reset"], [type="submit"] {
        -webkit-appearance: none;
        appearance: none;
        background: transparent;
        border-style: solid;
        border-width: 0;
        border-color: transparent;
        box-shadow: none;
        outline: none;
        color: inherit;
        cursor: pointer;
      }
      button:focus-visible, [type="button"]:focus-visible, [type="reset"]:focus-visible, [type="submit"]:focus-visible {
        outline: 2px solid var(--admin-focus-ring, var(--admin-accent));
        outline-offset: 2px;
      }
    `,
  }],
  shortcuts: {
    // A popover panel around vue-color's picker, which draws its own surface: no padding, border, background or shadow.
    'color-picker-panel': 'p-0 border-none bg-transparent shadow-none',
    'table-card': 'bg-admin-surface border-none ring-1 ring-admin-border rounded-lg overflow-hidden',
    'data-card': 'bg-admin-surface ring-1 ring-admin-border rounded-lg p-3.5 transition-shadow hover:shadow-sm',
    'data-card-selected': 'ring-admin-accent bg-admin-accent-soft',
    'data-card-field': 'grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs',
    'data-card-label': 'text-admin-muted font-medium whitespace-nowrap',
    'data-card-value': 'text-admin-fg',
    'input-base': 'w-full px-3 py-1.5 text-sm rounded-md border-none ring-1 ring-admin-control-border bg-admin-surface text-admin-fg outline-none focus:ring-admin-accent disabled:bg-admin-bg disabled:text-admin-muted disabled:cursor-not-allowed',
    'btn-primary': 'px-3 py-1.5 text-sm rounded-md bg-admin-accent text-admin-accent-fg hover:opacity-90 transition-opacity disabled:opacity-50 disabled:cursor-not-allowed border-none cursor-pointer no-underline',
    'btn-secondary': 'px-3 py-1.5 text-sm rounded-md border-none ring-1 ring-admin-border text-admin-fg bg-admin-surface hover:bg-admin-accent-soft transition-colors disabled:opacity-50 disabled:cursor-not-allowed cursor-pointer no-underline',
    'btn-danger': 'px-3 py-1.5 text-sm rounded-md bg-admin-danger text-white hover:opacity-90 transition-opacity disabled:opacity-50 disabled:cursor-not-allowed border-none cursor-pointer no-underline',
    'icon-btn': 'w-7.5 h-7.5 rounded-md border-none cursor-pointer flex items-center justify-center transition-colors bg-transparent text-admin-muted hover:bg-admin-accent-soft hover:text-admin-fg',
    'icon-btn-active': 'bg-admin-accent-soft! text-admin-accent!',
    'tab-group': 'flex border-b border-admin-border px-1',
    'tab-btn': 'px-3 py-2 text-xs font-medium border-0 border-b-2 border-b-transparent border-solid rounded-t-md -mb-px cursor-pointer transition-colors bg-transparent text-admin-muted hover:bg-admin-accent-soft hover:text-admin-fg hover:border-b-admin-border',
    'tab-btn-active': 'text-admin-accent! border-b-admin-accent! font-semibold! hover:bg-admin-accent-soft!',
    'tab-btn-sm': 'px-2 py-1.5 text-[11px]',
    'tab-btn-lg': 'px-4 py-2.5 text-sm',
    'select-trigger': 'appearance-none rounded-md border-none ring-1 ring-admin-border bg-admin-surface text-admin-fg cursor-pointer flex items-center enabled:hover:ring-admin-accent enabled:hover:bg-admin-accent-soft transition-colors disabled:bg-admin-bg disabled:text-admin-muted disabled:cursor-not-allowed',
    'select-trigger-active': 'ring-admin-accent! bg-admin-accent-soft!',
    // Divs do not receive the button border reset: declare the popup's border style.
    'select-dropdown': 'bg-admin-surface text-admin-fg border border-solid border-admin-border rounded-lg shadow-lg',
    // Tag kind colours. The element sets --kf, --ki and --kl to one hue's
    // --kind-<hue>-fill, -ink and -line variables, which useAdminTheme sets.
    'kind-chip': 'bg-[var(--kf)] text-[var(--ki)]',
    'kind-dot': 'inline-block w-2 h-2 rounded-full flex-none bg-[var(--kl)]',
    'kind-chip-suggested': 'bg-transparent border border-dashed border-[var(--kl)] text-[var(--ki)]',
  },
  theme: {
    colors: {
      admin: {
        bg: 'var(--admin-bg)',
        surface: 'var(--admin-surface)',
        rail: {
          bg: 'var(--admin-rail-bg)',
          fg: 'var(--admin-rail-fg)',
          'accent-soft': 'var(--admin-rail-accent-soft)',
        },
        fg: 'var(--admin-fg)',
        muted: 'var(--admin-muted)',
        border: 'var(--admin-border)',
        'control-border': 'var(--admin-control-border)',
        accent: {
          DEFAULT: 'var(--admin-accent)',
          soft: 'var(--admin-accent-soft)',
          fg: 'var(--admin-accent-fg)',
          text: 'var(--admin-accent-text)',
        },
        // `soft` is the fill for notices, danger hovers, filter pills and on toggles, with the matching `text` colour
        // on it (badge-test-fixtures.ts measures the pairs); `border` outlines it. Both are opaque, so a hovered or
        // tinted row under them does not change the contrast.
        danger: {
          DEFAULT: 'var(--admin-danger)',
          text: 'var(--admin-danger-text)',
          soft: 'color-mix(in srgb, var(--admin-danger) 12%, var(--admin-surface))',
          border: 'color-mix(in srgb, var(--admin-danger) 40%, var(--admin-surface))',
        },
        warning: {
          DEFAULT: 'var(--admin-warning)',
          strong: 'var(--admin-warning-strong)',
          text: 'var(--admin-warning-text)',
          soft: 'color-mix(in srgb, var(--admin-warning) 14%, var(--admin-surface))',
          border: 'color-mix(in srgb, var(--admin-warning) 40%, var(--admin-surface))',
        },
        success: {
          DEFAULT: 'var(--admin-success)',
          text: 'var(--admin-success-text)',
          soft: 'color-mix(in srgb, var(--admin-success) 14%, var(--admin-surface))',
          border: 'color-mix(in srgb, var(--admin-success) 40%, var(--admin-surface))',
        },
      },
    },
  },
})
