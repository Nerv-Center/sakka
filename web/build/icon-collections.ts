/**
 * The Iconify icon sets UnoCSS draws icons from. Each one is the npm package
 * `@iconify-json/<name>`: web/uno.config.ts loads its icons, and the licence
 * notices list it, because its icons reach the CSS without passing through
 * Rollup.
 */
export const ICON_COLLECTIONS = ['carbon', 'simple-icons'] as const

export const iconPackage = (name: string): string => `@iconify-json/${name}`
