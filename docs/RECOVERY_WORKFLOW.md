# Recovery scope and development workflow

## The recovery target

Recover sequence MIDI as Standard MIDI Files that musicians can import into
their current DAW. Preserve the musical content supported by the evidence and
report incomplete recovery explicitly. Use Studio Vision Pro's native MIDI
export of the same sequence as a reference when available.

Studio Vision projects reference external audio by filename and location.
Recovery should list the audio files the user needs to locate to recreate
the session. Preserve the stored filename and location when confidently
decoded, and distinguish a reference found in the project from a file
verified to exist. Audio reference reporting and MIDI export are separate
results. Audio rendering and DSP recreation are outside this scope.

## How an unattended run should work

1. Start from an approved question and measurable acceptance criteria. Read
   the [research status index](DECISIONS.md#current-research-status-cross-reference)
   and prior results before choosing an experiment.
2. Run the approved read-only investigation or bounded implementation. Reuse
   existing native references and compare the same sequences before and after
   the change. Record improved and regressed fields separately. Keep authentic
   projects and reference exports in the local sample workspace.
3. Save the revision, command, sample hashes, findings, and unresolved
   questions in the local research record. Link results to the relevant
   status entry when a tracked gap is resolved.
4. Ask the owner for a specific action when progress depends on a native
   export, unavailable private evidence, permission to use material, or a
   decision about ambiguous behavior. Include the sample, sequence, expected
   output, and why the action will resolve the question.

This describes the desired workflow. It does not install an orchestrator or
grant access to the owner's private files or emulator.

## Recovery attempt report

The macOS app saves one JSON report per core inspection, MIDI export, or
partial recovery request under
`~/Library/Application Support/Phoenix/Recovery Reports/`. It records the
request, core response or error, and full inspection diagnostics when there
is a session to query. These reports can include local paths, project names,
and source hashes. A failed report write is recorded in the macOS system log.

The app report preserves the diagnostics the core currently emits. The stage
records and census acceptance case below describe further coverage.

For project framing, bounded mixed-event walks, and the 120-layout unsupported
trailer refusal, full diagnostics can include `byte_contexts`. Each entry
identifies the failed check and the sequence when available,
with absolute, half-open offsets and separate hex fields for up to 128 bytes
before the record, the first 64 bytes of the record, and 64 bytes after the
highlighted window. For a trailer refusal, `record_end` retains the full
record boundary even if the highlight is clipped. For framing and event
failures, the report separates the decode cursor from the offending offset
and includes the last confirmed boundary when available. An end-of-file
failure can have an empty highlight. These are local source bytes and should
stay with the private report.

An inspection or export attempt should leave a structured local report even
when it stops before writing MIDI. Reuse the existing app diagnostics and
census reason codes so that two revisions can be compared. Include a short
summary for the owner and enough detail for a subsequent agent to resume.

- Identify the run by Phoenix revision, source SHA-256, requested sequence
  and options, and the inspection or export path used.
- For each stage reached, record the result and its evidence. Distinguish
  directly decoded values, interpretations allowed by an established rule,
  unresolved or unsupported structures, and stages that were not reached.
- On refusal, preserve earlier observations and record the first failed
  check, its reason code, what it expected and observed, and any known source
  offset or range. Mark unavailable detail explicitly.
- Record whether an output was written. If a native reference exists, report
  missing, extra, and changed MIDI events against that reference. Otherwise
  record that MIDI fidelity was not measured.

### Opt-in field trace

Launch the built app executable with `PHOENIX_FIELD_TRACE=1` to include
`field_trace` arrays in the local report. JSON clients can request the same
with `include_field_trace: true` in a full `get_diagnostics` payload.
The trace gives absolute byte ranges, source hex, interpretations, and
evidence labels. The initial coverage is rejected 120-layout type 07
trailers and the rejected 166-layout sequence name length. A possible
counted text field is labeled as a candidate interpretation. This trace is
bounded to the refused fields and does not change recovery eligibility.

Start with the ordinary report. Enable the trace when a refusal points to a
particular record or when two layout interpretations disagree. Rerun the
smallest relevant sample, and compare the byte ranges and evidence labels
against an accepted record or independent reference. For example, in
`ULTIMA 3000 #1`, the printable bytes for `Pop/Top 40` are an observation;
the preceding byte's role as a text length is a hypothesis. If a report
contains no field trace for the failing stage, record that coverage gap.
Keep trace files local and record the experiment's conclusion in the sample
notes so a later agent can build on it.

### First acceptance case

Use the local CD baseline for `Ultima.vsn`. At revision `686fc76`, the app
listed six sequences and the 166-byte census listed zero. The census stopped
with `application_sequence_coverage_mismatch` before saving a completed
report. The first implementation should save both counts, identify the
scope of each path, retain the mismatch reason, and report that no MIDI was
written. Preserve the failure exit status so scripts can detect the refusal.
Capture the first structural refusal for a selected sequence when that
detail is available. Keep this case and its reports in the local sample
workspace.
