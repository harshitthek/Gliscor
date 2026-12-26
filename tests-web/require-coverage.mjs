// Node reports 100% when the coverage filter matches no loaded files.
// Check the structured totals alongside the built-in spec reporter.
export default async function* requireCoverage(events) {
  let measured = false
  for await (const event of events) {
    if (event.type === 'test:coverage' && event.data.summary.totals.totalLineCount > 0) measured = true
  }
  if (!measured) {
    process.exitCode = 1
    yield 'Coverage failed. No frontend TypeScript lines were measured.\n'
  }
}
