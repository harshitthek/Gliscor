import {
  memo,
  useEffect,
  useRef,
  type CSSProperties,
  type Dispatch,
  type PointerEvent,
  type SetStateAction,
} from 'react'
import { LayoutFeedback } from './zones'
import { calibrationWidth, demoEdge, demoSwipe, tune, type Edge, type Settings, type Snapshot } from './model'

type Editor = {
  selected: Edge
  select: (side: Edge) => void
  settings: Settings
  update: (settings: Settings) => void
  locked: boolean
  resizing: Edge | null
  resize: (side: Edge | null) => void
}

function Boundary({
  side,
  selected,
  select,
  settings,
  update,
  locked,
  resizing,
  resize,
}: Editor & { side: Edge }) {
  const start = useRef<{ id: number; settings: Settings; offset: number } | null>(null)
  const width = settings[side].width
  const left = side === 'left'
  function setWidth(value: number) {
    const next = Math.max(6, Math.min(22, Math.round(value)))
    if (next !== width) update(tune(settings, side, { width: next }))
  }
  function position(e: PointerEvent<HTMLButtonElement>) {
    const box = e.currentTarget.parentElement!.getBoundingClientRect()
    return ((left ? e.clientX - box.left : box.right - e.clientX) * 100) / box.width
  }
  function finish(cancel: boolean) {
    if (!start.current) return
    if (cancel) update(start.current.settings)
    start.current = null
    resize(null)
  }
  return (
    <button
      className={'boundary ' + side + (selected === side ? ' selected' : '')}
      role="slider"
      aria-label={(left ? 'Left' : 'Right') + ' boundary'}
      aria-valuemin={6}
      aria-valuemax={22}
      aria-valuenow={width}
      aria-valuetext={width + '%'}
      disabled={locked || (resizing !== null && resizing !== side)}
      style={{ left: (left ? width : 100 - width) + '%' }}
      onFocus={() => select(side)}
      onBlur={() => finish(true)}
      onKeyDown={e => {
        if (e.key === 'Escape') {
          finish(true)
          return
        }
        if (start.current) return
        const keys: Record<string, number> = {
          Home: 6,
          End: 22,
          ArrowUp: width + 1,
          ArrowDown: width - 1,
          ArrowLeft: width + (left ? -1 : 1),
          ArrowRight: width + (left ? 1 : -1),
        }
        if (Object.hasOwn(keys, e.key)) {
          e.preventDefault()
          setWidth(keys[e.key])
        }
      }}
      onPointerDown={e => {
        e.stopPropagation()
        if (e.button !== 0 || !e.isPrimary || resizing) return
        select(side)
        start.current = { id: e.pointerId, settings, offset: position(e) - width }
        e.currentTarget.setPointerCapture(e.pointerId)
        resize(side)
      }}
      onPointerMove={e => {
        if (start.current?.id === e.pointerId) setWidth(position(e) - start.current.offset)
      }}
      onPointerUp={e => {
        if (start.current?.id === e.pointerId) finish(false)
      }}
      onPointerCancel={() => finish(true)}
      onLostPointerCapture={() => finish(true)}
    />
  )
}

// The two ends of the illustration respond independently to the adjacent levels.
// Reuse the linework across input frames instead of rebuilding paths on every poll.
const contours = Array.from({ length: 32 }, (_, n) => {
  const t = n / 31
  const y = 106 + 10 * t
  const d = [
    'M -3 ' + y,
    'C 62 ' + y + ' 87 ' + (89 - 79 * t) + ' 144 ' + (118 - 77 * t),
    'S 217 ' + (229 - 138 * t) + ' 267 ' + (134 - 36 * t),
    'S 339 ' + (108 + 21 * t) + ' 403 ' + (105 + 9 * t),
  ].join(' ')
  return <path d={d} key={n} opacity={0.58 + t * 0.42} />
})

// A contact can move every frame while both strips still show the same level.
const Segments = memo(function Segments({ lit }: { lit: number }) {
  return (
    <div className="segments">
      {Array.from({ length: 29 }, (_, n) => (
        <i key={n} className={n < lit ? 'lit' : ''} />
      ))}
    </div>
  )
})

function Rail({ view, side }: { view: Snapshot; side: Edge }) {
  const { settings } = view
  const { action, reverse } = settings[side]
  const level = action === 'off' ? null : view[action]
  return (
    <div
      aria-hidden
      className={'rail ' + side + (view.edge === side ? ' engaged' : '') + (action === 'off' ? ' off' : '')}
    >
      <span>{reverse ? '−' : '+'}</span>
      <Segments lit={Math.round(((level ?? 0) * 29) / 100)} />
      <span>{reverse ? '+' : '−'}</span>
    </div>
  )
}

