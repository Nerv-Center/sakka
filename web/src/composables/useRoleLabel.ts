import { useI18n } from 'vue-i18n'

/** The display name of an account or space role. A role with no name here prints as the server sent it. */
export function useRoleLabel() {
  const { t, te } = useI18n()
  return (role: string): string => {
    const key = `roles.${role}`
    return te(key) ? t(key) : role
  }
}
