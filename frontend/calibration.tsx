import { useState } from 'react'
import { speeds } from './controls'
import { proposeCalibration, type Calibration, type Edge, type Settings } from './model'

type GuideProps = {
  settings: Settings
  locked: boolean
  start: (side: Edge) => void
}

export function Guide({
  session,
  settings,
  locked,
  start,
  finish,
}: GuideProps & {
  session: Calibration
  finish: (suggestion?: Settings) => void
}) {
  const [points, setPoints] = useState('10')
  const { side, samples, message } = session
  const complete = samples.length === 3
  const proposal = proposeCalibration(settings, session, Number(points))
  const current = settings[side]
  const next = proposal?.settings[side]
  const title = side === 'left' ? 'Left edge' : 'Right edge'

  return (
    <section className="guide" aria-label="Guided calibration">
      <div className="guide-row">
        <h2 aria-live="polite">
          {title} · {samples.length} of 3 swipes
        </h2>
        <div className="buttons">
          <button className="text" disabled={locked} onClick={() => start(side)}>
            Start over
          </button>
          <button className="text" disabled={locked} onClick={() => finish()}>
            Cancel
          </button>
          {complete && (
            <button
              className="key apply"
              disabled={locked || !proposal}
              onClick={() => finish(proposal?.settings)}
            >
              Try in Preview
            </button>
          )}
        </div>
      </div>
      {!complete ? (
        <div role="status">
          <b>{message || 'Start in the orange strip. Swipe up or down with one finger, then lift.'}</b>
          <small>Use your usual reach. Cancel to return to manual tuning.</small>
        </div>
      ) : (
        <div className="guide-row">
          <label>
            Points per swipe
            <input
              type="number"
              min="1"
              max="50"
              step="1"
              required
              disabled={locked}
              value={points}
              onChange={e => setPoints(e.target.value)}
            />
          </label>
          <div role="status">
            {proposal && next ? (
              <>
                <b>
                  {current.width}% → {next.width}% wide · {speeds[current.sensitivity - 1]} →{' '}
                  {speeds[next.sensitivity - 1]}
                </b>
                <small>
                  {Math.round(proposal.travel * 100)}% median travel · {proposal.achievable} points per swipe
                  {proposal.achievable !== Number(points) && ' (closest speed)'}
                </small>
              </>
            ) : Number.isInteger(Number(points)) && Number(points) >= 1 && Number(points) <= 50 ? (
              'Start over closer to the edge or cancel to tune manually.'
            ) : (
              'Enter a whole number from 1 to 50.'
            )}
          </div>
        </div>
      )}
    </section>
  )
}

export function Trial({
  side,
  both,
  saved,
  settings,
  locked,
  start,
  done,
  feedback,
}: GuideProps & {
  side: Edge
  both: boolean
  saved: Settings
  done: () => void
  feedback: string | null
}) {
  const other = side === 'left' ? 'right' : 'left'
  const available = !both && settings[other].action !== 'off'
  const summary = (s: Settings, edge: Edge) => s[edge].width + '% ' + speeds[s[edge].sensitivity - 1]
  return (
    <section className="guide" aria-label="Test calibration">
      <div className="guide-row">
        <h2>Try the {side} edge</h2>
        <div className="buttons">
          <button className="text" onClick={done}>
            {available ? 'Skip ' + other + ' edge' : 'Manual tuning'}
          </button>
          {available && (
            <button className="key" disabled={locked} onClick={() => start(other)}>
              Calibrate {other}
            </button>
          )}
        </div>
      </div>
      <div>
        <b role="status">{feedback || 'Swipe up and down to check the speed and direction.'}</b>
        <small>Try the center and a two-finger scroll. The levels should stay still.</small>
        <small className="comparison">
          {(['left', 'right'] as const).map(
            edge =>
              (both || side === edge) && (
                <span key={edge}>
                  {edge === 'left' ? 'Left' : 'Right'} {summary(saved, edge)} → {summary(settings, edge)}
                </span>
              )
          )}
        </small>
      </div>
    </section>
  )
}
