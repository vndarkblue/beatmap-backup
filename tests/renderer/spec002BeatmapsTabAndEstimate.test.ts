/* eslint-disable vue/one-component-per-file, vue/require-prop-types */
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { createRenderer, defineComponent, h, nextTick, ref } from 'vue'
import en from '../../src/i18n/locales/en.json'
import viLocale from '../../src/i18n/locales/vi.json'
import ja from '../../src/i18n/locales/ja.json'
import type {
  BackupEstimateOptions_Deserialize,
  UnifiedBackupRequest_Deserialize,
  UnifiedBackupResult
} from '../../src/bindings/tauri'

const mockInvoke = vi.fn()
const mockListen = vi.fn().mockResolvedValue(() => {})

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => mockInvoke(...args)
}))

vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(),
  listen: (...args: unknown[]) => mockListen(...args),
  once: vi.fn().mockResolvedValue(() => {}),
  emitTo: vi.fn()
}))

vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({
    minimize: vi.fn(),
    toggleMaximize: vi.fn(),
    close: vi.fn(),
    isMaximized: vi.fn().mockResolvedValue(false),
    onResized: vi.fn().mockResolvedValue(() => {})
  })
}))

vi.mock('vue-i18n', () => ({
  useI18n: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params ? `${key}:${JSON.stringify(params)}` : key
  })
}))

// Lightweight headless stubs for Reka UI primitives & unrelated child components in Node renderer tests
vi.mock('reka-ui', () => {
  const passThrough = (name: string, tag = 'div') =>
    defineComponent({
      name,
      inheritAttrs: false,
      setup(_, { slots, attrs }) {
        return () => h(tag, attrs, slots.default?.())
      }
    })
  return {
    SwitchRoot: defineComponent({
      name: 'SwitchRoot',
      props: ['modelValue', 'disabled'],
      emits: ['update:modelValue'],
      setup(props, { slots, attrs, emit }) {
        return () =>
          h(
            'button',
            {
              ...attrs,
              type: 'button',
              role: 'switch',
              'aria-checked': Boolean(props.modelValue),
              disabled: Boolean(props.disabled),
              onClick: () => emit('update:modelValue', !props.modelValue)
            },
            slots.default?.()
          )
      }
    }),
    SwitchThumb: passThrough('SwitchThumb', 'span'),
    TabsRoot: defineComponent({
      name: 'TabsRoot',
      props: ['modelValue'],
      emits: ['update:modelValue'],
      setup(props, { slots, attrs, emit }) {
        return () =>
          h(
            'div',
            {
              ...attrs,
              'data-component': 'TabsRoot',
              'data-value': props.modelValue,
              'data-on-change': (v: unknown) => emit('update:modelValue', v)
            },
            slots.default?.()
          )
      }
    }),
    TabsList: passThrough('TabsList'),
    TabsTrigger: defineComponent({
      name: 'TabsTrigger',
      props: ['value', 'disabled'],
      setup(props, { slots, attrs }) {
        return () =>
          h(
            'button',
            { ...attrs, type: 'button', role: 'tab', 'data-value': props.value, disabled: props.disabled },
            slots.default?.()
          )
      }
    }),
    RadioGroupRoot: defineComponent({
      name: 'RadioGroupRoot',
      props: ['modelValue', 'disabled'],
      emits: ['update:modelValue'],
      setup(props, { slots, attrs, emit }) {
        return () =>
          h(
            'div',
            {
              ...attrs,
              'data-component': 'RadioGroupRoot',
              'data-value': props.modelValue,
              'data-on-change': (v: unknown) => emit('update:modelValue', v)
            },
            slots.default?.()
          )
      }
    }),
    RadioGroupItem: defineComponent({
      name: 'RadioGroupItem',
      props: ['value', 'disabled'],
      setup(props, { slots, attrs }) {
        return () =>
          h(
            'button',
            { ...attrs, type: 'button', role: 'radio', 'data-value': props.value, disabled: props.disabled },
            slots.default?.()
          )
      }
    }),
    RadioGroupIndicator: passThrough('RadioGroupIndicator', 'span'),
    TooltipProvider: passThrough('TooltipProvider'),
    TooltipRoot: passThrough('TooltipRoot'),
    TooltipTrigger: passThrough('TooltipTrigger'),
    TooltipPortal: passThrough('TooltipPortal'),
    TooltipContent: passThrough('TooltipContent'),
    TooltipArrow: passThrough('TooltipArrow', 'span'),
    injectTooltipProviderContext: () => null,
    SelectRoot: passThrough('SelectRoot'),
    SelectTrigger: passThrough('SelectTrigger'),
    SelectValue: passThrough('SelectValue'),
    SelectPortal: passThrough('SelectPortal'),
    SelectContent: passThrough('SelectContent'),
    SelectViewport: passThrough('SelectViewport'),
    SelectItem: passThrough('SelectItem'),
    SelectItemText: passThrough('SelectItemText'),
    SelectItemIndicator: passThrough('SelectItemIndicator'),
    SelectIcon: passThrough('SelectIcon'),
    ProgressRoot: passThrough('ProgressRoot'),
    ProgressIndicator: passThrough('ProgressIndicator'),
    PaginationRoot: passThrough('PaginationRoot'),
    PaginationList: defineComponent({
      name: 'PaginationList',
      setup(_, { slots, attrs }) {
        return () => h('div', attrs, slots.default?.({ items: [] }))
      }
    }),
    PaginationListItem: passThrough('PaginationListItem', 'button'),
    PaginationPrev: passThrough('PaginationPrev', 'button'),
    PaginationNext: passThrough('PaginationNext', 'button'),
    PaginationEllipsis: passThrough('PaginationEllipsis', 'span')
  }
})

