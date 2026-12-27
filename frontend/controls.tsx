import { memo } from 'react'
import {
  ArrowLeftRight,
  ChevronDown,
  CircleSlash,
  Link2,
  RotateCcw,
  Sun,
  Volume2,
  VolumeX,
} from 'lucide-react'
import {
  resetEdge,
  swap,
  toggleLink,
  tune,
  type Settings,
  type Edge,
  type Action,
  type Snapshot,
} from './model'

const actions = {
  volume: { label: 'Volume', icon: Volume2 },
  brightness: { label: 'Brightness', icon: Sun },
  off: { label: 'Disabled', icon: CircleSlash },
}
export const speeds = ['Slowest', 'Slow', 'Normal', 'Fast', 'Fastest']

type Props = {
  settings: Settings
  update: (settings: Settings) => void
  locked: boolean
  selected: Edge
  select: (side: Edge) => void
}

const Assignment = memo(function Assignment({
  edge,
  side,
  settings,
  update,
  locked,
  select,
}: Omit<Props, 'selected'> & { edge: Edge; side: string }) {
  return (
    <label className="assignment">
      <select
        disabled={locked}
        value={settings[edge].action}
        aria-label={side}
        onFocus={() => select(edge)}
        onChange={e =>
          update({ ...settings, [edge]: { ...settings[edge], action: e.target.value as Action } })
        }
      >
        {Object.entries(actions).map(([key, action]) => (
          <option key={key} value={key}>
            {action.label}
          </option>
        ))}
      </select>
      <ChevronDown size={14} strokeWidth={2.25} />
    </label>
  )
})

export function Channel({
  edge,
  view,
  settings,
  update,
  locked,
  select,
  selected,
}: Props & {
  edge: Edge
  view: Snapshot
}) {
  const action = (view.live ? view.settings : settings)[edge].action
  const muted = action === 'volume' && view.muted
  const Icon = muted ? VolumeX : actions[action].icon
  const value = action === 'off' ? null : view[action]
  const side = edge === 'left' ? 'Left edge' : 'Right edge'
  const checking = view.live && view.reading && action !== 'off' && value === null
  // Announce state transitions without speaking every percentage during a swipe.
  const announcement =
    !view.live || action === 'off'
      ? ''
      : checking
        ? `Checking ${action}.`
        : `${actions[action].label} reading ${value === null ? 'unavailable' : 'ready'}.`
  return (
    <section
      aria-label={side + ' control'}
      className={'channel ' + edge + (view.edge === edge ? ' engaged' : '')}
    >
      <h2>
        <button aria-pressed={selected === edge} onClick={() => select(edge)} disabled={locked}>
          {side}
        </button>
        {muted && <span>Muted</span>}
      </h2>
      <div className="display">
        <Icon aria-hidden size={31} strokeWidth={1.85} />
        <output aria-label={side + ' level'} aria-live="off">
          {value === null ? (
            checking ? (
              '…'
            ) : (
              '—'
            )
          ) : (
            <>
              {value}
              <small>%</small>
            </>
          )}
        </output>
        <span className="level-status" role="status" aria-live="polite">
          {announcement}
        </span>
      </div>
      <Assignment
        edge={edge}
        side={side}
        settings={settings}
        update={update}
        locked={locked}
        select={select}
      />
    </section>
  )
}

function Fader({
  selected,
  settings,
  update,
  name,
  label,
  min,
  max,
}: Props & {
  name: 'width' | 'sensitivity'
  label: string
  min: number
  max: number
}) {
  const value = settings[selected][name]
  const display = name === 'width' ? value + '%' : speeds[value - 1]
  return (
    <label className="fader">
      <span className="caption">
        {label}
        <b>{display}</b>
      </span>
      <span className="scale">
        <input
          type="range"
          min={min}
          max={max}
          value={value}
          aria-label={selected + ' ' + label.toLowerCase()}
          aria-valuetext={display}
          onChange={e => update(tune(settings, selected, { [name]: e.target.valueAsNumber }))}
        />
        <span className={'ticks ' + name} aria-hidden>
          {Array.from({ length: 17 }, (_, n) => (
            <i key={n} />
          ))}
        </span>
      </span>
    </label>
  )
}

export const Controls = memo(function Controls(props: Props & { calibrate?: () => void; waiting: boolean }) {
  const { settings, update, locked, selected, select } = props
  return (
    <fieldset className="tuning" disabled={locked} aria-label={selected + ' edge settings'}>
      <div className="edge-tools">
        <div className="edge-picker" role="group" aria-label="Tune an edge">
          {(['left', 'right'] as const).map(side => (
            <button key={side} className={side} aria-pressed={selected === side} onClick={() => select(side)}>
              <i aria-hidden />
              {side === 'left' ? 'Left' : 'Right'} <b>{settings[side].width}%</b>
            </button>
          ))}
        </div>
        <button
          className="link"
          aria-pressed={settings.linked}
          title={
            settings.linked
              ? 'Tune each edge separately'
              : 'Copy width, sensitivity and direction from the ' + selected + ' edge'
          }
          onClick={() => update(toggleLink(settings, selected))}
        >
          <Link2 size={16} />
          {settings.linked ? 'Linked' : 'Link from ' + selected}
        </button>
        {props.calibrate && (
          <button
            className="calibrate"
            onClick={props.calibrate}
            title={
              settings[selected].action === 'off'
                ? 'Choose an action first'
                : 'Measure three swipes on the ' + selected + ' edge'
            }
            disabled={props.waiting || settings[selected].action === 'off'}
          >
            Calibrate
          </button>
        )}
        <button
          className="text reset-edge"
          aria-label={'Reset ' + selected + ' edge tuning'}
          title={'Reset ' + selected + ' edge tuning' + (settings.linked ? ' and unlink edges' : '')}
          onClick={() => update(resetEdge(settings, selected))}
        >
          <RotateCcw size={15} />
        </button>
        <button className="text swap" onClick={() => update(swap(settings))}>
          <ArrowLeftRight size={16} />
          Swap actions
        </button>
      </div>
      <Fader name="width" label="Edge width" min={6} max={22} {...props} />
      <Fader name="sensitivity" label="Sensitivity" min={1} max={5} {...props} />
      <label className="direction">
        Reverse direction
        <input
          type="checkbox"
          role="switch"
          checked={settings[selected].reverse}
          onChange={e => update(tune(settings, selected, { reverse: e.target.checked }))}
        />
      </label>
    </fieldset>
  )
})
