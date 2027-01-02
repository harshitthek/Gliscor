# Optional rendered-text experiment

The Gliscor maintainer invited this evaluation in
[issue #28](https://github.com/harshitthek/Gliscor/issues/28#issuecomment-8287627217).
Gliscor is by Harshit Sharma. This is a proposed report-only experiment by
Parthiban Rajasekaran (RenderCheck maintainer), prepared with AI assistance.

## Scope and results

The local Linux run on 2 January 2027 used three actual 640 x 490 frozen
Windows Slint screenshots from commit `e337483419c004f8973f0ae3c6d2ae1156c94bf9`,
Node 24.24.0, Pillow 13.0.0 and published `@rendercheck/sdk@0.10.1`.
The script checks the exact baseline Git blob hashes, retains those verified bytes
for both image decoding and the CLI input, and calls Gliscor's existing
`visuals.compare()` directly. All mutations are deliberately image-level and
generated outside the repository. They are not observed application defects.

| Synthetic mutation | Pixel comparator | RenderCheck |
| --- | --- | --- |
| Partly clipped Calibrate | Fail (152 pixels) | NOT_FOUND |
| Truncated Touchpad connected | Fail (174 pixels) | NOT_FOUND |
| Low-contrast Sensitivity | Fail (336 pixels) | INSUFFICIENT_CONTRAST |

All three original and restored controls passed both tools. RenderCheck read
`Sensitivity` in the modified image but estimated contrast at 1.91:1, compared
with 18.75:1 in the original, using a 4.5:1 threshold. This is an image estimate,
not a WCAG conformance audit. The clipped and truncated OCR reads were imperfect
(`calit` and `Touchpad conr.`); the exact expected text was not present.

**No additional defect detection over the current pixel gate was demonstrated
with the good reference images.** The semantic failure reason may still help
diagnose changed labels.

### Hypothetical incorrect-reference control

For a separate control, each deliberately altered image is used as both
reference and candidate. This simulates a bad screenshot being approved as a
baseline. It does not edit a real baseline or allege Gliscor has such a defect.

| Control | Pixel comparator | RenderCheck |
| --- | --- | --- |
| Identical clipped images | Pass | NOT_FOUND |
| Identical truncated images | Pass | NOT_FOUND |
| Identical low-contrast images | Pass | INSUFFICIENT_CONTRAST |

An independently specified expected-text contract can still reject a bad
reference. This is a deliberately constructed illustration of a different
testing contract, not proof of greater coverage on real Gliscor defects.

## Reproduce locally

Use a trusted Node installation and the pinned SDK CLI; the script does not invoke a shell.
No installation is needed in Gliscor itself. Use a disposable temporary
directory outside the checkout. Run from the repository root (POSIX shell):

```sh
work="$(mktemp -d)"
python3 -m venv "$work/venv"
"$work/venv/bin/python" -m pip install Pillow==13.0.0
npm install --prefix "$work/sdk" --no-save @rendercheck/sdk@0.10.1
"$work/venv/bin/python" tests-web/rendercheck_experiment.py \
  --sdk-cli "$work/sdk/node_modules/@rendercheck/sdk/dist/cli/index.js" \
  --out "$work/results"
```

The report is `$work/results/results.json`; it includes comparator reasons,
OCR results, failure categories and exit codes. The original stored baselines
are read-only inputs. The experiment refuses different baseline blobs or an
existing output directory. If OCR results vary by environment, keep the actual
results. CLI execution errors stop the experiment rather than being reported as
assertion failures. The experiment is not a test suite gate.

No live Windows/Edge capture, hardware check or focus-outline validation was
run. No dependencies, baseline images, package locks or CI workflows are changed.

## Suggested next step

Do not integrate a new dependency solely on these results. If the maintainer
has a real example of a text or contrast contract that should remain invariant
through legitimate visual changes or a reference update, an independently
selected case would establish whether this complementary check is useful.
