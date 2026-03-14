import { languageServer } from 'codemirror-languageserver'
import type { Extension } from '@codemirror/state'
import { getToken } from '@/utils/auth'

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
export async function typstLspExtension(
  projectRootUri: string,
  space: string,
  category: string,
  slug: string,
): Promise<Extension> {
  // Obtain a short-lived (60s) single-use ticket instead of putting the
  // long-lived session token in the WebSocket URL (which gets logged by
  // proxies, browser history, and DevTools).
  const token = getToken() ?? ''
  let wsToken = token
  try {
    const res = await fetch('/api/auth/lsp-ticket', {
      method: 'POST',
      headers: { Authorization: `Bearer ${token}` },
    })
    if (res.ok) {
      const data = await res.json()
      wsToken = data.ticket
    }
  } catch {
    // Fall back to session token if ticket endpoint is unreachable
  }
  const proto = location.protocol === 'https:' ? 'wss:' : 'ws:'
  const wsUrl = `${proto}//${location.host}/api/lsp?token=${encodeURIComponent(wsToken)}`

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