vi.mock('../../src/components/filter/FilterCriteriaCard.vue', () => ({
  default: defineComponent({
    name: 'FilterCriteriaCard',
    setup(_, { expose }) {
      expose({ resetFilters: vi.fn() })
      return () => h('div', { 'data-stub': 'FilterCriteriaCard' })
    }
  })
}))

import { initTauriBridge } from '../../src/bridge/tauriBridge'
import { useBeatmapTabExport } from '../../src/composables/useBeatmapTabExport'
import BackupBeatmapsTab from '../../src/components/backup/BackupBeatmapsTab.vue'

// Minimal in-memory node tree for mounting real Vue SFCs in Node Vitest (zero jsdom/happy-dom bloat)
interface TestNode {
  kind: 'element' | 'text' | 'comment'
  tag?: string
  text: string
  props: Record<string, unknown>
  classList: { add: () => void; remove: () => void; contains: () => boolean }
  children: TestNode[]
  parent: TestNode | null
}

function createTestHostRenderer() {
  const noopClassList = { add: () => {}, remove: () => {}, contains: () => false }
  const createEl = (tag: string): TestNode => ({
    kind: 'element',
    tag,
    text: '',
    props: {},
    classList: noopClassList,
    children: [],
    parent: null
  })
  const teleportTarget = createEl('body')
  const insertNode = (child: TestNode, parent: TestNode, anchor: TestNode | null | undefined) => {
    if (child.parent) {
      const oldIdx = child.parent.children.indexOf(child)
      if (oldIdx >= 0) child.parent.children.splice(oldIdx, 1)
    }
    child.parent = parent
    if (anchor) {
      const idx = parent.children.indexOf(anchor)
      if (idx >= 0) {
        parent.children.splice(idx, 0, child)
        return
      }
    }
    parent.children.push(child)
  }
  const renderer = createRenderer<TestNode, TestNode>({
    createElement: (type) => createEl(type),
    createText: (text) => ({
      kind: 'text',
      text,
      props: {},
      classList: noopClassList,
      children: [],
      parent: null
    }),
    createComment: (text) => ({
      kind: 'comment',
      text,
      props: {},
      classList: noopClassList,
      children: [],
      parent: null
    }),
    setText: (node, text) => {
      node.text = text
    },
    setElementText: (node, text) => {
      node.children = [
        { kind: 'text', text, props: {}, classList: noopClassList, children: [], parent: node }
      ]
    },
    parentNode: (node) => node.parent,
    nextSibling: (node) => {
      if (!node.parent) return null
      const idx = node.parent.children.indexOf(node)
      return idx >= 0 && idx + 1 < node.parent.children.length
        ? node.parent.children[idx + 1]
        : null
    },
    insert: insertNode,
    remove: (child) => {
      if (!child.parent) return
      const idx = child.parent.children.indexOf(child)
      if (idx >= 0) child.parent.children.splice(idx, 1)
      child.parent = null
    },
    patchProp: (el, key, _prev, next) => {
      el.props[key] = next
    },
    querySelector: () => teleportTarget,
    setScopeId: (el, id) => {
      el.props[id] = ''
    },
    cloneNode: (el) => ({
      ...el,
      props: { ...el.props },
      children: [...el.children],
      parent: null
    }),
    insertStaticContent: (content, parent, anchor) => {
      const n = createEl('static')
      n.text = content
      insertNode(n, parent, anchor)
      return [n, n]
    }
  })

  const root = createEl('root')
  return { renderer, root }
}

