import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { ChevronDown, Sun, Volume2 } from 'lucide-react'
import { sameZones, type Region, type Snapshot, type ZoneAction, type ZonePreview, type Zones } from './model'
import { chordName, ShortcutEditor } from './shortcut'

const labels = { top: 'Top', bottom: 'Bottom', lower_left: 'Lower left', lower_right: 'Lower right' }
type Slot = keyof typeof labels
const actions = {
  volume: 'Volume',
  brightness: 'Brightness',
  off: 'Off',
  tracks: 'Tracks',
  play_pause: 'Play / pause',
  mute: 'Toggle mute',
  seek: 'Seek 10s',
}
const commands = {
  next: 'Next track',
  previous: 'Previous track',
  play_pause: actions.play_pause,
  mute: actions.mute,
  seek_back: 'Back 10s',
  seek_forward: 'Forward 10s',
}

function actionName(action: ZoneAction) {
  return typeof action === 'string' ? actions[action] : chordName(action.shortcut)
}

function instruction(action: ZoneAction, direction: string) {
  if (action === 'off') return ''
  if (typeof action === 'object') return '. Swipe either way to send once'
  if (action === 'seek') return '. Swipe left or right to seek ten seconds'
  if (action === 'tracks') return '. Swipe left for previous, right for next'
  if (action === 'play_pause' || action === 'mute') return '. Swipe either way to toggle once'
  return '. Swipe ' + direction + ' to increase'
}

function stripCaption(action: ZoneAction, horizontal: boolean, arrow: string) {
  if (action === 'off') return horizontal ? 'Off' : '–'
  if (!horizontal) return arrow
  if (typeof action === 'object') return chordName(action.shortcut)
  if (action === 'seek') return '← 10s · 10s →'
  if (action === 'tracks') return '← Previous · Next →'
  if (action === 'play_pause' || action === 'mute') return '← ' + actions[action] + ' →'
  return actions[action] + ' ' + arrow
}

function name(region: Region) {
  const edge = region.strip
  if (region.segment === 'whole') return edge[0].toUpperCase() + edge.slice(1)
  return (region.segment === 'upper' ? 'Upper ' : 'Lower ') + edge
}

function bounds({ x, y, width, height }: Pick<Region, 'x' | 'y' | 'width' | 'height'>) {
  return { left: x + '%', top: y + '%', width: width + '%', height: height + '%' }
}

function Strip({ region, selected, locked }: { region: Region; selected: boolean; locked: boolean }) {
  const {
    strip,
    segment,
    axis,
    tuning: { action, reverse },
  } = region
  const horizontal = axis === 'horizontal'
  const Icon = action === 'volume' ? Volume2 : Sun
  const direction = horizontal ? (reverse ? 'left' : 'right') : reverse ? 'down' : 'up'
  const arrow = { left: '←', right: '→', down: '↓', up: '↑' }[direction]
  const description = name(region) + ' · ' + actionName(action) + instruction(action, direction)
  const contents = (
    <>
      {!horizontal && action !== 'off' && <Icon size={15} aria-hidden />}
      <span aria-hidden>{stripCaption(action, horizontal, arrow)}</span>
    </>
  )
  const className = 'zone ' + axis + (action === 'off' ? ' off' : '') + (selected ? ' active' : '')
  if (segment === 'upper') {
    return (
      <div
        role="img"
        className={className}
        style={bounds(region)}
        aria-label={description}
        title={description + '. Change this edge in the main editor.'}
      >
        {contents}
      </div>
    )
  }
  const key = strip === 'left' ? 'lower_left' : strip === 'right' ? 'lower_right' : strip
  const edit = segment === 'whole' && !horizontal ? 'Set lower half' : 'Edit ' + labels[key].toLowerCase()
  return (
    <button
      disabled={locked}
      className={className}
      style={bounds(region)}
      aria-label={description + '. ' + edit}
      title={description + '. ' + edit}
      onClick={() => document.getElementById('zone-' + key)?.focus()}
    >
      {contents}
    </button>
  )
}

