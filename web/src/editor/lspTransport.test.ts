import { afterEach, describe, it, expect, vi } from 'vitest'
import { MarkdownHoverTransport, markdownHoverContents } from './lspTransport'

/** Stands in for the browser WebSocket that WebSocketTransport opens. */
class FakeSocket extends EventTarget {
  static last: FakeSocket
  readonly sent: string[] = []
  readyState = 1
  constructor(readonly url: string) {
    super()
    FakeSocket.last = this
  }
  send(message: string) {
    this.sent.push(message)
  }
  close() {}
  receive(message: unknown) {
    this.dispatchEvent(new MessageEvent('message', { data: JSON.stringify(message) }))
  }
}

afterEach(() => vi.unstubAllGlobals())

/** A transport on a fake socket, with every message its listener gets parsed. */
function connect() {
  vi.stubGlobal('WebSocket', FakeSocket)
  const transport = new MarkdownHoverTransport('ws://localhost/api/lsp')
  const received: unknown[] = []
  transport.onMessage(message => received.push(JSON.parse(message)))
  return { transport, socket: FakeSocket.last, received }
}

const RANGE = { start: { line: 3, character: 1 }, end: { line: 3, character: 6 } }

describe('markdownHoverContents', () => {
  it('reads a plain string as Markdown, as the LSP specification defines it', () => {
    expect(markdownHoverContents('Raises *x*.')).toEqual({ kind: 'markdown', value: 'Raises *x*.' })
  })

  it('turns a code string into a fenced block longer than any backtick run in it', () => {
    expect(markdownHoverContents({ language: 'typc', value: 'let a = ```x```' }))
      .toEqual({ kind: 'markdown', value: '````typc\nlet a = ```x```\n````' })
  })

  it('joins a list of strings and code strings into one Markdown document', () => {
    expect(markdownHoverContents(['Docs.', { language: 'typ', value: '#x' }]))
      .toEqual({ kind: 'markdown', value: 'Docs.\n\n```typ\n#x\n```' })
  })

  it('leaves markup content and anything unknown as it is', () => {
    const plain = { kind: 'plaintext', value: 'a *b*' }
    expect(markdownHoverContents(plain)).toBe(plain)
    const odd = [1, 2]
    expect(markdownHoverContents(odd)).toBe(odd)
  })
})

describe('MarkdownHoverTransport', () => {
  it('passes the hover request on and turns a plain-string reply into Markdown', () => {
    const { transport, socket, received } = connect()
    const request = JSON.stringify({ jsonrpc: '2.0', id: 7, method: 'textDocument/hover', params: {} })
    transport.send(request)
    expect(socket.sent).toEqual([request])
    socket.receive({ jsonrpc: '2.0', id: 7, result: { contents: '# Example', range: RANGE } })
    expect(received).toEqual([{ jsonrpc: '2.0', id: 7, result: { contents: { kind: 'markdown', value: '# Example' }, range: RANGE } }])
  })

  it('changes only the reply to a hover request, and only once', () => {
    const { transport, socket, received } = connect()
    transport.send(JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'textDocument/hover', params: {} }))
    transport.send(JSON.stringify({ jsonrpc: '2.0', id: 2, method: 'textDocument/completion', params: {} }))
    socket.receive({ jsonrpc: '2.0', id: 2, result: [{ label: 'a', documentation: 'plain' }] })
    socket.receive({ jsonrpc: '2.0', id: 1, method: 'workspace/configuration', params: { items: [] } })
    socket.receive({ jsonrpc: '2.0', id: 1, result: null })
    socket.receive({ jsonrpc: '2.0', id: 1, result: { contents: 'late' } })
    expect(received).toEqual([
      { jsonrpc: '2.0', id: 2, result: [{ label: 'a', documentation: 'plain' }] },
      { jsonrpc: '2.0', id: 1, method: 'workspace/configuration', params: { items: [] } },
      { jsonrpc: '2.0', id: 1, result: null },
      { jsonrpc: '2.0', id: 1, result: { contents: 'late' } },
    ])
  })

  it('keeps formatting new hovers when old replies never came, forgetting the oldest', () => {
    const { transport, socket, received } = connect()
    for (let id = 1; id <= 65; id++) {
      transport.send(JSON.stringify({ jsonrpc: '2.0', id, method: 'textDocument/hover', params: {} }))
    }
    socket.receive({ jsonrpc: '2.0', id: 65, result: { contents: 'new' } })
    socket.receive({ jsonrpc: '2.0', id: 1, result: { contents: 'old' } })
    expect(received).toEqual([
      { jsonrpc: '2.0', id: 65, result: { contents: { kind: 'markdown', value: 'new' } } },
      { jsonrpc: '2.0', id: 1, result: { contents: 'old' } },
    ])
  })

  it('passes on messages that are not JSON', () => {
    vi.stubGlobal('WebSocket', FakeSocket)
    const transport = new MarkdownHoverTransport('ws://localhost/api/lsp')
    const messages: string[] = []
    transport.onMessage(message => messages.push(message))
    transport.send(JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'textDocument/hover', params: {} }))
    FakeSocket.last.dispatchEvent(new MessageEvent('message', { data: 'not json' }))
    expect(messages).toEqual(['not json'])
  })
})
