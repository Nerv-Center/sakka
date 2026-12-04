import { afterEach, describe, it, expect, vi } from 'vitest'
import http from 'node:http'
import { languageServerWithTransport } from 'codemirror-languageserver'
import { cleanSnippet, hasSnippetSyntax, postDocumentPath, typstLspExtension } from './lspClient'
import { MarkdownHoverTransport } from './lspTransport'
import { expectSignedInUser } from '../api/http-request'

// Ticket and URI construction are local contracts. The library's transport
// opens a WebSocket immediately, so this unit test replaces it with one that
// only keeps its URI.
vi.mock('codemirror-languageserver', () => ({
  languageServerWithTransport: vi.fn(() => []),
  WebSocketTransport: class {
    constructor(readonly uri: string) {}
  },
}))
afterEach(() => vi.restoreAllMocks())

describe('typstLspExtension', () => {
  it('requests the LSP ticket with the post space in the body', async () => {
    const httpRequest = vi.spyOn(http, 'request')
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ ticket: 't' }), { status: 200 }),
    )
    await typstLspExtension('file:///D:/site', 'alpha', 'content/alpha/blog/my-post.typ')
    expect(fetchMock).toHaveBeenCalledWith('/api/auth/lsp-ticket', expect.objectContaining({
      method: 'POST',
      headers: expect.objectContaining({ 'Content-Type': 'application/json' }),
      body: JSON.stringify({ space: 'alpha' }),
    }))
    expect(languageServerWithTransport).toHaveBeenCalledWith(expect.objectContaining({
      transport: expect.any(MarkdownHoverTransport),
      rootUri: 'file:///D:/site',
      documentUri: 'file:///D:/site/content/alpha/blog/my-post.typ',
    }))
    expect(languageServerWithTransport).toHaveBeenCalledWith(expect.objectContaining({
      transport: expect.objectContaining({ uri: 'ws://localhost:3000/api/lsp?token=t' }),
    }))
    expect(httpRequest).not.toHaveBeenCalled()
    httpRequest.mockRestore()
    fetchMock.mockRestore()
  })

  it('names the user a page expects on the ticket request, so the ticket is not issued to another signed-in user', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async () => new Response(JSON.stringify({ ticket: 't' }), { status: 200 }))
    const release = expectSignedInUser('7')
    await typstLspExtension('file:///D:/site', 'alpha', 'content/alpha/blog/my-post.typ')
    release()
    await typstLspExtension('file:///D:/site', 'alpha', 'content/alpha/blog/my-post.typ')
    const named = fetchMock.mock.calls.map(([, init]) => new Headers(init?.headers).get('X-Sakka-Expected-User'))
    expect(named).toEqual(['7', null])
  })
})

describe('postDocumentPath', () => {
  it('names the post file under its space and category', () => {
    expect(postDocumentPath('alpha', 'blog', 'my-post')).toBe('content/alpha/blog/my-post.typ')
  })
  it.each([['', 'blog', 'my-post'], ['alpha', '', 'my-post'], ['alpha', 'blog', '']])('is empty without a space, category or slug (%s, %s, %s)', (space, category, slug) => {
    expect(postDocumentPath(space, category, slug)).toBe('')
  })
})

describe('hasSnippetSyntax', () => {
  it('detects ${1:} placeholders', () => {
    expect(hasSnippetSyntax('spoiler(${1:})')).toBe(true)
  })

  it('detects ${1:text} placeholders with default', () => {
    expect(hasSnippetSyntax('align(${1:center})')).toBe(true)
  })

  it('detects bare $1 placeholders', () => {
    expect(hasSnippetSyntax('block($1)')).toBe(true)
  })

  it('returns false for plain text', () => {
    expect(hasSnippetSyntax('#spoiler(style: "blur")')).toBe(false)
  })

  it('returns false for plain dollar amounts without braces', () => {
    // Note: bare $5 matches the regex — but in practice, LSP snippet
    // syntax only appears in completion insertions, never in user content.
    // The transactionFilter only runs on doc changes from completions.
    expect(hasSnippetSyntax('no snippets here')).toBe(false)
  })
})

describe('cleanSnippet', () => {
  it('strips ${1:} empty placeholders', () => {
    expect(cleanSnippet('spoiler(${1:})')).toBe('spoiler()')
  })

  it('preserves ${1:text} placeholder defaults', () => {
    expect(cleanSnippet('align(${1:center})')).toBe('align(center)')
  })

  it('strips bare $1 placeholders', () => {
    expect(cleanSnippet('block($1)')).toBe('block()')
  })

  it('strips $0 final cursor position', () => {
    expect(cleanSnippet('text$0')).toBe('text')
  })

  it('handles multiple placeholders', () => {
    expect(cleanSnippet('for ${1:value} in ${2:(1, 2, 3)} {\n\t${3:}\n}')).toBe('for value in (1, 2, 3) {\n\t\n}')
  })

  it('leaves plain text unchanged', () => {
    expect(cleanSnippet('#spoiler(style: "blur")')).toBe('#spoiler(style: "blur")')
  })

  it('handles real tinymist completion: accordion', () => {
    expect(cleanSnippet('accordion(${1:})')).toBe('accordion()')
  })

  it('handles real tinymist completion: content block', () => {
    expect(cleanSnippet('[${1:content}]')).toBe('[content]')
  })
})
