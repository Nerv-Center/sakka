import { languageServer } from 'codemirror-languageserver'
import { autocompletion, type CompletionResult } from '@codemirror/autocomplete'
import { EditorState, type Extension, Compartment } from '@codemirror/state'
import { getToken } from '@/utils/auth'
import { sakkaParamValueSource } from './typstAutocomplete'

/**
 * Strip LSP snippet placeholders from inserted text.
 * tinymist sends insertTextFormat=Snippet even though we declare
 * snippetSupport:false. This filter catches the raw `${1:}` etc.
 * in transaction changes and strips them.
 */
const stripSnippets = EditorState.transactionFilter.of((tr) => {
  if (!tr.docChanged) return tr
  const changes: { from: number; to: number; insert: string }[] = []
  let hasSnippet = false
  tr.changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
    const text = inserted.toString()
    if (/\$\{\d+[^}]*\}|\$\d+/.test(text)) {
      hasSnippet = true
      const cleaned = text
        .replace(/\$\{(\d+):([^}]*)}/g, '$2')  // ${1:placeholder} → placeholder
        .replace(/\$\{(\d+)}/g, '')              // ${1} → empty
        .replace(/\$(\d+)/g, '')                 // $1 → empty
      changes.push({ from: fromA, to: toA, insert: cleaned })
    } else {
      changes.push({ from: fromA, to: toA, insert: text })
    }
  })
  if (!hasSnippet) return tr
  return [{ changes, sequential: true }]
})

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

  // Get all extensions from the LSP plugin, then replace its autocompletion
  // with one that includes our sakka param value source.
  const lspExtensions = languageServer({
    serverUri: wsUrl,
    rootUri: projectRootUri,
    documentUri,
    languageId: 'typst',
    allowHTMLContent: true,
  })

  // The LSP returns an array of extensions. We need to filter out its
  // autocompletion and replace it with ours that includes both sources.
  // The LSP's autocompletion is the one with override — we extract its
  // completion source and combine it with sakkaParamValueSource.
  const filtered: Extension[] = []
  let lspCompletionSource: ((ctx: any) => any) | null = null

  // languageServer() returns Extension[] — walk it to find and extract
  // the autocompletion config. This is fragile but the library doesn't
  // expose a better API.
  function walkExtension(ext: any) {
    if (Array.isArray(ext)) {
      ext.forEach(walkExtension)
    } else if (ext?.value?.override) {
      // This is the autocompletion config — grab its override source
      lspCompletionSource = ext.value.override[0]
    } else {
      filtered.push(ext)
    }
  }
  walkExtension(lspExtensions)

  // Combine LSP completions with sakka param completions.
  // sakkaParamValueSource runs first — if it returns results, those take
  // priority (correct param values). Otherwise fall through to LSP.
  const combinedCompletion = autocompletion({
    override: [
      async (context: any): Promise<CompletionResult | null> => {
        // Try sakka param values first
        const sakkaResult = sakkaParamValueSource(context)
        if (sakkaResult && sakkaResult.options.length > 0) return sakkaResult
        // Fall through to LSP completions
        if (lspCompletionSource) return lspCompletionSource(context)
        return null
      },
    ],
  })

  return [...filtered, combinedCompletion, stripSnippets]
}
