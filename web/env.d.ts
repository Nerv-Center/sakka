/// <reference types="vite/client" />

declare module '*.vue' {
  import type { DefineComponent } from 'vue'
  // Standard Vue/Vite scaffold signature — {} here means "unspecified", matching
  // Vue's own DefineComponent defaults; `object`/`unknown` would change prop typing.
  // eslint-disable-next-line @typescript-eslint/no-empty-object-type
  const component: DefineComponent<{}, {}, any>
  export default component
}
