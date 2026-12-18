// The sentences of the delete and merge confirmations. Each names only what is
// not zero, and counts spaces without naming them.
import type { useI18n } from 'vue-i18n'
import type { ListDeleteImpact, TagImpact } from '@/api/tag-lists'

type Translate = ReturnType<typeof useI18n>['t']

/** "18 media items in spaces you can see and 4 in other spaces", or the part that is not zero. */
function itemsPhrase(t: Translate, visible: number, other: number): string {
  if (visible > 0 && other > 0) {
    return t('tagLists.impact.both', { visible: t('tagLists.impact.visible', visible), other: t('tagLists.impact.otherShort', other) })
  }
  return visible > 0 ? t('tagLists.impact.visible', visible) : t('tagLists.impact.other', other)
}

/** The sentences of the tag delete confirmation, one per entry. */
export function tagDeleteMessage(t: Translate, impact: TagImpact): string[] {
  const { visible_items: visible, other_items: other, implications } = impact
  const sentences = [visible + other > 0
    ? t('tagLists.tags.deleteImpact', { items: itemsPhrase(t, visible, other) }, visible + other)
    : t('tagLists.impact.unusedTag')]
  if (implications > 0) sentences.push(t('tagLists.impact.implications', implications))
  return sentences
}

/** The sentences of the list delete confirmation, one per entry. */
export function listDeleteMessage(t: Translate, impact: ListDeleteImpact): string[] {
  const { tags, visible_items: visible, other_items: other, other_spaces: spaces } = impact
  const sentences: string[] = []
  const tagsPhrase = t('tagLists.tagCount', tags)
  if (visible + other > 0) sentences.push(t('tagLists.editor.deleteListImpact', { tags: tagsPhrase, items: itemsPhrase(t, visible, other) }, tags))
  else if (tags > 0) sentences.push(t('tagLists.editor.deleteListTags', { tags: tagsPhrase }, tags))
  if (other > 0 && spaces > 0) sentences.push(t('tagLists.editor.deleteListSpaces', spaces))
  sentences.push(t('tagLists.editor.cannotUndo'))
  return sentences
}

export function mergeMessage(t: Translate, impact: TagImpact, name: string, target: string): string {
  const { visible_items: visible, other_items: other } = impact
  const sentences: string[] = []
  if (other > 0) sentences.push(t('tagLists.merge.movedWithOther', { target, other }, visible + other))
  else if (visible > 0) sentences.push(t('tagLists.merge.moved', { target }, visible))
  sentences.push(t('tagLists.merge.alias', { name, target }))
  return sentences.join(' ')
}