function Meter({
  action,
  view,
  active,
}: {
  action: 'volume' | 'brightness'
  view: Snapshot
  active?: Region
}) {
  const Icon = action === 'volume' ? Volume2 : Sun
  return (
    <section className={'channel' + (active?.tuning.action === action ? ' engaged' : '')}>
      <h2>{actions[action]}</h2>
      <div className="display">
        <Icon aria-hidden size={30} />
        <output aria-live="off" aria-label={actions[action] + ' preview'}>
          {view[action] == null ? (
            '—'
          ) : (
            <>
              {view[action]}
              <small>%</small>
            </>
          )}
        </output>
      </div>
    </section>
  )
}

function readout(zones: ZonePreview, active: Region | undefined, overlaps: boolean) {
  const { media, corner, options } = zones
  if (media) {
    const detail = corner
      ? labels[corner.end] + ' ' + corner.side + (corner.kind === 'tap' ? ' · Tap' : ' · Hold')
      : media.count + (media.count === 1 ? ' step' : ' steps')
    const label =
      typeof media.command === 'string' ? commands[media.command] : chordName(media.command.shortcut)
    return [label, detail]
  }
  if (active) {
    const action = active.tuning.action
    if (typeof action === 'object') return [actionName(action), 'Swipe 16% to trigger once']
    if (action === 'seek') return [name(active), 'Swipe 16% to seek 10 seconds']
    if (action === 'tracks') return [name(active), 'Swipe 16% per track']
    if (action === 'play_pause' || action === 'mute') return [actions[action], 'Swipe 16% to toggle once']
    return [name(active), actions[action]]
  }
  const title = 'Touchpad zones'
  if (options.top === 'off' && options.bottom === 'off') {
    return [title, 'Choose a top or bottom action to try a horizontal swipe.']
  }
  if (options.corners && overlaps)
    return [title, 'Tap to play or pause. Hold ½ second and lift to toggle mute.']
  if ([options.top, options.bottom].includes('tracks'))
    return [title, 'Swipe 16% of the pad width per track.']
  return [title, overlaps ? 'In a striped corner, swipe straight along either edge.' : 'Swipe along a strip.']
}

export function LayoutFeedback({ layout }: { layout: ZonePreview }) {
  const active = layout.active === null ? undefined : layout.regions[layout.active]
  const [title, detail] = readout(layout, active, false)
  if (!active && !layout.media) return null
  return (
    <div className="zone-readout layout-feedback" role="status">
      <b>{title}</b>
      <span>{detail}</span>
    </div>
  )
}

