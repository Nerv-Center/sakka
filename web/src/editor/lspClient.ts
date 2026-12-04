import { languageServerWithTransport } from 'codemirror-languageserver'
import { EditorState, type Extension } from '@codemirror/state'
import { expectedUserHeaders } from '@/api/http-request'
import { MarkdownHoverTransport } from '@/editor/lspTransport'

/**
 * Strip LSP snippet placeholders from inserted text.
 * tinymist sends insertTextFormat=Snippet even though we declare
 * snippetSupport:false. This filter catches the raw `${1:}` etc.
 * in transaction changes and strips them.
 */
/** Strip LSP snippet placeholders from a string. Exported for testing. */
export function cleanSnippet(text: string): string {
  return text
    .replace(/\$\{(\d+):([^}]*)}/g, '$2')  // ${1:placeholder} → placeholder
    .replace(/\$\{(\d+)}/g, '')              // ${1} → empty
    .replace(/\$(\d+)/g, '')                 // $1 → empty
}

/** Returns true if text contains LSP snippet syntax. */
export function hasSnippetSyntax(text: string): boolean {
  return /\$\{\d+[^}]*\}|\$\d+/.test(text)
}

const stripSnippets = EditorState.transactionFilter.of((tr) => {
  if (!tr.docChanged) return tr
  const changes: { from: number; to: number; insert: string }[] = []
  let found = false
  tr.changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
    const text = inserted.toString()
    if (hasSnippetSyntax(text)) {
      found = true
      changes.push({ from: fromA, to: toA, insert: cleanSnippet(text) })
    } else {
      changes.push({ from: fromA, to: toA, insert: text })
    }
  })
  if (!found) return tr
  return [{ changes, sequential: true }]
})

/**
 * The project-relative path of a post's source file, or '' when the post has
 * no saved address yet. Posts live under content/<space>/<category>/<slug>.typ
 * on the server filesystem (not <space>/posts/<category>/<slug>.typ).
 */
export function postDocumentPath(space: string, category: string, slug: string): string {
  return space && category && slug ? `content/${space}/${category}/${slug}.typ` : ''
}

/**
 * Returns a CM6 extension that connects to the Sakka LSP proxy
 * (Axum WebSocket → tinymist lsp) for real-time Typst diagnostics
 * and smart autocomplete.
 *
 * @param projectRootUri - The `file://` URI of the project root, as returned
 *   by the settings endpoint. Correctly formatted for the server OS (i.e.
 *   includes drive letter on Windows).
 * @param space - Space slug (e.g. "default")
 * @param documentPath - The document's file path relative to the project
 *   root (e.g. "content/default/blog/my-post.typ"), see `postDocumentPath`.
 */
export async function typstLspExtension(
  projectRootUri: string,
  space: string,
  documentPath: string,
): Promise<Extension> {
  // Obtain a short-lived (60s) single-use ticket for the WebSocket connection.
  // The session cookie authenticates this request; the ticket is then passed
  // as a query param on the WebSocket URL (cookies aren't sent on WS upgrade
  // in all browsers).
  let wsToken = ''
  try {
    const res = await fetch('/api/auth/lsp-ticket', {
      method: 'POST',
      credentials: 'include',
      // A post page names its user, so the server issues no ticket to another user signed in since the page opened.
      headers: { 'Content-Type': 'application/json', ...expectedUserHeaders() },
      body: JSON.stringify({ space }),
    })
    if (res.ok) {
      const data = await res.json()
      wsToken = data.ticket
    }
  } catch {
    // Ticket endpoint unreachable — wsToken stays empty, WS will likely fail
  }
  const proto = location.protocol === 'https:' ? 'wss:' : 'ws:'
  const wsUrl = `${proto}//${location.host}/api/lsp?token=${encodeURIComponent(wsToken)}`

  // Construct the documentUri that points to the actual .typ file on disk.
  // projectRootUri already ends without a trailing slash (e.g. file:///D:/mysite).
  // documentPath must be the file's real path under the project root: the
  // per-space LSP proxy's uri_within_root check scopes a per-space ticket's
  // tinymist root to content/<space>, so the documentUri must start with that
  // prefix or the proxy drops the message.
  const documentUri = `${projectRootUri}/${documentPath}`

  return [
    languageServerWithTransport({
      // tinymist's hover docs arrive as plain strings; the transport marks them as Markdown.
      transport: new MarkdownHoverTransport(wsUrl),
      rootUri: projectRootUri,
      workspaceFolders: null,
      documentUri,
      languageId: 'typst',
    }),
    stripSnippets,
  ]
}
