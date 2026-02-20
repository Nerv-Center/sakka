import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import UnoCSS from 'unocss/vite'

export default defineConfig({
  base: '/_admin/',
  plugins: [
    vue(),
    UnoCSS(),
  ],
  server: {
    proxy: {
      '/api': 'http://localhost:4444',
    },
  },
  build: {
    outDir: 'dist',
  },
})
