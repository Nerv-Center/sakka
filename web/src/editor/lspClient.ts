import { languageServer } from 'codemirror-languageserver'
import type { Extension } from '@codemirror/state'

/**
 * Returns a CM6 extension that connects to the Sakka LSP proxy
 * (Axum WebSocket → tinymist lsp) for real-time Typst diagnostics
 * and smart autocomplete.
 *
 * @param projectRootUri - The `file://` URI of the project root, as returned
 *   by the settings endpoint. Correctly formatted for the server OS (i.e.
 *   includes drive letter on Windows).
 * @param space - Space slug (e.g. "default")
 * @param category - Category slug (e.g. "blog")
 * @param slug - Post slug (e.g. "my-post")
 */
export function typstLspExtension(
  projectRootUri: string,
  space: string,
  category: string,
  slug: string,
): Extension {
  const token = localStorage.getItem('sakka_token') ?? ''
  const proto = location.protocol === 'https:' ? 'wss:' : 'ws:'
  const wsUrl = `${proto}//${location.host}/api/lsp?token=${encodeURIComponent(token)}`

  // Construct the documentUri that points to the actual .typ file on disk.
  // projectRootUri already ends without a trailing slash (e.g. file:///D:/mysite).
  const documentUri = `${projectRootUri}/${space}/posts/${category}/${slug}.typ`

  return languageServer({
    serverUri: wsUrl,
    rootUri: projectRootUri,
    documentUri,
    languageId: 'typst',
    // Render tinymist's Markdown hover docs as HTML (uses marked internally)
    allowHTMLContent: true,
  })
}
