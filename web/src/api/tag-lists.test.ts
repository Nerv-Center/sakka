import { beforeEach, describe, expect, it, vi } from 'vitest'
import * as api from './tag-lists'
import { request } from './http-request'
import {
  EditorListResponse, InstanceTagListsResponse, ListSpacesResponse, OkResponse, SpaceTagListsResponse,
  TagImpactResponse, TagListAttachmentResponse, TagListCreatedId, TagListDeleteImpactResponse, TagPageResponse,
} from './generated'

vi.mock('./http-request', () => ({ request: vi.fn() }))

beforeEach(() => { vi.mocked(request).mockReset().mockResolvedValue({ ok: true }) })

const call = () => {
  const [path, options] = vi.mocked(request).mock.calls[0]!
  return { path, method: options?.method ?? 'GET', body: options?.body }
}

describe('tag list requests', () => {
  it('reach instance lists under /admin/tag-lists', async () => {
    await api.listInstanceTagLists()
    expect(call()).toMatchObject({ path: '/admin/tag-lists', method: 'GET' })
    vi.mocked(request).mockClear()
    await api.createInstanceTagList('Subjects')
    expect(call()).toEqual({ path: '/admin/tag-lists', method: 'POST', body: '{"name":"Subjects"}' })
    vi.mocked(request).mockClear()
    await api.setOfferedToAll(4, true)
    expect(call()).toEqual({ path: '/admin/tag-lists/4/offered-to-all', method: 'PUT', body: '{"on":true}' })
  })

  it('reach a space\'s lists under its settings path, with the slug encoded', async () => {
    await api.listSpaceTagLists('field notes/1')
    expect(call().path).toBe('/settings/space/field%20notes%2F1/tag-lists')
    vi.mocked(request).mockClear()
    await api.getEditorList('gallery', 3)
    expect(call().path).toBe('/settings/space/gallery/tag-lists/3')
    vi.mocked(request).mockClear()
    await api.removeListFromSpace('gallery', 3)
    expect(call()).toMatchObject({ path: '/settings/space/gallery/tag-lists/3/attachment', method: 'DELETE' })
  })

  it('page tags with the search, kind and paging in the query', async () => {
    await api.searchTags(null, 7, { q: 'a b', kind: 2, limit: 50, offset: 100 })
    expect(call().path).toBe('/admin/tag-lists/7/tags?q=a+b&kind=2&limit=50&offset=100')
    vi.mocked(request).mockClear()
    await api.searchTags(null, 7)
    expect(call().path).toBe('/admin/tag-lists/7/tags')
  })

  it('send the bodies the server reads', async () => {
    await api.updateTag(null, 7, 11, { name: 'crimson', remove_aliases: ['rouge'], add_aliases: ['Rouge'], remove_implications: [12], add_implications: [15] })
    expect(call()).toEqual({
      path: '/admin/tag-lists/7/tags/11', method: 'PATCH',
      body: '{"name":"crimson","remove_aliases":["rouge"],"add_aliases":["Rouge"],"remove_implications":[12],"add_implications":[15]}',
    })
    vi.mocked(request).mockClear()
    await api.mergeTag('gallery', 7, 11, 12)
    expect(call()).toEqual({ path: '/settings/space/gallery/tag-lists/7/tags/11/merge', method: 'POST', body: '{"into":12}' })
    vi.mocked(request).mockClear()
    await api.offerList(null, 7, 'field notes')
    expect(call()).toMatchObject({ path: '/admin/tag-lists/7/offers/field%20notes', method: 'POST' })
  })

  it('validate each answer against its generated schema', async () => {
    const schemaOf = async (invoke: () => Promise<unknown>) => {
      vi.mocked(request).mockClear()
      await invoke()
      return vi.mocked(request).mock.calls[0]![2]
    }
    expect(await schemaOf(() => api.listInstanceTagLists())).toBe(InstanceTagListsResponse)
    expect(await schemaOf(() => api.listSpaceTagLists('g'))).toBe(SpaceTagListsResponse)
    expect(await schemaOf(() => api.getAttachmentImpact('g', 1))).toBe(TagListAttachmentResponse)
    expect(await schemaOf(() => api.getEditorList(null, 1))).toBe(EditorListResponse)
    expect(await schemaOf(() => api.getListDeleteImpact(null, 1))).toBe(TagListDeleteImpactResponse)
    expect(await schemaOf(() => api.searchTags(null, 1))).toBe(TagPageResponse)
    expect(await schemaOf(() => api.getTagImpact(null, 1, 2))).toBe(TagImpactResponse)
    expect(await schemaOf(() => api.getListSpaces(null, 1))).toBe(ListSpacesResponse)
    expect(await schemaOf(() => api.createInstanceTagList('a'))).toBe(TagListCreatedId)
    expect(await schemaOf(() => api.createKind(null, 1, { name: 'a', cardinality: 'one' }))).toBe(TagListCreatedId)
    expect(await schemaOf(() => api.createTag(null, 1, { name: 'a', kind: 1 }))).toBe(TagListCreatedId)
    expect(await schemaOf(() => api.deleteTag(null, 1, 2))).toBe(OkResponse)
    expect(await schemaOf(() => api.withdrawList('g', 1, 'x'))).toBe(OkResponse)
  })
})
