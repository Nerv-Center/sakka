import { ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { listCategories } from '@/api/client'
import type { CategoryDeletion } from '@/api/generated'
import type { CategoryInfo } from '@/api/types'
import { useCategoryDeletions } from '@/composables/useCategoryDeletions'
import { toErrorMessage } from '@/utils/error'

export type SpaceCategories = ReturnType<typeof useSpaceCategories>

/**
 * The categories of one space and their deletes. The page loads them together
 * with its other data, before SpaceCategoriesSection is shown, and a delete can
 * already finish then.
 */
export function useSpaceCategories(slug: string) {
  const { t, locale } = useI18n()
  const categories = ref<CategoryInfo[]>([])
  /** The last failure to show next to the categories, except one of the page's first load. */
  const error = ref('')
  const deletions = useCategoryDeletions(slug, handleDeleteFinished)
  const notices = ref<{ id: number, text: string }[]>([])
  /** Names by slug: a category can leave the list before its delete is seen to have finished. */
  const categoryNames = new Map<string, string>()
  watch(categories, list => list.forEach(c => categoryNames.set(c.slug, c.name)))

  function formatCount(n: number): string {
    return new Intl.NumberFormat(locale.value).format(n)
  }

  // A deletion can finish and refresh the list while the page is still loading.
  let categoryRequest = 0
  async function loadCategories() {
    const request = ++categoryRequest
    const list = await listCategories(slug)
    if (request === categoryRequest) categories.value = list
  }

  /** After a delete: the rows' counts have changed too. */
  async function reloadCategories() {
    try {
      await loadCategories()
    } catch (e: unknown) {
      error.value = toErrorMessage(e)
    }
  }

  function handleDeleteFinished(d: CategoryDeletion) {
    const name = categories.value.find(c => c.slug === d.category)?.name ?? categoryNames.get(d.category) ?? d.category
    const parts = [t('categoryDeletion.deleted', { name })]
    if (d.moved_to_target > 0) {
      parts.push(t('categoryDeletion.movedToTarget', {
        n: formatCount(d.moved_to_target),
        category: d.target_category_name ?? d.target_category,
        space: d.target_space_name ?? d.target_space,
      }, d.moved_to_target))
    }
    if (d.moved_to_general > 0) {
      parts.push(t('categoryDeletion.movedToGeneral', { n: formatCount(d.moved_to_general) }, d.moved_to_general))
    }
    notices.value.push({ id: d.id, text: parts.join(' ') })
    categories.value = categories.value.filter(c => c.slug !== d.category)
    void reloadCategories()
  }

  return { categories, error, deletions, notices, formatCount, loadCategories, reloadCategories }
}
