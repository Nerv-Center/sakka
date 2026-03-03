import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import UnoCSS from 'unocss/vite'

export default defineConfig({
  base: '/_kanri/',
  plugins: [
    vue(),
    UnoCSS(),
  ],
  resolve: {
    alias: {
      // Browser polyfill for Node's EventEmitter, required by codemirror-languageserver
      events: 'events',
    },
  },
  server: {
    proxy: {
      '/api': 'http://localhost:4444',
    },
  },
  build: {
    outDir: 'dist',
  },
})
