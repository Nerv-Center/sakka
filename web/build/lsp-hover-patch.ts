/**
 * Opens codemirror-languageserver's hover tooltip below the hovered word
 * instead of above it, so the pointer can move from the word into the
 * tooltip without leaving the hover range. The library has no option for
 * this, so the plugin edits its source, and it fails instead of skipping the
 * edit when the source no longer has the one tooltip position it expects.
 */
import type { Plugin } from 'vite'

/** The library module, as built from node_modules or as pre-bundled by the dev server. */
const LIBRARY = /[\\/]codemirror-languageserver(?:[\\/]dist[\\/]index)?\.js(?:\?.*)?$/
const ABOVE = /\babove: true\b/g

/** The library source with its hover tooltip placed below the word; throws unless the source sets exactly one tooltip above. */
export function placeHoverBelow(code: string): string {
  const found = code.match(ABOVE)?.length ?? 0
  if (found !== 1) {
    throw new Error(
      `codemirror-languageserver: expected one hover tooltip with "above: true", found ${found}. `
      + 'Update web/build/lsp-hover-patch.ts for this version of the library.',
    )
  }
  return code.replace(ABOVE, 'above: false')
}

/**
 * Applies placeHoverBelow to codemirror-languageserver. A build also fails
 * when it bundled the library without passing it through here, for example
 * after an upgrade moved the module.
 */
export function lspHoverBelow(): Plugin {
  let patched = false
  return {
    name: 'lsp-hover-below',
    transform(code, id) {
      if (!LIBRARY.test(id)) return undefined
      patched = true
      return { code: placeHoverBelow(code), map: null }
    },
    generateBundle() {
      if (!patched) this.error('codemirror-languageserver was not patched: no bundled module matched web/build/lsp-hover-patch.ts.')
    },
  }
}
