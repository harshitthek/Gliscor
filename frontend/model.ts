export type Action = 'volume' | 'brightness' | 'off'
export type Edge = 'left' | 'right'
type Point = { id: number; x: number; y: number }
export type Calibration = {
  side: Edge
  samples: { x: number; y: number; travel: number; min_width: number }[]
  message: string | null
}
type Tuning = {
  width: number
  sensitivity: number
  reverse: boolean
}
type EdgeSettings = Tuning & { action: Action }
export type Shortcut = { ctrl: boolean; alt: boolean; shift: boolean; key: number }
type Chord = { shortcut: Shortcut }
export type ZoneAction = Action | 'tracks' | 'play_pause' | 'mute' | 'seek' | Chord
export type Zones = Record<'top' | 'bottom', ZoneAction> &
  Record<'lower_left' | 'lower_right', Action> & { corners: boolean }
export type Region = {
  strip: Edge | 'top' | 'bottom'
  segment: 'whole' | 'upper' | 'lower'
  axis: 'horizontal' | 'vertical'
  x: number
  y: number
  width: number
  height: number
  tuning: Tuning & { action: ZoneAction }
}
export type ZonePreview = {
  options: Zones
  regions: Region[]
  active: number | null
  corner: { side: Edge; end: 'top' | 'bottom'; kind: 'tap' | 'hold' } | null
  media: {
    command: 'next' | 'previous' | 'play_pause' | 'mute' | 'seek_back' | 'seek_forward' | Chord
    count: number
  } | null
}
export const emptyZones: Zones = {
  top: 'off',
  bottom: 'off',
  lower_left: 'off',
  lower_right: 'off',
  corners: false,
}
export type HoldRule = { enabled: boolean; travel: number; delay_ms: number }
type CursorOptions = Record<Edge, HoldRule> & { horizontal: boolean }
export const defaultCursor: CursorOptions = {
  left: { enabled: true, travel: 4, delay_ms: 0 },
  right: { enabled: true, travel: 4, delay_ms: 0 },
  horizontal: true,
}
export type Settings = Record<Edge, EdgeSettings> & {
  zones?: Zones
  cursor?: CursorOptions
  linked: boolean
  startup: boolean
  remember_live: boolean
  indicator: boolean
  hold: boolean
  typing_ms: number
}
export type Snapshot = {
  settings: Settings
  preview: Settings | null
  calibration: Calibration | null
  zones: ZonePreview | null
  layout?: ZonePreview | null
  command_error?: string | null
  preview_epoch: number
  feedback: string | null
  live: boolean
  status: string
  volume: number | null
  brightness: number | null
  reading: boolean
  muted: boolean
  hold_available: boolean
  hold_ready: boolean
  recovery: boolean
  edge: Edge | null
  touches: Point[]
  error: string | null
}

export const defaults: Settings = {
  left: { action: 'volume', width: 12, sensitivity: 3, reverse: false },
  right: { action: 'brightness', width: 12, sensitivity: 3, reverse: false },
  linked: false,
  startup: false,
  remember_live: false,
  indicator: true,
  hold: false,
  typing_ms: 0,
}
export const initial: Snapshot = {
  settings: defaults,
  preview: null,
  calibration: null,
  zones: null,
  preview_epoch: 0,
  feedback: null,
  live: false,
  status: 'Waiting for touch',
  volume: 50,
  brightness: 50,
  edge: null,
  touches: [],
  error: null,
  muted: false,
  hold_available: false,
  hold_ready: false,
  recovery: false,
  reading: false,
}

export function swap(settings: Settings): Settings {
  return {
    ...settings,
    left: { ...settings.left, action: settings.right.action },
    right: { ...settings.right, action: settings.left.action },
  }
}

export function tune(settings: Settings, side: Edge, changes: Partial<Tuning>): Settings {
  const next = { ...settings[side], ...changes }
  const result = { ...settings, [side]: next }
  if (settings.linked) {
    const other = side === 'left' ? 'right' : 'left'
    result[other] = { ...next, action: settings[other].action }
  }
  return result
}

export function toggleLink(settings: Settings, source: Edge): Settings {
  return settings.linked ? { ...settings, linked: false } : tune({ ...settings, linked: true }, source, {})
}

function tuneOne(settings: Settings, side: Edge, changes: Partial<Tuning>): Settings {
  const next = { ...settings[side], ...changes }
  if (sameEdge(settings[side], next)) return settings
  return { ...settings, linked: false, [side]: next }
}

export function resetEdge(settings: Settings, side: Edge): Settings {
  const { width, sensitivity, reverse } = defaults[side]
  return tuneOne(settings, side, { width, sensitivity, reverse })
}