export function Surface({
  view,
  demo,
  change,
  ...editor
}: Editor & {
  view: Snapshot
  demo: boolean
  change: Dispatch<SetStateAction<Snapshot>>
}) {
  const { touches, edge, calibration } = view
  const settings = view.live ? view.settings : editor.settings
  const drag = useRef<{
    id: number
    target: HTMLDivElement
    y: number
    move: ReturnType<typeof demoSwipe>
    edge: Edge | null
    settings: Settings
  } | null>(null)
  useEffect(() => {
    if (!demo) return
    function endHiddenDrag() {
      if (!document.hidden || !drag.current) return
      const { target, id } = drag.current
      drag.current = null
      if (target.hasPointerCapture(id)) target.releasePointerCapture(id)
      change(prev => ({ ...prev, touches: [], edge: null }))
    }
    document.addEventListener('visibilitychange', endHiddenDrag)
    return () => document.removeEventListener('visibilitychange', endHiddenDrag)
  }, [demo, change])

  function pointer(e: PointerEvent<HTMLDivElement>) {
    if (!demo || !e.isPrimary || document.hidden) return
    const el = e.currentTarget
    const bounds = el.getBoundingClientRect()
    const x = Math.min(1, Math.max(0, (e.clientX - bounds.left) / bounds.width))
    const y = Math.min(1, Math.max(0, (e.clientY - bounds.top) / bounds.height))
    if (e.type === 'pointerdown') {
      if (e.button !== 0) return
      el.setPointerCapture(e.pointerId)
      const edge = demoEdge(x, settings)
      const action = edge && settings[edge].action
      const origin = action && action !== 'off' ? (view[action] ?? 50) : 50
      if (edge) editor.select(edge)
      drag.current = {
        id: e.pointerId,
        target: el,
        y,
        move: demoSwipe(origin, settings[edge ?? 'left']),
        edge,
        settings,
      }
    }
    const d = drag.current
    if (!d || d.id !== e.pointerId) return
    if (d.settings !== settings || (e.type !== 'pointerdown' && e.type !== 'pointermove')) {
      drag.current = null
      change({ ...view, touches: [], edge: null })
      return
    }
    if (d.edge && (d.edge === 'left' ? x : 1 - x) > settings[d.edge].width / 100 + 0.025) d.edge = null
    const next = { ...view, touches: [{ id: e.pointerId, x, y }], edge: d.edge }
    const action = d.edge && settings[d.edge].action
    if (action && action !== 'off') next[action] = d.move(d.y - y)
    change(next)
  }

  function offset(side: Edge) {
    const action = settings[side].action
    return action === 'off' ? 0 : 50 - (view[action] ?? 50)
  }
  const l = offset('left')
  const r = offset('right')
  const shift = (l + r) * 0.35
  const tilt = (r - l) * 0.09
  const origin = touches.length === 1 ? touches[0] : null
  const percent = (v: number) => (v * 100).toFixed(1) + '%'
  return (
    <div className="bezel">
      <div
        className={'pad' + (demo ? ' demo' : '') + (touches.length ? ' tracking' : '')}
        role="group"
        aria-label="Touchpad boundaries"
        style={
          { '--left': settings.left.width + '%', '--right': settings.right.width + '%' } as CSSProperties
        }
        onPointerDown={pointer}
        onPointerMove={pointer}
        onPointerUp={pointer}
        onPointerCancel={pointer}
        onLostPointerCapture={pointer}
      >
        {calibration ? (
          <div className="sample-map" aria-hidden>
            <div
              className={'sample-strip ' + calibration.side}
              style={{ width: (calibrationWidth(calibration) ?? 22) + '%' }}
            >
              {calibration.samples.length < 3 && '↕'}
            </div>
            <div className="sample-count">
              <strong>
                {calibration.samples.length}
                <span> / 3</span>
              </strong>
              <span>{calibration.samples.length === 3 ? 'Swipes recorded' : 'One finger'}</span>
            </div>
            {calibration.samples.map((sample, i) => (
              <i
                className="sample-start"
                key={i}
                style={{
                  left: 'clamp(15px, ' + percent(sample.x) + ', 100% - 15px)',
                  top: 'clamp(15px, ' + percent(sample.y) + ', 100% - 15px)',
                }}
              >
                {i + 1}
              </i>
            ))}
          </div>
        ) : (
          <>
            <div className="glass" aria-hidden>
              <div className="fiducials">
                <i />
                <i />
                <i />
                <i />
              </div>
              <svg
                className="wave"
                viewBox="0 0 400 220"
                preserveAspectRatio="none"
                fill="none"
                stroke="currentColor"
                strokeWidth=".95"
              >
                <g style={{ transform: 'translateY(' + shift + 'px) rotate(' + tilt + 'deg)' }}>{contours}</g>
              </svg>
            </div>
            <Rail view={{ ...view, settings }} side="left" />
            <Rail view={{ ...view, settings }} side="right" />
            <Boundary side="left" {...editor} />
            <Boundary side="right" {...editor} />
            {view.layout && <LayoutFeedback layout={view.layout} />}
          </>
        )}
        {origin && (
          <div
            className="scan"
            style={{ '--x': percent(origin.x), '--y': percent(origin.y) } as CSSProperties}
          />
        )}
        {touches.length > 0 && (
          <div className="coords">
            {view.hold_ready
              ? view.live
                ? 'Pointer held'
                : 'Would hold pointer'
              : origin
                ? 'X ' + percent(origin.x) + '    Y ' + percent(origin.y)
                : 'Lift all fingers'}
          </div>
        )}
        {touches.map(p => (
          <div
            key={p.id}
            className={'contact' + (edge ? ' on-edge' : '')}
            style={{ left: percent(p.x), top: percent(p.y) }}
          />
        ))}
      </div>
    </div>
  )
}
