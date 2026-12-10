# Working on Phoenix

- Use the [recovery scope and workflow](docs/RECOVERY_WORKFLOW.md) to choose
  work that improves MIDI fidelity or helps users locate referenced audio.

- Read [CONTRIBUTING.md](CONTRIBUTING.md) before proposing or starting an
  investigation or changing the parser. Use the
  [research status index](docs/DECISIONS.md#current-research-status-cross-reference)
  to find earlier findings, tests, and later decisions. If relevant private
  findings are referenced but unavailable, check their status with the owner
  before repeating the work.
- Before an experiment, write down the question, what would answer it, and
  what would make the result inconclusive. Afterward, record the Phoenix
  revision, tool and command, sample SHA-256, observed results, and coverage
  limits. Keep the record with the local sample notes so the next session can
  find it. Preserve historical reports and update the current status pointer
  when a change resolves a tracked gap.
- Follow the [local sample guidance](samples/README.md) and the
  [authentic sample policy](docs/CONTRIBUTING_AUTHENTIC_SAMPLES.md). Preserve
  originals and work on copies. Keep private music, disc images, authentic
  source bytes, native MIDI exports, and private reports out of public changes.
- Follow the development checks in CONTRIBUTING.md. For recovery changes,
  document what the synthetic checks cover and what was validated on authentic
  projects. When comparing exports, record the source sequence, native app
  version and export settings, and any regressions alongside the intended fix.
