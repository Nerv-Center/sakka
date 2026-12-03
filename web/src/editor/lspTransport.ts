/**
 * The WebSocket transport to the Typst language server, with hover replies
 * turned into Markdown markup content.
 *
 * tinymist sends hover docs as plain strings, which the LSP specification
 * defines as Markdown. codemirror-languageserver shows plain strings as text
 * and renders only `{ kind: 'markdown' }` content as Markdown, through
 * ./lspMarkdown, which Vite puts in place of `marked`. Rewriting the reply
 * here uses the library's public Transport interface instead of patching its
 * source. Completion docs stay as they are: there the specification defines
 * a plain string as plain text.
 */
import { WebSocketTransport } from 'codemirror-languageserver'

interface MarkedCode {
  language: string
  value: string
}

function isMarkedCode(value: unknown): value is MarkedCode {
  return typeof value === 'object' && value !== null
    && typeof (value as MarkedCode).language === 'string' && typeof (value as MarkedCode).value === 'string'
}

/** A fenced code block longer than any backtick run in the code, so the code cannot close it. */
function fenced({ language, value }: MarkedCode): string {
  const longestRun = Math.max(0, ...Array.from(value.matchAll(/`+/g), run => run[0].length))
  const fence = '`'.repeat(Math.max(3, longestRun + 1))
  return `${fence}${language}\n${value}\n${fence}`
}

/**
 * Hover contents as one Markdown markup content: a plain string, a code
 * string, or a list of them. Markup content and any other value come back
 * unchanged.
 */
export function markdownHoverContents(contents: unknown): unknown {
  if (typeof contents === 'string') return { kind: 'markdown', value: contents }
  if (isMarkedCode(contents)) return { kind: 'markdown', value: fenced(contents) }
  if (Array.isArray(contents) && contents.every(part => typeof part === 'string' || isMarkedCode(part))) {
    const parts = contents as (string | MarkedCode)[]
    return { kind: 'markdown', value: parts.map(part => typeof part === 'string' ? part : fenced(part)).join('\n\n') }
  }
  return contents
}

/** Hover requests tracked at once while their replies are awaited. */
const MAX_PENDING_HOVERS = 64

interface Message {
  id?: number | string
  method?: string
  result?: unknown
}

function parse(message: string): Message | undefined {
  try {
    const value: unknown = JSON.parse(message)
    return typeof value === 'object' && value !== null ? value as Message : undefined
  } catch {
    return undefined
  }
}

/**
 * WebSocketTransport that remembers the ids of hover requests and rewrites
 * the matching replies with markdownHoverContents. It subclasses the library's
 * transport because the library waits for the socket to open only for a
 * WebSocketTransport.
 */
export class MarkdownHoverTransport extends WebSocketTransport {
  /** Ids of hover requests whose reply has not arrived. */
  private readonly hovers = new Set<number | string>()

  override send(message: string): void {
    const request = parse(message)
    if (request?.method === 'textDocument/hover' && request.id !== undefined) {
      // A reply that never comes would leave its id here; forget the oldest instead of growing without bound.
      if (this.hovers.size >= MAX_PENDING_HOVERS) this.hovers.delete(this.hovers.values().next().value!)
      this.hovers.add(request.id)
    }
    super.send(message)
  }

  override onMessage(callback: (message: string) => void): void {
    super.onMessage(message => callback(this.markdownHover(message)))
  }

  override close(): void {
    this.hovers.clear()
    super.close()
  }

  private markdownHover(message: string): string {
    if (this.hovers.size === 0) return message
    const reply = parse(message)
    if (!reply || reply.method !== undefined || reply.id === undefined || !this.hovers.delete(reply.id)) return message
    const result = reply.result
    if (typeof result !== 'object' || result === null || !('contents' in result)) return message
    return JSON.stringify({ ...reply, result: { ...result, contents: markdownHoverContents(result.contents) } })
  }
}
