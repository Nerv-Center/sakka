import { defineConfig, presetWind, presetIcons, presetAttributify } from 'unocss'
import { icons as carbonIcons } from '@iconify-json/carbon'

export default defineConfig({
  safelist: [
    'i-carbon-color-palette',
    'i-sakka-img-align-left',
    'i-sakka-img-align-center',
    'i-sakka-img-align-right',
    'i-carbon-text-font',
    'i-carbon-grid',
    'i-carbon-image',
    'i-carbon-star',
    'i-carbon-template',
    // Block registry icons (applied via dynamic :class)
    'i-carbon-folder',
    'i-carbon-text-short-paragraph',
    'i-carbon-tag',
    'i-carbon-send',
    // Component registry icons (applied via dynamic :class from API)
    'i-carbon-view-off',
    // Built-in snippet icons (rendered dynamically from /api/snippets)
    'i-carbon-table',
    'i-carbon-list',
    'i-carbon-code',
    'i-carbon-carousel-horizontal',
    // Component editor group icons (applied via dynamic :class)
    'i-sakka-blur-lines',
    'i-carbon-stop-filled',
    'i-carbon-opacity',
    'i-carbon-fit-to-screen',
    'i-carbon-touch-interaction',
    'i-carbon-movement',
    // Media type icons (applied via dynamic :class from mediaTypes.ts)
    'i-carbon-video',
    'i-carbon-music',
    'i-carbon-document-pdf',
    'i-carbon-zip',
    'i-carbon-document',
    // Settings tab icons (applied via dynamic :class from sections.ts)
    'i-carbon-settings',
    'i-carbon-settings-adjust',
    'i-carbon-recently-viewed',
    'i-carbon-send-alt',
    'i-carbon-bot',
  ],
  presets: [
    presetWind(),
    presetAttributify(),
    presetIcons({
      scale: 1.2,
      collections: {
        carbon: () => carbonIcons,
        // Diagonal parallel lines — used for the Blur spoiler mode icon.
        // Fill-based rects (not strokes) so UnoCSS mask-image rendering works.
        // Wrapped in a function so UnoCSS recognises it as an IconifyJSON resolver.
        sakka: () => ({
          prefix: 'sakka',
          icons: {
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
          },
          width: 32,
          height: 32,
        }),
      },
    }),
  ],
  shortcuts: {
    'input-base': 'w-full px-3 py-1.5 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400',
    'btn-primary': 'px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50 disabled:cursor-not-allowed border-none cursor-pointer',
    'btn-secondary': 'px-3 py-1.5 text-sm rounded-md border border-gray-300 text-gray-600 bg-white hover:bg-gray-50 transition-colors disabled:opacity-50 disabled:cursor-not-allowed cursor-pointer',
    'btn-danger': 'px-3 py-1.5 text-sm rounded-md bg-red-500 text-white hover:bg-red-600 transition-colors disabled:opacity-50 disabled:cursor-not-allowed border-none cursor-pointer',
  },
})
