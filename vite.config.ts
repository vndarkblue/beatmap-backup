import { defineConfig, type Plugin } from 'vite'
import vue from '@vitejs/plugin-vue'
import tailwindcss from '@tailwindcss/vite'
import path from 'node:path'

function vuePluginForEnv(): Plugin {
  const base = vue()
  if (!process.env.VITEST) return base
  return {
    ...base,
    load(id, opt) {
      const fn = typeof base.load === 'function' ? base.load : base.load?.handler
      return fn?.call(this, id, { ...opt, ssr: false })
    },
    transform(code, id, opt) {
      const fn = typeof base.transform === 'function' ? base.transform : base.transform?.handler
      return fn?.call(this, code, id, { ...opt, ssr: false })
    }
  }
}

const host = process.env.TAURI_DEV_HOST

// https://vitejs.dev/config/
export default defineConfig({
  plugins: [
    vuePluginForEnv(),
    tailwindcss()
  ],
  resolve: {
    alias: {
      '@': path.resolve(__dirname, './src'),
      '@renderer': path.resolve(__dirname, './src')
    }
  },
  clearScreen: false,
  define: {
    __APP_VERSION__: JSON.stringify('0.1.0')
  },
  server: {
    port: 5173,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: 'ws',
          host,
          port: 1421
        }
      : undefined,
    watch: {
      ignored: [
        '**/src-tauri/**',
        '**/target/**',
        '**/crates/**',
        '**/sidecars/**',
        '**/.agents/**',
        '**/scratch/**',
        '**/tests/**'
      ]
    }
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    target: ['es2021', 'chrome100', 'safari13']
  }
})