function sameEdge(a: EdgeSettings, b: EdgeSettings) {
  return (
    a.action === b.action && a.width === b.width && a.sensitivity === b.sensitivity && a.reverse === b.reverse
  )
}

function sameBinding(a: ZoneAction, b: ZoneAction): boolean {
  if (typeof a === 'string' || typeof b === 'string') return a === b
  const x = a.shortcut
  const y = b.shortcut
  return x.ctrl === y.ctrl && x.alt === y.alt && x.shift === y.shift && x.key === y.key
}

export function sameZones(a = emptyZones, b = emptyZones): boolean {
  return (
    sameBinding(a.top, b.top) &&
    sameBinding(a.bottom, b.bottom) &&
    a.lower_left === b.lower_left &&
    a.lower_right === b.lower_right &&
    a.corners === b.corners
  )
}

export function sameCursor(a = defaultCursor, b = defaultCursor) {
  function sameRule(x: HoldRule, y: HoldRule) {
    return x.enabled === y.enabled && x.travel === y.travel && x.delay_ms === y.delay_ms
  }
  return sameRule(a.left, b.left) && sameRule(a.right, b.right) && a.horizontal === b.horizontal
}

export function sameSettings(a: Settings, b: Settings): boolean {
  return (
    sameZones(a.zones, b.zones) &&
    sameEdge(a.left, b.left) &&
    sameEdge(a.right, b.right) &&
    a.linked === b.linked &&
    a.startup === b.startup &&
    a.remember_live === b.remember_live &&
    a.indicator === b.indicator &&
    a.hold === b.hold &&
    sameCursor(a.cursor, b.cursor) &&
    a.typing_ms === b.typing_ms
  )
}

// The standalone browser demo has no IPC access. Desktop gestures run entirely in Rust.
export function demoEdge(x: number, settings: Settings): Edge | null {
  if (!(x >= 0 && x <= 1)) return null
  const edge =
    x <= settings.left.width / 100 ? 'left' : x >= (100 - settings.right.width) / 100 ? 'right' : null
  return edge && settings[edge].action !== 'off' ? edge : null
}

// Same whole steps from touch-down as Gesture::advance in gesture.rs.
const units = [60000, 45000, 32000, 24000, 18000]

export function calibrationWidth(session: Calibration) {
  const { side, samples } = session
  if (
    samples.length !== 3 ||
    samples.some(
      s =>
        !s ||
        !Number.isFinite(s.x) ||
        s.x < 0 ||
        s.x > 1 ||
        !Number.isInteger(s.min_width) ||
        s.min_width < 6 ||
        s.min_width > 22
    )
  )
    return null
  // Rust checks the deepest point against its drift allowance. Starts must
  // also fit the strip itself, where there is no allowance.
  const minimum = Math.max(...samples.map(s => s.min_width))
  for (let width = minimum; width <= 22; width++) {
    const limit = Math.fround((side === 'left' ? width : 100 - width) / 100)
    if (samples.every(({ x }) => (side === 'left' ? Math.fround(x) <= limit : Math.fround(x) >= limit)))
      return width
  }
  return null
}

export function proposeCalibration(settings: Settings, session: Calibration, points: number) {
  const width = calibrationWidth(session)
  if (!width || !Number.isInteger(points) || points < 1 || points > 50) return null
  const { side, samples } = session
  if (
    samples.some(
      ({ y, travel }) => !Number.isFinite(y) || y < 0 || y > 1 || !Number.isFinite(travel) || travel > 1
    )
  )
    return null
  // Reconstruct Rust's f32 travel and f32 product before rounding to whole units.
  const distances = samples.map(s => Math.round(Math.fround(Math.fround(s.travel) * 1_000_000)))
  if (distances.some(d => d < 100000)) return null
  const median = distances.sort((a, b) => a - b)[1]
  const change = (speed: number) => 2 * Math.trunc(median / units[speed - 1])
  let sensitivity = settings[side].sensitivity
  for (let speed = 1; speed <= units.length; speed++) {
    if (Math.abs(change(speed) - points) < Math.abs(change(sensitivity) - points)) sensitivity = speed
  }
  return {
    settings: tuneOne(settings, side, { width, sensitivity }),
    travel: median / 1_000_000,
    achievable: change(sensitivity),
  }
}

export function demoSwipe(level: number, settings: Tuning) {
  const step = units[settings.sensitivity - 1]
  let active = false
  let previous = 0
  return (travel: number) => {
    const distance = Math.round(Math.abs(travel) * 1_000_000) * Math.sign(travel)
    if (!active && Math.abs(distance) < 40000) return level
    active = true
    const total = Math.trunc(distance / step)
    const delta = (total - previous) * (settings.reverse ? -2 : 2)
    previous = total
    level = Math.min(100, Math.max(0, level + delta))
    return level
  }
}