export function ZoneEditor({
  view,
  zones,
  locked,
  change,
  keep,
}: {
  view: Snapshot
  zones: ZonePreview
  locked: boolean
  change: (options: Zones | null, deferred?: boolean) => void
  keep: () => void
}) {
  const { options, regions, corner } = zones
  const [shortcut, setShortcut] = useState<'top' | 'bottom' | null>(null)
  const binding = shortcut && options[shortcut]
  const changed = !sameZones(options, (view.preview ?? view.settings).zones)
  const done = useRef<HTMLButtonElement>(null)
  const closeAfterEdit = useRef(false)
  const edited = useRef<HTMLInputElement | HTMLSelectElement | null>(null)
  function update(next: Zones) {
    change(next.top === 'off' && next.bottom === 'off' ? { ...next, corners: false } : next)
  }
  function edit(field: HTMLInputElement | HTMLSelectElement, next: Zones) {
    edited.current = document.activeElement === field ? field : null
    update(next)
  }
  useLayoutEffect(() => {
    if (locked) return
    const field = edited.current
    edited.current = null
    if (closeAfterEdit.current) {
      // Close against the current epoch without erasing an edit failure.
      closeAfterEdit.current = false
      change(null, true)
      return
    }
    if (document.hasFocus() && document.activeElement === document.body) field?.focus()
  }, [locked, change])

  useEffect(() => {
    function close(event: KeyboardEvent) {
      if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing || event.repeat) return
      if (event.target instanceof Element && event.target.closest('dialog')) return
      if (
        event.target instanceof HTMLSelectElement &&
        CSS.supports('selector(:open)') &&
        event.target.matches(':open')
      )
        return
      if (done.current?.disabled) closeAfterEdit.current = true
      else done.current?.click()
    }
    function releaseFocus() {
      edited.current = null
    }
    window.addEventListener('pointerdown', releaseFocus, true)
    window.addEventListener('keydown', close)
    return () => {
      window.removeEventListener('pointerdown', releaseFocus, true)
      window.removeEventListener('keydown', close)
    }
  }, [])

  const active = zones.active === null ? undefined : regions[zones.active]
  // Cross the enabled strips using the exact bounds sent by the recognizer.
  const enabled = regions.filter(r => r.tuning.action !== 'off')
  const overlaps = enabled
    .filter(r => r.axis === 'horizontal')
    .flatMap(end =>
      enabled
        .filter(r => r.axis === 'vertical' && r.y < end.y + end.height && end.y < r.y + r.height)
        .map(side => ({ side, end }))
    )
  const [title, detail] = readout(zones, active, overlaps.length > 0)

  return (
    <>
      <div className="instrument">
        <Meter action="volume" view={view} active={active} />
        <div className="bezel">
          <div className="pad zone-map" role="group" aria-label="Zone map">
            {regions.map((r, i) => (
              <Strip key={r.strip + r.segment} region={r} locked={locked} selected={i === zones.active} />
            ))}
            {overlaps.map(({ side, end }) => (
              <i
                key={side.strip + end.strip}
                aria-hidden
                className={
                  'zone-overlap' + (corner?.side === side.strip && corner.end === end.strip ? ' hit' : '')
                }
                style={bounds({ x: side.x, width: side.width, y: end.y, height: end.height })}
              />
            ))}
            <div className="zone-readout" role="status">
              <b>{title}</b>
              <span>{view.feedback || detail}</span>
            </div>
            {view.touches.map(p => (
              <div
                key={p.id}
                className={'contact' + (active ? ' on-edge' : '')}
                style={{ left: p.x * 100 + '%', top: p.y * 100 + '%' }}
              />
            ))}
          </div>
        </div>
        <Meter action="brightness" view={view} active={active} />
      </div>
      <section className="guide zones" aria-label="Extra zones">
        <div className="guide-row">
          <h2>Try zones</h2>
          <label className="direction">
            <input
              type="checkbox"
              role="switch"
              checked={options.corners}
              disabled={locked || (!overlaps.length && !options.corners)}
              onChange={e => edit(e.currentTarget, { ...options, corners: e.target.checked })}
            />
            Corner play/pause and mute
          </label>
          <div className="buttons">
            <button
              className={changed ? 'text' : 'key apply'}
              ref={done}
              title="Close without keeping edits (Esc)"
              disabled={locked}
              onClick={() => change(null)}
            >
              Done
            </button>
            {changed && (
              <button className="key apply" disabled={locked} onClick={keep}>
                Keep zones
              </button>
            )}
          </div>
        </div>
        <div className="zone-fields">
          {(Object.keys(labels) as Slot[]).map(key => (
            <label key={key}>
              {labels[key]}
              <span className="assignment">
                <select
                  id={'zone-' + key}
                  value={typeof options[key] === 'object' ? 'assigned' : String(options[key])}
                  disabled={locked}
                  onChange={e => {
                    if (e.target.value === 'shortcut' && (key === 'top' || key === 'bottom')) setShortcut(key)
                    else edit(e.currentTarget, { ...options, [key]: e.target.value as ZoneAction })
                  }}
                >
                  <option value="off">{key.startsWith('lower') ? 'Unsplit' : 'Off'}</option>
                  <option value="volume">Volume</option>
                  <option value="brightness">Brightness</option>
                  {(key === 'top' || key === 'bottom') && (
                    <>
                      <option value="tracks">Tracks</option>
                      <option value="play_pause">Play / pause</option>
                      <option value="mute">Toggle mute</option>
                      <option value="seek">Seek 10s</option>
                      {typeof options[key] === 'object' && (
                        <option value="assigned" disabled>
                          {actionName(options[key])}
                        </option>
                      )}
                      <option value="shortcut">
                        {typeof options[key] === 'object' ? 'Edit shortcut…' : 'Shortcut…'}
                      </option>
                    </>
                  )}
                </select>
                <ChevronDown size={14} aria-hidden />
              </span>
            </label>
          ))}
        </div>
      </section>
      {shortcut && (
        <ShortcutEditor
          side={labels[shortcut]}
          initial={binding && typeof binding === 'object' ? binding.shortcut : undefined}
          close={value => {
            setShortcut(null)
            if (value !== undefined) update({ ...options, [shortcut]: value ? { shortcut: value } : 'off' })
          }}
        />
      )}
    </>
  )
}
