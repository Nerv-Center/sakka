import { defineConfig, presetWind, presetIcons, presetAttributify } from 'unocss'

export default defineConfig({
  safelist: [
    'i-carbon-color-palette',
    'i-carbon-text-font',
    'i-carbon-grid',
    'i-carbon-image',
    'i-carbon-star',
  ],
  presets: [
    presetWind(),
    presetAttributify(),
    presetIcons({
      scale: 1.2,
      cdn: 'https://esm.sh/',
    }),
  ],
  shortcuts: {
    'input-base': 'w-full px-3 py-1.5 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400',
    'btn-primary': 'px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50 border-none cursor-pointer',
    'btn-secondary': 'px-3 py-1.5 text-sm rounded-md border border-gray-300 text-gray-700 bg-white hover:bg-gray-50 transition-colors disabled:opacity-50 cursor-pointer',
    'btn-danger': 'px-3 py-1.5 text-sm rounded-md bg-red-500 text-white hover:bg-red-600 transition-colors disabled:opacity-50 border-none cursor-pointer',
  },
})