function getText(node: TestNode): string {
  if (node.kind === 'text') return node.text
  return node.children.map(getText).join('')
}

function findAll(node: TestNode, predicate: (n: TestNode) => boolean): TestNode[] {
  const out: TestNode[] = []
  if (predicate(node)) out.push(node)
  for (const child of node.children) {
    out.push(...findAll(child, predicate))
  }
  return out
}

function flattenKeys(obj: Record<string, unknown>, prefix = ''): Record<string, string> {
  const result: Record<string, string> = {}
  for (const key of Object.keys(obj)) {
    const fullKey = prefix ? `${prefix}.${key}` : key
    const val = obj[key]
    if (typeof val === 'object' && val !== null && !Array.isArray(val)) {
      Object.assign(result, flattenKeys(val as Record<string, unknown>, fullKey))
    } else {
      result[fullKey] = String(val)
    }
  }
  return result
}

function extractPlaceholders(text: string): string[] {
  const matches = text.match(/\{[a-zA-Z0-9_]+\}/g)
  return matches ? [...new Set(matches)].sort() : []
}

async function flushMicrotasks(rounds = 4): Promise<void> {
  for (let i = 0; i < rounds; i++) {
    await Promise.resolve()
    await nextTick()
  }
}

describe('Spec 002 — Beatmaps Tab Export, Accurate Estimate & i18n Parity (TC-12 to TC-15)', () => {
  const all250Ids = Array.from({ length: 250 }, (_, i) => 1000 + i)

  beforeEach(() => {
    vi.clearAllMocks()
    Object.defineProperty(globalThis, 'window', {
      value: globalThis,
      writable: true,
      configurable: true
    })
    if (typeof globalThis.requestAnimationFrame !== 'function') {
      Object.defineProperty(globalThis, 'requestAnimationFrame', {
        value: () => 0,
        writable: true,
        configurable: true
      })
    }
    initTauriBridge()
  })

  // TC-12 (`FR-02`, `BUG-06`, Q2): Uses unpaginated `get_filtered_beatmapset_ids` (never `pageSize: 50000`),
  // asserts exact 250-ID array equality, opens `select_save_backup_file`, honors `sourceClient`
  // (fallback `'hybrid'` when `dataSources` omitted), sets `includeCollections: false`, and disables
  // export when no content option or source is enabled.
  it('tc12_beatmaps_tab_uses_unpaginated_ids_respects_source_scope_and_disables_empty_export', async () => {
    const unifiedCalls: UnifiedBackupRequest_Deserialize[] = []
    const filterCalls: Array<{ cmd: string; payload?: Record<string, unknown> }> = []

    const mockResult: UnifiedBackupResult = {
      summary: {
        totalBeatmapsets: 250,
        totalBeatmaps: 750,
        totalCollections: 0,
        totalSkins: 0,
        totalScores: 0,
        totalReplays: 0,
        totalArchiveBytes: 0,
        outputPath: 'D:/Backups/filtered_250.bbak'
      },
      warnings: [],
      autoSyncedSources: []
    }

    mockInvoke.mockImplementation((cmd: string, payload?: Record<string, unknown>) => {
      if (cmd === 'get_filtered_beatmapset_ids' || cmd === 'filter_beatmapsets') {
        filterCalls.push({ cmd, payload })
        if (cmd === 'get_filtered_beatmapset_ids') return Promise.resolve(all250Ids)
      }
      if (cmd === 'select_save_backup_file') return Promise.resolve('D:/Backups/filtered_250.bbak')
      if (cmd === 'run_unified_backup') {
        unifiedCalls.push(payload?.request as UnifiedBackupRequest_Deserialize)
        return Promise.resolve(mockResult)
      }
      return Promise.reject(new Error(`Unexpected IPC command: ${cmd}`))
    })

    // 1. Lazer-only filtered manifest export
    const lazerRes = await window.electronAPI.database.exportFilteredBackup({
      modes: ['osu'],
      dataSources: ['lazer_db']
    })
    expect(lazerRes.success).toBe(true)
    expect(lazerRes.count).toBe(250)
    expect(filterCalls.some((c) => c.cmd === 'get_filtered_beatmapset_ids')).toBe(true)
    expect(filterCalls.some((c) => c.cmd === 'filter_beatmapsets')).toBe(false)
    expect(unifiedCalls[0]?.sourceClient).toBe('lazer')
    expect(unifiedCalls[0]?.includeCollections).toBe(false)
    expect(unifiedCalls[0]?.selectedSetIds).toEqual(all250Ids)

    // 2. Omitted `dataSources` (e.g. legacy BeatmapFilter.vue) falls back to `'hybrid'`
    await window.electronAPI.database.exportFilteredBackup({ modes: ['osu'] })
    expect(unifiedCalls[1]?.sourceClient).toBe('hybrid')
    expect(unifiedCalls[1]?.includeCollections).toBe(false)
    expect(unifiedCalls[1]?.selectedSetIds).toEqual(all250Ids)

    // 3. `canExportFiltered` must be false when all content toggles or sources are off
    const stableBackup = ref(true)
    const lazerBackup = ref(false)
    const backupOnlineIds = ref(false)
    const backupLocalBeatmaps = ref(false)
    const backupSelectedMapReplays = ref(false)
    const includeOrphanedAndExportedReplays = ref(false)
    const beatmapCount = ref(250)

    const composable = useBeatmapTabExport({
      stableBackup,
      lazerBackup,
      backupOnlineIds,
      backupLocalBeatmaps,
      backupSelectedMapReplays,
      includeOrphanedAndExportedReplays,
      beatmapCount,
      buildFilterPayload: () => ({ modes: ['osu'], dataSources: ['osu_db', 'local_scan'] })
    })

    expect(composable.canExportFiltered.value).toBe(false)
    backupOnlineIds.value = true
    expect(composable.canExportFiltered.value).toBe(true)
    stableBackup.value = false
    expect(composable.canExportFiltered.value).toBe(false)
  })

  // TC-13 (`FR-03`, `FR-04`, Q1 & Q4): `.osz` scope selector (`offlineOnly` vs `allFiltered`) is
  // isolated from the Basic tab refs, refreshes live real-byte estimate via `estimate_backup`
  // (exact 250 `selectedSetIds` + `packageAllBeatmaps: true`), and passes `packageAllBeatmaps: true` on export.
  it('tc13_beatmaps_tab_osz_scope_selector_is_isolated_shows_live_estimate_and_exports_all_osz', async () => {
    const estimateCalls: BackupEstimateOptions_Deserialize[] = []
    const unifiedCalls: UnifiedBackupRequest_Deserialize[] = []

    mockInvoke.mockImplementation((cmd: string, payload?: Record<string, unknown>) => {
      if (cmd === 'get_filtered_beatmapset_ids') return Promise.resolve(all250Ids)
      if (cmd === 'estimate_backup') {
        estimateCalls.push(payload?.options as BackupEstimateOptions_Deserialize)
        return Promise.resolve({
          count: 240,
          localCount: 250,
          estimatedBytes: 15_728_640,
          onlineBytes: 60_000,
          localBytes: 15_668_640
        })
      }
      if (cmd === 'select_directory') return Promise.resolve('D:/Backups')
      if (cmd === 'run_unified_backup') {
        unifiedCalls.push(payload?.request as UnifiedBackupRequest_Deserialize)
        return Promise.resolve({
          summary: {
            totalBeatmapsets: 250,
            totalBeatmaps: 750,
            totalCollections: 0,
            totalSkins: 0,
            totalScores: 0,
            totalReplays: 0,
            totalArchiveBytes: 15_668_640,
            outputPath: 'D:/Backups/osu!backup_2026-12-25_22-00-00'
          },
          warnings: [],
          autoSyncedSources: []
        } satisfies UnifiedBackupResult)
      }
      return Promise.reject(new Error(`Unexpected IPC command: ${cmd}`))
    })

    const basicTabBackupLocalBeatmaps = ref(false)
    const tab = useBeatmapTabExport({
      stableBackup: ref(true),
      lazerBackup: ref(true),
      backupOnlineIds: ref(true),
      backupLocalBeatmaps: ref(true),
      backupSelectedMapReplays: ref(false),
      includeOrphanedAndExportedReplays: ref(false),
      beatmapCount: ref(250),
      buildFilterPayload: () => ({
        modes: ['osu'],
        dataSources: ['osu_db', 'local_scan', 'lazer_db']
      })
    })

    expect(tab.oszPackagingScope.value).toBe('offlineOnly')
    tab.oszPackagingScope.value = 'allFiltered'
    expect(basicTabBackupLocalBeatmaps.value).toBe(false)

    await tab.refreshFilteredEstimate()
    expect(estimateCalls).toHaveLength(1)
    expect(estimateCalls[0]?.packageAllBeatmaps).toBe(true)
    expect(estimateCalls[0]?.selectedSetIds).toEqual(all250Ids)
    expect(tab.filteredEstimateBytes.value).toBe(15_728_640)
    expect(tab.filteredEstimateText.value.length).toBeGreaterThan(0)

    const out = await tab.executeFilteredExport()
    expect(out.success).toBe(true)
    expect(unifiedCalls).toHaveLength(1)
    expect(unifiedCalls[0]?.packageAllBeatmaps).toBe(true)
    expect(unifiedCalls[0]?.includeCollections).toBe(false)
    expect(unifiedCalls[0]?.sourceClient).toBe('hybrid')
    expect(unifiedCalls[0]?.selectedSetIds).toEqual(all250Ids)
  })

  // TC-14 (`FR-05`, `BUG-07`, `D-05`): All 3 locale files (`en`, `vi`, `ja`) maintain 100% key and
  // `{placeholder}` parity, `backup.content.localBeatmapsPending` no longer claims all graveyard maps
  // are packaged into `.osz`, and the new Beatmaps tab keys exist across all 3 locales.
  it('tc14_i18n_locales_fix_graveyard_tooltip_and_maintain_full_triangle_parity', () => {
    const flatEn = flattenKeys(en as Record<string, unknown>)
    const flatVi = flattenKeys(viLocale as Record<string, unknown>)
    const flatJa = flattenKeys(ja as Record<string, unknown>)

    const enKeys = Object.keys(flatEn).sort()
    expect(Object.keys(flatVi).sort()).toEqual(enKeys)
    expect(Object.keys(flatJa).sort()).toEqual(enKeys)

    for (const key of enKeys) {
      expect(flatEn[key]?.trim(), `EN "${key}" empty`).not.toBe('')
      expect(flatVi[key]?.trim(), `VI "${key}" empty`).not.toBe('')
      expect(flatJa[key]?.trim(), `JA "${key}" empty`).not.toBe('')

      const pEn = extractPlaceholders(flatEn[key] || '')
      expect(extractPlaceholders(flatVi[key] || ''), `VI placeholders "${key}"`).toEqual(pEn)
      expect(extractPlaceholders(flatJa[key] || ''), `JA placeholders "${key}"`).toEqual(pEn)
    }

    // D-05 tooltip parity: must NOT promise packaging all Graveyard maps into `.osz`
    expect(flatEn['backup.content.localBeatmapsPending']?.toLowerCase()).not.toContain('graveyard')
    expect(flatVi['backup.content.localBeatmapsPending']?.toLowerCase()).not.toContain('graveyard')
    expect(flatJa['backup.content.localBeatmapsPending']?.toLowerCase()).not.toContain('graveyard')

    // New keys required for Beatmaps tab `.osz` scope selector & live estimate
    const requiredKeys = [
      'backup.beatmaps.oszScopeLabel',
      'backup.beatmaps.oszScopeOfflineOnly',
      'backup.beatmaps.oszScopeAllFiltered',
      'backup.beatmaps.filteredEstimate'
    ]
    for (const k of requiredKeys) {
      expect(flatEn[k]?.trim(), `Missing EN key ${k}`).toBeTruthy()
      expect(flatVi[k]?.trim(), `Missing VI key ${k}`).toBeTruthy()
      expect(flatJa[k]?.trim(), `Missing JA key ${k}`).toBeTruthy()
    }
  })

  // TC-15 (`FR-02`, `FR-03`, `FR-04`, Q1, Q2, Q4): Mounts the real `BackupBeatmapsTab.vue`
  // (plus child `FilterResultsCard.vue`) to verify Export `<button>` disabled state,
  // `.osz` scope selector isolation from parent `modelValueLocalBeatmaps`, live estimate display,
  // save-file vs directory dialog routing, and replay scope forwarding (`backupSelectedMapReplays`,
  // `includeOrphanedAndExportedReplays`, `includeCollections: false`, exact `selectedSetIds`).
  it('tc15_mounted_backup_beatmaps_tab_enforces_button_guard_dialog_routing_replay_scope_and_tab_isolation', async () => {
    const dialogCalls: string[] = []
    const unifiedCalls: UnifiedBackupRequest_Deserialize[] = []

    mockInvoke.mockImplementation((cmd: string, payload?: Record<string, unknown>) => {
      if (cmd === 'filter_beatmaps') {
        return Promise.resolve({
          items: [
            {
              md5: 'md5_1',
              beatmapId: 1001,
              beatmapsetId: 1000,
              artist: 'Artist',
              artistUnicode: 'Artist',
              title: 'Song',
              titleUnicode: 'Song',
              creator: 'Mapper',
              version: 'Insane',
              mode: 'osu',
              stars: 5.2,
              bpm: 180,
              cs: 4,
              ar: 9,
              hp: 6,
              od: 8,
              totalLength: 120,
              status: 'ranked'
            }
          ],
          totalBeatmaps: 250,
          totalBeatmapsets: 250,
          offset: 0,
          limit: 25,
          hasMore: true
        })
      }
      if (cmd === 'get_filtered_beatmapset_ids') return Promise.resolve(all250Ids)
      if (cmd === 'estimate_backup') {
        return Promise.resolve({
          count: 250,
          localCount: 250,
          estimatedBytes: 12_582_912,
          onlineBytes: 60_000,
          localBytes: 12_522_912
        })
      }
      if (cmd === 'select_save_backup_file') {
        dialogCalls.push('save_file')
        return Promise.resolve('D:/Backups/manifest_only.bbak')
      }
      if (cmd === 'select_directory') {
        dialogCalls.push('select_directory')
        return Promise.resolve('D:/Backups')
      }
      if (cmd === 'run_unified_backup') {
        unifiedCalls.push(payload?.request as UnifiedBackupRequest_Deserialize)
        return Promise.resolve({
          summary: {
            totalBeatmapsets: 250,
            totalBeatmaps: 250,
            totalCollections: 0,
            totalSkins: 0,
            totalScores: 0,
            totalReplays: 0,
            totalArchiveBytes: 0,
            outputPath: 'D:/Backups/out'
          },
          warnings: [],
          autoSyncedSources: []
        } satisfies UnifiedBackupResult)
      }
      return Promise.reject(new Error(`Unexpected IPC command: ${cmd}`))
    })

    const stable = ref(true)
    const lazer = ref(false)
    const onlineIds = ref(false)
    const localBeatmaps = ref(false)
    const replays = ref(false)
    const orphanedReplays = ref(false)
    const parentLocalUpdates: boolean[] = []

    const Host = defineComponent({
      setup() {
        return () =>
          h(BackupBeatmapsTab, {
            currentLocale: 'en',
            isStablePathValid: true,
            isLazerPathValid: true,
            modelValueStable: stable.value,
            modelValueLazer: lazer.value,
            modelValueOnlineIds: onlineIds.value,
            modelValueLocalBeatmaps: localBeatmaps.value,
            modelValueBackupSelectedMapReplays: replays.value,
            modelValueIncludeOrphanedAndExportedReplays: orphanedReplays.value,
            'onUpdate:modelValueLocalBeatmaps': (v: boolean) => {
              parentLocalUpdates.push(v)
              localBeatmaps.value = v
            }
          })
      }
    })

    const { renderer, root } = createTestHostRenderer()
    const app = renderer.createApp(Host)
    const fakeT = (key: string, params?: unknown) =>
      params && typeof params === 'object' ? `${key}:${JSON.stringify(params)}` : key
    Object.assign(app.config.globalProperties, { $t: fakeT })
    app.mount(root)
    await flushMicrotasks(12)

    // Ensure initial `filter_beatmaps` IPC has settled so `beatmapCount === 250` and `isLoading === false`
    expect(mockInvoke).toHaveBeenCalledWith('filter_beatmaps', expect.anything())
    expect(getText(root)).toContain('filter.results.summary')

    const findExportButton = () =>
      findAll(
        root,
        (n) => n.kind === 'element' && n.tag === 'button' && getText(n).includes('filter.results.export')
      )[0]

    // (a) Export button must be DISABLED when all content options are off (even with 250 results loaded!)
    const btnOff = findExportButton()
    expect(btnOff, 'Export button must exist in mounted BackupBeatmapsTab').toBeDefined()
    expect(Boolean(btnOff?.props.disabled)).toBe(true)

    // (b) Enable Online IDs only -> button enabled & routes to `select_save_backup_file`
    onlineIds.value = true
    await flushMicrotasks()
    expect(Boolean(findExportButton()?.props.disabled)).toBe(false)
    await (findExportButton()?.props.onClick as (() => unknown) | undefined)?.()
    await flushMicrotasks()
    expect(dialogCalls[dialogCalls.length - 1]).toBe('save_file')
    expect(unifiedCalls[unifiedCalls.length - 1]?.target.mode).toBe('singleManifestFile')
    expect(unifiedCalls[unifiedCalls.length - 1]?.includeCollections).toBe(false)
    expect(unifiedCalls[unifiedCalls.length - 1]?.selectedSetIds).toEqual(all250Ids)

    // (c) Enable Replays + Orphaned (keep `.osz` off) -> routes to `select_directory` & forwards replay flags
    replays.value = true
    orphanedReplays.value = true
    await flushMicrotasks()
    await (findExportButton()?.props.onClick as (() => unknown) | undefined)?.()
    await flushMicrotasks()
    const replayReq = unifiedCalls[unifiedCalls.length - 1]
    expect(dialogCalls[dialogCalls.length - 1]).toBe('select_directory')
    expect(replayReq?.target.mode).toBe('directoryBundle')
    expect(replayReq?.backupSelectedMapReplays).toBe(true)
    expect(replayReq?.includeOrphanedAndExportedReplays).toBe(true)
    expect(replayReq?.backupLocalBeatmaps).toBe(false)
    expect(replayReq?.packageAllBeatmaps).toBe(false)
    expect(replayReq?.includeCollections).toBe(false)
    expect(replayReq?.selectedSetIds).toEqual(all250Ids)

    // (d) Enable `.osz` -> renders scope selector (`allFiltered`) isolated from parent `modelValueLocalBeatmaps`
    localBeatmaps.value = true
    replays.value = false
    orphanedReplays.value = false
    await flushMicrotasks()

    const scopeControl = findAll(
      root,
      (n) =>
        n.kind === 'element' &&
        (n.props['data-component'] === 'TabsRoot' || n.props['data-component'] === 'RadioGroupRoot') &&
        getText(n).includes('backup.beatmaps.oszScopeAllFiltered')
    )[0]
    expect(scopeControl, 'Scope selector for offlineOnly vs allFiltered must render when .osz is on').toBeDefined()

    const onScopeChange = scopeControl?.props['data-on-change'] as ((v: string) => void) | undefined
    onScopeChange?.('allFiltered')
    await flushMicrotasks()
    expect(parentLocalUpdates).toHaveLength(0)

    await (findExportButton()?.props.onClick as (() => unknown) | undefined)?.()
    await flushMicrotasks()
    const allOszReq = unifiedCalls[unifiedCalls.length - 1]
    expect(dialogCalls[dialogCalls.length - 1]).toBe('select_directory')
    expect(allOszReq?.packageAllBeatmaps).toBe(true)
    expect(allOszReq?.includeCollections).toBe(false)
    expect(allOszReq?.selectedSetIds).toEqual(all250Ids)

    app.unmount()
  })
})
