import { useI18n } from 'vue-i18n'
import { getSpaceScopedSettings } from '@/api/client'
import type { ConfirmRequest } from './useSettingCommit'

/**
 * What is asked before a private space with private files becomes public or
 * unlisted, and what is said when some of them stayed private.
 */
export function useSpaceMadePublic() {
  const { t, locale } = useI18n()
  const formatCount = (n: number) => new Intl.NumberFormat(locale.value).format(n)

  /** The question before the space `slug` gets the visibility `visibility`.
   *  Null when it is not private or has no private files. */
  async function question(slug: string, visibility: string): Promise<ConfirmRequest | null> {
    const next = visibility === 'unlisted' ? 'unlisted' : 'public'
    const { values, private_files: files } = await getSpaceScopedSettings(slug)
    const stored = (values as Record<string, unknown>).visibility
    if (stored !== 'private') return null
    if (files == null) throw new Error(t('kanri.settings.settingsSurface.loadError'))
    if (!files) return null
    return {
      title: t(`spaceMadePublic.title.${next}`),
      confirmLabel: t(`spaceMadePublic.confirm.${next}`),
      variant: 'primary',
      stored,
      details: [t('spaceMadePublic.privateFiles', { count: formatCount(files) }, files)],
      choice: {
        label: t('spaceMadePublic.makeFilesPublic', files),
        ticked: t('spaceMadePublic.filesPublic', files),
        unticked: t('spaceMadePublic.filesStayPrivate', files),
      },
    }
  }

  /** What to say after a save, from the number of files that stayed private in
   *  its answer. Empty when there is nothing to say. */
  function filesLeft(files: number | null | undefined): string {
    return files ? t('spaceMadePublic.stillPrivate', { count: formatCount(files) }, files) : ''
  }

  return { question, filesLeft }
}
