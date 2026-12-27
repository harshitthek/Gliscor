import { defaultCursor, emptyZones, sameCursor } from './model'
import type { Edge, HoldRule, Settings, Snapshot } from './model'

type Props = {
  settings: Settings
  view: Snapshot
  holdNotice: string
  update: (settings: Settings) => void
  locked: boolean
}

export function CursorControls({ settings, view, holdNotice, update, locked }: Props) {
  const cursor = settings.cursor ?? defaultCursor
  const zones = settings.zones ?? emptyZones
  const horizontal = zones.top !== 'off' || zones.bottom !== 'off'
  const changed = !view.settings.hold || !sameCursor(view.settings.cursor, cursor)
  const status = view.hold_ready
    ? view.live
      ? 'Pointer held'
      : 'Would hold pointer'
    : view.live && changed
      ? 'Live uses saved settings'
      : 'Pointer free'

  function row(side: Edge, name: string) {
    const rule = cursor[side]
    const assigned = settings[side].action !== 'off' || zones[`lower_${side}`] !== 'off'
    const disabled = locked || !rule.enabled
    function change(patch: Partial<HoldRule>) {
      update({ ...settings, cursor: { ...cursor, [side]: { ...rule, ...patch } } })
    }
    return (
      <div className="cursor-row">
        <label className="direction">
          {name} edge
          <input
            type="checkbox"
            role="switch"
            aria-label={`Hold on ${side} edge`}
            disabled={locked}
            checked={rule.enabled}
            onChange={e => change({ enabled: e.target.checked })}
          />
        </label>
        <label>
          Travel <span>{rule.travel ? rule.travel + '%' : 'On touch'}</span>
          <input
            type="range"
            aria-label={name + ' hold travel'}
            min={0}
            max={20}
            step={1}
            aria-valuetext={rule.travel ? rule.travel + '% of pad height' : 'On touch'}
            disabled={disabled}
            value={rule.travel}
            onChange={e => change({ travel: e.target.valueAsNumber })}
          />
        </label>
        <label>
          Delay <span>{rule.delay_ms} ms</span>
          <input
            type="range"
            aria-label={name + ' hold delay'}
            min={0}
            max={500}
            step={25}
            aria-valuetext={rule.delay_ms + ' milliseconds'}
            disabled={disabled}
            value={rule.delay_ms}
            onChange={e => change({ delay_ms: e.target.valueAsNumber })}
          />
        </label>
        {!assigned && rule.enabled && <small>Assign an action to the {side} edge to use this hold.</small>}
      </div>
    )
  }

  return (
    <section className="cursor-controls" aria-label="Pointer hold settings">
      <small>Travel is a percentage of pad height. Set it to zero to start on touch.</small>
      {row('left', 'Left')}
      {row('right', 'Right')}
      {horizontal && (
        <label className="direction horizontal-hold">
          Hold on top and bottom swipes
          <input
            type="checkbox"
            role="switch"
            checked={cursor.horizontal}
            disabled={locked}
            onChange={e => update({ ...settings, cursor: { ...cursor, horizontal: e.target.checked } })}
          />
        </label>
      )}
      <div className="cursor-status">
        <span role="status" className={view.hold_ready ? 'held' : ''}>
          {holdNotice || status}
        </span>
        <button
          className="text"
          disabled={locked || sameCursor(cursor)}
          onClick={() => update({ ...settings, cursor: defaultCursor })}
        >
          Reset hold settings
        </button>
      </div>
    </section>
  )
}
