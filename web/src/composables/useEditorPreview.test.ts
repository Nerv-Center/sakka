import { describe, it, expect, vi } from 'vitest'
import { ref } from 'vue'
import { useEditorPreview } from './useEditorPreview'
import { preview } from '@/api/client'
vi.mock('@/api/client', () => ({ preview: vi.fn() }))

function deferred() {
  let resolve!: (value: {html: string; media_bases: string[]}) => void
  let reject!: (reason: Error) => void
  const promise = new Promise<{html: string; media_bases: string[]}>((yes, no) => { resolve=yes; reject=no })
  return {promise, resolve, reject}
}
describe('preview request lifetime', () => {
  it('does not replace newer output with an older response', async () => {
    const old = deferred(), next = deferred()
    vi.mocked(preview).mockReturnValueOnce(old.promise).mockReturnValueOnce(next.promise)
    const body = ref('old')
    const p = useEditorPreview(body, ref(true))
    const first = p.compilePreview()
    body.value = 'new'
    const second = p.compilePreview()
    next.resolve({html:'<p>new</p>', media_bases:['/media']}); await second
    old.resolve({html:'<p>old</p>', media_bases:['/media']}); await first
    expect(p.previewHtml.value).toBe('<p>new</p>')
  })
  it('ignores old failures after a later successful preview', async () => {
    const old=deferred(), next=deferred()
    vi.mocked(preview).mockReturnValueOnce(old.promise).mockReturnValueOnce(next.promise)
    const body=ref('old'), p=useEditorPreview(body,ref(true))
    const first=p.compilePreview(); body.value='new'; const second=p.compilePreview()
    next.resolve({html:'<p>new</p>', media_bases:['/media']}); await second
    old.reject(new Error('old error')); await first
    expect(p.previewStatus.value).toBe('ok')
    expect(p.previewHtml.value).toBe('<p>new</p>')
  })
  it('does not apply results after disposal or further typing', async () => {
    for (const dispose of [false,true]) {
      const pending=deferred()
      vi.mocked(preview).mockReturnValueOnce(pending.promise)
      const body=ref('old'), p=useEditorPreview(body,ref(true))
      const compiling=p.compilePreview()
      if(dispose) p.cleanup(); else body.value='not requested yet'
      pending.resolve({html:'<p>old</p>', media_bases:['/media']}); await compiling
      expect(p.previewHtml.value).toBe('')
    }
  })
})
