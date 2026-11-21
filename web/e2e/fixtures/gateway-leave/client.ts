export const getSpace = async () => ({ slug: 'blog', name: 'Blog', space_type: 'blog', default_visibility: 'public' })
export const listSpaces = async () => [await getSpace()]
export const listCategories = async () => [{ slug: 'journal', name: 'Journal' }]
export const getMySpacePermission = async () => ({ can_write: true })
export const getSettings = async () => ({ config: {} })
