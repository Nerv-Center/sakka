import { createApp, h } from 'vue'
import { createRouter, createWebHistory, RouterView } from 'vue-router'
import EditorGateway from '../../src/pages/editor/EditorGateway.vue'
import { fixture } from './gateway-leave/editor'
import { logout } from './gateway-leave/auth'

const router = createRouter({ history: createWebHistory(), routes: [
  { path: '/home', component: { render: () => h('p', 'Home') } },
  { path: '/write/:space?/:category?/:slug?', component: EditorGateway },
  { path: '/:rest(.*)*', redirect: '/home' },
] })
createApp({ render: () => h(RouterView) }).use(router).mount('#app')
;(window as Window & { gateway?: unknown }).gateway = { ...fixture, logout, push: (path: string) => router.push(path).then(failure => failure ? String(failure.type) : null),
  path: () => router.currentRoute.value.fullPath }
