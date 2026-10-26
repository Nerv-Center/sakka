import { createI18n } from 'vue-i18n'
import base from './locales/en.json'
import investigations from './locales/investigations.en.json'
const en = { ...base, investigations }

export type MessageSchema = typeof base

// Provide English message types and key completion to global composers.
// Vue I18n also accepts arbitrary strings for dynamic keys, so this schema
// does not replace rendering tests for missing translations or local scopes.
declare module 'vue-i18n' {
  // eslint-disable-next-line @typescript-eslint/no-empty-object-type
  export interface DefineLocaleMessage extends MessageSchema {}
}

const i18n = createI18n<[MessageSchema], 'en'>({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

export default i18n
