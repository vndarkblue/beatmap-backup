import '@fontsource-variable/inter'
import '@fontsource-variable/noto-sans-jp'
import { initTauriBridge } from './bridge/tauriBridge'

// Initialize Tauri IPC compatibility bridge before mounting app
initTauriBridge()

import { createApp } from 'vue'
import App from './App.vue'
import router from './router'
import i18n from './i18n'
import { FRONTEND_DEFAULTS, STORAGE_KEYS, THEME_PREF_KEY } from '@/config/frontendConstants'
import './assets/main.css'

try {
  const savedLocale = localStorage.getItem(STORAGE_KEYS.LOCALE) || FRONTEND_DEFAULTS.LOCALE
  document.documentElement.lang = savedLocale
  const isDark = localStorage.getItem(THEME_PREF_KEY) !== 'light'
  document.documentElement.classList.toggle('theme-dark', isDark)
  document.documentElement.classList.toggle('theme-light', !isDark)
} catch {
  // Ignore storage errors on startup
}

const app = createApp(App)

app.config.errorHandler = (err, _instance, info) => {
  const errorObj = err instanceof Error ? err : new Error(String(err))
  console.error('[VueError]', errorObj)
  window.electronAPI?.system?.reportRendererError?.({
    message: errorObj.message,
    stack: errorObj.stack,
    component: typeof info === 'string' ? info : undefined
  })
}

window.addEventListener('error', (event) => {
  window.electronAPI?.system?.reportRendererError?.({
    message: event.message || 'Unknown window error',
    stack: event.error instanceof Error ? event.error.stack : undefined
  })
})

app.use(router)
app.use(i18n)
app.mount('#app')

// Preload the lightweight osu-extra icon font (3.8 KB) in the background
// so game mode icons render immediately with no fallback square-box glitch.
if ('fonts' in document) {
  void document.fonts.load('16px osu-extra')
}

// Keep the boot-shell spinner up until the initial route component finishes
// loading. Without this, the spinner disappears before Settings.vue (lazy)
// has rendered, causing a flash of empty content.
void router.isReady().then(() => {
  requestAnimationFrame(() => {
    const bootShell = document.getElementById('boot-shell')
    bootShell?.remove()
    document.documentElement.classList.remove('booting')
  })
})
