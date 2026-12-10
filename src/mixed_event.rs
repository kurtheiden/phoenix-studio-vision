//! Exact-bounded walking for the authenticated Studio Vision mixed-event form.
//!
//! The caller supplies an exact track event range. This module never discovers
//! bounds, scans for a later signature, backtracks, or probes fallback decoders.

use std::{fmt, ops::Range};

use crate::{
    channel_pressure::{
        decode_channel_pressure_entry_at, ChannelPressureEntry, ChannelPressureEntryError,
        DecodedChannelPressureEntry,
    },
    controller::{
        decode_bounded_controller_record, BoundedControllerError, BoundedControllerRecord,
        ControllerRecordBounds,
    },
    patch::{
        decode_bounded_patch_core, decode_bounded_patch_representation, BoundedPatchCore,
        BoundedPatchError, BoundedPatchRepresentation, LocatedByte, LocatedBytes, LocatedVlq,
        PatchCoreBounds, PatchRepresentationBounds,
    },
    pitch_bend::{
        decode_pitch_bend_entry_at, DecodedPitchBendEntry, PitchBendEntry, PitchBendEntryError,
    },
    track7::{
        decode_7bit_be_vlq, decode_note_at, decode_note_body_at, BoundedNoteBody, BoundedNoteError,
        BoundedNoteEvent, VlqError,
    },
};

const CONTROLLER_REMAINDER_LENGTH: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MixedEventBounds {
    pub event_range: Range<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MixedEventTimingBasis {
    pub previous_event_position: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveEventState {
    None,
    Note,
    ChannelPressure,
    PitchBend,
    MidiController { status: LocatedByte },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PositionedEvent<'a> {
    pub position: u32,
    pub event: MixedEventKind<'a>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MixedEventKind<'a> {
    Note(BoundedNoteEvent<'a>),
    SysEx(BoundedSysExEntry<'a>),
    /// Canonical project Program tag; channel is supplied by proven 120 routing.
    Program(BoundedProgramEntry<'a>),
    Controller(BoundedControllerRecord<'a>),
    /// Representation only; no routing or export authority for this context.
    ContextMediatedController(BoundedContextMediatedController<'a>),
    MidiController(BoundedMidiController<'a>),
    ChannelPressure {
        entry: ChannelPressureEntry<'a>,
        entry_tag: Option<LocatedByte>,
    },
    PitchBend {
        entry: PitchBendEntry<'a>,
        entry_tag: Option<LocatedByte>,
    },
    ContextMediatedNote(BoundedContextMediatedNoteEntry<'a>),
    DoubleContextMediatedNote(BoundedDoubleContextMediatedNoteEntry<'a>),
}

/// Evidenced bounded SysEx representation; exported payload includes final F7.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedSysExEntry<'a> {
    pub representation_range: Range<usize>,
    pub timing_delta: LocatedVlq<'a>,
    pub status: LocatedByte,
    pub payload_length: LocatedByte,
    /// CCA-064 counted, non-exported framing byte; absent for CCA-017 F0/07.
    pub framing: Option<LocatedByte>,
    pub payload: LocatedBytes<'a>,
}

/// Explicit C0 entry, available only to the crate's owned 120 single-route path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedProgramEntry<'a> {
    pub representation_range: Range<usize>,
    pub timing_delta: LocatedVlq<'a>,
    pub status: LocatedByte,
    pub program: LocatedByte,
}

/// Controller family in explicit channel-status or compact continuation form.
/// Channel uses Phoenix's one-based MIDI channel convention; status provenance
/// remains available even when inherited from an earlier explicit Controller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedMidiController<'a> {
    pub representation_range: Range<usize>,
    /// Evidenced length-7 FF60 bridge; the successor delta remains separate.
    pub context: Option<BoundedControllerContext<'a>>,
    pub timing_delta: LocatedVlq<'a>,
    pub status: LocatedByte,
    pub explicit_status: bool,
    pub channel: u8,
    pub controller_number: LocatedByte,
    pub controller_value: LocatedByte,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedControllerContext<'a> {
    pub leading_timing: LocatedVlq<'a>,
    pub context: BoundedFf60Context<'a>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedContextMediatedController<'a> {
    pub representation_range: Range<usize>,
    pub context: BoundedControllerContext<'a>,
    /// Retains the separate successor timing and exact FF41 record bounds.
    pub controller: BoundedControllerRecord<'a>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedFf60Context<'a> {
    pub range: Range<usize>,
    pub tag_range: Range<usize>,
    pub payload_length: LocatedByte,
    pub payload: LocatedBytes<'a>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedContextMediatedNoteEntry<'a> {
    pub representation_range: Range<usize>,
    pub leading_timing: LocatedVlq<'a>,
    pub context: BoundedFf60Context<'a>,
    pub final_timing: LocatedVlq<'a>,
    pub note: BoundedNoteBody<'a>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedDoubleContextMediatedNoteEntry<'a> {
    pub representation_range: Range<usize>,
    pub leading_timing: LocatedVlq<'a>,
    pub first_context: BoundedFf60Context<'a>,
    pub inter_context_timing: LocatedVlq<'a>,
    pub second_context: BoundedFf60Context<'a>,
    pub final_timing: LocatedVlq<'a>,
    pub note: BoundedNoteBody<'a>,
}

/// Opaque initial context retained with its enclosing direct Patch/Note form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedInitialPatchContext<'a> {
    pub leading_timing: LocatedVlq<'a>,
    pub context: BoundedFf60Context<'a>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedPatchToNoteTransition<'a> {
    pub initial_context: Option<BoundedInitialPatchContext<'a>>,
    pub representation_range: Range<usize>,
    pub patch: BoundedPatchRepresentation<'a>,
    pub context: Option<BoundedFf60Context<'a>>,
    pub final_timing: Option<LocatedVlq<'a>>,
    pub first_note: BoundedNoteBody<'a>,
    pub patch_position: u32,
    pub first_note_position: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PositionedPatch<'a> {
    pub position: u32,
    pub patch: BoundedPatchCore<'a>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MixedEventItem<'a> {
    Event(Box<PositionedEvent<'a>>),
    Patch(Box<PositionedPatch<'a>>),
    PatchToNote(Box<BoundedPatchToNoteTransition<'a>>),
}

impl MixedEventItem<'_> {
    pub fn representation_range(&self) -> Range<usize> {
        match self {
            MixedEventItem::Patch(p) => p.patch.representation_range.clone(),
            MixedEventItem::PatchToNote(p) => p.representation_range.clone(),
            MixedEventItem::Event(e) => match &e.event {
                MixedEventKind::Note(n) => n.representation_range.clone(),
                MixedEventKind::Controller(c) => c.record_range.clone(),
                MixedEventKind::MidiController(c) => c.representation_range.clone(),
                MixedEventKind::SysEx(s) => s.representation_range.clone(),
                MixedEventKind::Program(p) => p.representation_range.clone(),
                MixedEventKind::ContextMediatedController(c) => c.representation_range.clone(),
                MixedEventKind::ContextMediatedNote(n) => n.representation_range.clone(),
                MixedEventKind::DoubleContextMediatedNote(n) => n.representation_range.clone(),
                MixedEventKind::ChannelPressure { entry, .. } => entry.entry_range.clone(),
                MixedEventKind::PitchBend { entry, .. } => entry.entry_range.clone(),
            },
        }
    }

    pub fn logical_event_count(&self) -> usize {
        match self {
            Self::Event(_) => 1,
            Self::Patch(_) => 1,
            Self::PatchToNote(_) => 2,
        }
    }
}

struct PatchDispatch<'a> {
    items: Vec<MixedEventItem<'a>>,
    next: usize,
    next_position: u32,
    next_state: ActiveEventState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MixedEventWalk<'a> {
    pub event_range: Range<usize>,
    pub items: Vec<MixedEventItem<'a>>,
    pub consumed_range: Range<usize>,
}

impl MixedEventWalk<'_> {
    pub fn logical_event_count(&self) -> usize {
        self.items
            .iter()
            .map(MixedEventItem::logical_event_count)
            .sum()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MixedEventWalkError {
    InvalidEventBounds {
        start: usize,
        end: usize,
        size: usize,
    },
    TimingVlq {
        cursor: usize,
        source: VlqError,
    },
    PositionOverflow {
        cursor: usize,
        left: u32,
        right: u32,
    },
    MissingDispatchByte {
        cursor: usize,
        offset: usize,
    },
    DataWithoutActiveState {
        cursor: usize,
        offset: usize,
        observed: u8,
    },
    UnsupportedStatus {
        cursor: usize,
        offset: usize,
        observed: u8,
    },
    MalformedSysEx {
        cursor: usize,
        offset: usize,
    },
    UnsupportedSysExSuccessor {
        cursor: usize,
        offset: usize,
        observed: u8,
    },
    UnsupportedFfTag {
        cursor: usize,
        offset: usize,
        observed: Option<u8>,
    },
    MalformedKnownTag {
        cursor: usize,
        offset: usize,
    },
    MalformedNote {
        cursor: usize,
        source: BoundedNoteError,
    },
    MalformedController {
        cursor: usize,
        source: BoundedControllerError,
    },
    MalformedChannelPressure {
        cursor: usize,
        source: ChannelPressureEntryError,
    },
    MalformedPitchBend {
        cursor: usize,
        source: PitchBendEntryError,
    },
    MalformedPatch {
        cursor: usize,
        source: BoundedPatchError,
    },
    PatchContextMismatch {
        cursor: usize,
        offset: usize,
        observed: Option<u8>,
    },
    ContextLengthMismatch {
        cursor: usize,
        offset: usize,
        expected: u8,
        observed: u8,
    },
    EventPastBound {
        cursor: usize,
        required_end: usize,
        event_end: usize,
    },
    HighBitData {
        cursor: usize,
        offset: usize,
        observed: u8,
    },
    CursorDidNotAdvance {
        cursor: usize,
    },
}

impl MixedEventWalkError {
    pub(crate) fn offending_offset(&self) -> Option<usize> {
        use MixedEventWalkError::*;
        match self {
            MissingDispatchByte { offset, .. }
            | DataWithoutActiveState { offset, .. }
            | UnsupportedStatus { offset, .. }
            | MalformedSysEx { offset, .. }
            | UnsupportedSysExSuccessor { offset, .. }
            | UnsupportedFfTag { offset, .. }
            | MalformedKnownTag { offset, .. }
            | PatchContextMismatch { offset, .. }
            | ContextLengthMismatch { offset, .. }
            | HighBitData { offset, .. } => Some(*offset),
            _ => None,
        }
    }
}

impl fmt::Display for MixedEventWalkError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "bounded mixed-event walk failed: {self:?}")
    }
}

impl std::error::Error for MixedEventWalkError {}

pub fn walk_bounded_mixed_events(
    bytes: &[u8],
    bounds: MixedEventBounds,
    timing_basis: MixedEventTimingBasis,
) -> Result<MixedEventWalk<'_>, MixedEventWalkError> {
    walk_mixed_events(bytes, bounds, timing_basis, false, false)
}

/// Ownership and single-Instrument applicability are established by authority120.
/// This does not create routing or export authority and is not a generic decoder.
pub(crate) fn walk_bounded_120_single_events(
    bytes: &[u8],
    bounds: MixedEventBounds,
    timing_basis: MixedEventTimingBasis,
) -> Result<MixedEventWalk<'_>, MixedEventWalkError> {
    walk_mixed_events(bytes, bounds, timing_basis, true, true)
}

/// Called only after bounded 120 ownership is established. Program authority
/// stays unchanged for prefix recovery; routing is independently checked later.
pub(crate) fn walk_bounded_120_prefix_events(
    bytes: &[u8],
    bounds: MixedEventBounds,
    timing_basis: MixedEventTimingBasis,
) -> Result<MixedEventWalk<'_>, MixedEventWalkError> {
    walk_mixed_events(bytes, bounds, timing_basis, false, true)
}

fn decode_framed_sysex120(
    bytes: &[u8],
    cursor: usize,
    status_offset: usize,
    end: usize,
) -> Result<(BoundedSysExEntry<'_>, usize), MixedEventWalkError> {
    let length_offset = status_offset + 1;
    let length = *bytes
        .get(length_offset)
        .filter(|_| length_offset < end)
        .ok_or(MixedEventWalkError::EventPastBound {
            cursor,
            required_end: length_offset + 1,
            event_end: end,
        })?;
    if !matches!(length, 9 | 11) {
        return Err(MixedEventWalkError::MalformedSysEx {
            cursor,
            offset: length_offset,
        });
    }
    let framing_offset = length_offset + 1;
    let next = framing_offset.checked_add(usize::from(length)).ok_or(
        MixedEventWalkError::EventPastBound {
            cursor,
            required_end: usize::MAX,
            event_end: end,
        },
    )?;
    if next > end {
        return Err(MixedEventWalkError::EventPastBound {
            cursor,
            required_end: next,
            event_end: end,
        });
    }
    if bytes[framing_offset] != 0 {
        return Err(MixedEventWalkError::MalformedSysEx {
            cursor,
            offset: framing_offset,
        });
    }
    let payload_start = framing_offset + 1;
    for (index, value) in bytes[payload_start..next - 1].iter().enumerate() {
        if *value > 127 {
            return Err(MixedEventWalkError::MalformedSysEx {
                cursor,
                offset: payload_start + index,
            });
        }
    }
    if bytes[next - 1] != 0xf7 {
        return Err(MixedEventWalkError::MalformedSysEx {
            cursor,
            offset: next - 1,
        });
    }
    // A complete, explicit Controller must follow at the current cursor. No
    // terminal SysEx, compact successor, lookahead scan or resynchronization.
    let timing =
        decode_7bit_be_vlq(bytes, next, end).map_err(|source| MixedEventWalkError::TimingVlq {
            cursor: next,
            source,
        })?;
    let offset = next + timing.bytes_consumed;
    let observed = *bytes.get(offset).filter(|_| offset < end).ok_or(
        MixedEventWalkError::MissingDispatchByte {
            cursor: next,
            offset,
        },
    )?;
    if !(0xb0..=0xbf).contains(&observed) {
        return Err(MixedEventWalkError::UnsupportedSysExSuccessor {
            cursor,
            offset,
            observed,
        });
    }
    Ok((
        BoundedSysExEntry {
            representation_range: cursor..next,
            timing_delta: located_vlq(bytes, cursor, status_offset, cursor)?,
            status: LocatedByte {
                value: 0xf0,
                offset: status_offset,
            },
            payload_length: LocatedByte {
                value: length,
                offset: length_offset,
            },
            framing: Some(LocatedByte {
                value: 0,
                offset: framing_offset,
            }),
            payload: LocatedBytes {
                bytes: &bytes[payload_start..next],
                range: payload_start..next,
            },
        },
        next,
    ))
}

fn walk_mixed_events(
    bytes: &[u8],
    bounds: MixedEventBounds,
    timing_basis: MixedEventTimingBasis,
    explicit_program: bool,
    framed_sysex120: bool,
) -> Result<MixedEventWalk<'_>, MixedEventWalkError> {
    walk_mixed_events_impl(
        bytes,
        bounds,
        timing_basis,
        explicit_program,
        framed_sysex120,
        false,
    )
    .map(|(walk, _)| walk)
}

/// Same decoder, retaining only completed dispatches before the first failure.
/// No byte scanning or restart is performed.
pub fn walk_bounded_mixed_event_prefix(
    bytes: &[u8],
    bounds: MixedEventBounds,
    timing_basis: MixedEventTimingBasis,
) -> Result<(MixedEventWalk<'_>, Option<MixedEventWalkError>), MixedEventWalkError> {
    walk_mixed_events_impl(bytes, bounds, timing_basis, false, false, true)
}

fn walk_mixed_events_impl(
    bytes: &[u8],
    bounds: MixedEventBounds,
    timing_basis: MixedEventTimingBasis,
    explicit_program: bool,
    framed_sysex120: bool,
    retain_prefix: bool,
) -> Result<(MixedEventWalk<'_>, Option<MixedEventWalkError>), MixedEventWalkError> {
    let start = bounds.event_range.start;
    let end = bounds.event_range.end;
    if start > end || end > bytes.len() {
        return Err(MixedEventWalkError::InvalidEventBounds {
            start,
            end,
            size: bytes.len(),
        });
    }

    let mut cursor = start;
    let mut previous_position = timing_basis.previous_event_position;
    let mut state = ActiveEventState::None;
    let mut items = Vec::new();

    let outcome = (|| -> Result<(), MixedEventWalkError> {
        while cursor != end {
            let decoded_timing = decode_7bit_be_vlq(bytes, cursor, end)
                .map_err(|source| MixedEventWalkError::TimingVlq { cursor, source })?;
            let timing_end = cursor.checked_add(decoded_timing.bytes_consumed).ok_or(
                MixedEventWalkError::EventPastBound {
                    cursor,
                    required_end: usize::MAX,
                    event_end: end,
                },
            )?;
            let Some(first) = bytes.get(timing_end).copied().filter(|_| timing_end < end) else {
                return Err(MixedEventWalkError::MissingDispatchByte {
                    cursor,
                    offset: timing_end,
                });
            };

            let tag_offset = timing_end.checked_add(1);
            if cursor == start
                && state == ActiveEventState::None
                && first == 0xff
                && tag_offset.and_then(|offset| bytes.get(offset).filter(|_| offset < end))
                    == Some(&0x60)
            {
                if let Some(outcome) = decode_initial_context_patch_note(
                    bytes,
                    cursor,
                    timing_end,
                    end,
                    previous_position,
                )? {
                    require_advance(cursor, outcome.next, end)?;
                    items.extend(outcome.items);
                    cursor = outcome.next;
                    previous_position = outcome.next_position;
                    state = outcome.next_state;
                    continue;
                }
            }
            if first == 0xff
                && tag_offset.and_then(|offset| bytes.get(offset).copied()) == Some(0x7c)
            {
                let outcome = decode_patch_transition(bytes, cursor, end, previous_position)?;
                require_advance(cursor, outcome.next, end)?;
                items.extend(outcome.items);
                cursor = outcome.next;
                previous_position = outcome.next_position;
                state = outcome.next_state;
                continue;
            }

            let (item, next, next_position, next_state) = match first {
                0x00..=0x7f => match state {
                    ActiveEventState::None => {
                        return Err(MixedEventWalkError::DataWithoutActiveState {
                            cursor,
                            offset: timing_end,
                            observed: first,
                        });
                    }
                    ActiveEventState::Note => {
                        let (note, next) =
                            decode_note_at(bytes, cursor, end, false).map_err(|source| {
                                MixedEventWalkError::MalformedNote { cursor, source }
                            })?;
                        let position = add_position(previous_position, note.timing.value, cursor)?;
                        (
                            MixedEventItem::Event(Box::new(PositionedEvent {
                                position,
                                event: MixedEventKind::Note(note),
                            })),
                            next,
                            position,
                            ActiveEventState::Note,
                        )
                    }
                    ActiveEventState::ChannelPressure => {
                        let (decoded, next) = decode_channel_pressure_entry_at(
                            bytes, cursor, end, false,
                        )
                        .map_err(|source| {
                            MixedEventWalkError::MalformedChannelPressure { cursor, source }
                        })?;
                        require_pressure_data(&decoded, cursor)?;
                        let position = add_position(
                            previous_position,
                            decoded.entry.timing_delta.value,
                            cursor,
                        )?;
                        (
                            pressure_item(position, decoded),
                            next,
                            position,
                            ActiveEventState::ChannelPressure,
                        )
                    }
                    ActiveEventState::MidiController { status } => decode_midi_controller(
                        bytes,
                        cursor,
                        timing_end,
                        end,
                        previous_position,
                        status,
                        false,
                    )?,
                    ActiveEventState::PitchBend => {
                        let (decoded, next) =
                            decode_pitch_bend_entry_at(bytes, cursor, end, false).map_err(
                                |source| MixedEventWalkError::MalformedPitchBend { cursor, source },
                            )?;
                        require_bend_data(&decoded, cursor)?;
                        let position = add_position(
                            previous_position,
                            decoded.entry.timing_delta.value,
                            cursor,
                        )?;
                        (
                            bend_item(position, decoded),
                            next,
                            position,
                            ActiveEventState::PitchBend,
                        )
                    }
                },
                0xf0 if framed_sysex120
                    && (explicit_program || bytes.get(timing_end + 1) != Some(&7)) =>
                {
                    let (entry, next) = decode_framed_sysex120(bytes, cursor, timing_end, end)?;
                    let position =
                        add_position(previous_position, entry.timing_delta.value, cursor)?;
                    (
                        MixedEventItem::Event(Box::new(PositionedEvent {
                            position,
                            event: MixedEventKind::SysEx(entry),
                        })),
                        next,
                        position,
                        state,
                    )
                }
                0xf0 if !explicit_program => {
                    let next =
                        timing_end
                            .checked_add(9)
                            .ok_or(MixedEventWalkError::EventPastBound {
                                cursor,
                                required_end: usize::MAX,
                                event_end: end,
                            })?;
                    if next > end {
                        return Err(MixedEventWalkError::EventPastBound {
                            cursor,
                            required_end: next,
                            event_end: end,
                        });
                    }
                    let length_offset = timing_end + 1;
                    let payload_start = timing_end + 2;
                    if bytes[length_offset] != 7 {
                        return Err(MixedEventWalkError::MalformedSysEx {
                            cursor,
                            offset: length_offset,
                        });
                    }
                    for (index, value) in bytes[payload_start..next - 1].iter().enumerate() {
                        let offset = payload_start + index;
                        if *value > 127 {
                            return Err(MixedEventWalkError::MalformedSysEx { cursor, offset });
                        }
                    }
                    if bytes[next - 1] != 0xf7 {
                        return Err(MixedEventWalkError::MalformedSysEx {
                            cursor,
                            offset: next - 1,
                        });
                    }
                    // CCA-016 establishes only explicit F0/90 successors, not
                    // a general source compact-state or SMF running-status rule.
                    if next < end {
                        let timing = decode_7bit_be_vlq(bytes, next, end).map_err(|source| {
                            MixedEventWalkError::TimingVlq {
                                cursor: next,
                                source,
                            }
                        })?;
                        let offset = next + timing.bytes_consumed;
                        let observed = *bytes.get(offset).filter(|_| offset < end).ok_or(
                            MixedEventWalkError::MissingDispatchByte {
                                cursor: next,
                                offset,
                            },
                        )?;
                        if !matches!(observed, 0xf0 | 0x90) {
                            return Err(MixedEventWalkError::UnsupportedSysExSuccessor {
                                cursor,
                                offset,
                                observed,
                            });
                        }
                    }
                    let timing_delta = located_vlq(bytes, cursor, timing_end, cursor)?;
                    let position = add_position(previous_position, timing_delta.value, cursor)?;
                    (
                        MixedEventItem::Event(Box::new(PositionedEvent {
                            position,
                            event: MixedEventKind::SysEx(BoundedSysExEntry {
                                representation_range: cursor..next,
                                timing_delta,
                                status: LocatedByte {
                                    value: 0xf0,
                                    offset: timing_end,
                                },
                                payload_length: LocatedByte {
                                    value: 7,
                                    offset: length_offset,
                                },
                                framing: None,
                                payload: LocatedBytes {
                                    bytes: &bytes[payload_start..next],
                                    range: payload_start..next,
                                },
                            }),
                        })),
                        next,
                        position,
                        state,
                    )
                }
                0xff => dispatch_ff(bytes, cursor, timing_end, end, previous_position)?,
                0x90 => {
                    let (note, next) = decode_note_at(bytes, cursor, end, true)
                        .map_err(|source| MixedEventWalkError::MalformedNote { cursor, source })?;
                    let position = add_position(previous_position, note.timing.value, cursor)?;
                    (
                        MixedEventItem::Event(Box::new(PositionedEvent {
                            position,
                            event: MixedEventKind::Note(note),
                        })),
                        next,
                        position,
                        ActiveEventState::Note,
                    )
                }
                0xc0 if explicit_program => {
                    let next =
                        timing_end
                            .checked_add(2)
                            .ok_or(MixedEventWalkError::EventPastBound {
                                cursor,
                                required_end: usize::MAX,
                                event_end: end,
                            })?;
                    if next > end {
                        return Err(MixedEventWalkError::EventPastBound {
                            cursor,
                            required_end: next,
                            event_end: end,
                        });
                    }
                    let offset = timing_end + 1;
                    let value = bytes[offset];
                    if value > 127 {
                        return Err(MixedEventWalkError::HighBitData {
                            cursor,
                            offset,
                            observed: value,
                        });
                    }
                    let timing_delta = located_vlq(bytes, cursor, timing_end, cursor)?;
                    let position = add_position(previous_position, timing_delta.value, cursor)?;
                    (
                        MixedEventItem::Event(Box::new(PositionedEvent {
                            position,
                            event: MixedEventKind::Program(BoundedProgramEntry {
                                representation_range: cursor..next,
                                timing_delta,
                                status: LocatedByte {
                                    value: first,
                                    offset: timing_end,
                                },
                                program: LocatedByte { value, offset },
                            }),
                        })),
                        next,
                        position,
                        ActiveEventState::None,
                    )
                }
                0xb0..=0xbf => decode_midi_controller(
                    bytes,
                    cursor,
                    timing_end,
                    end,
                    previous_position,
                    LocatedByte {
                        value: first,
                        offset: timing_end,
                    },
                    true,
                )?,
                0xd0 => {
                    let (decoded, next) = decode_channel_pressure_entry_at(
                        bytes, cursor, end, true,
                    )
                    .map_err(|source| {
                        MixedEventWalkError::MalformedChannelPressure { cursor, source }
                    })?;
                    require_pressure_data(&decoded, cursor)?;
                    let position =
                        add_position(previous_position, decoded.entry.timing_delta.value, cursor)?;
                    (
                        pressure_item(position, decoded),
                        next,
                        position,
                        ActiveEventState::ChannelPressure,
                    )
                }
                0xe0 => {
                    let (decoded, next) =
                        decode_pitch_bend_entry_at(bytes, cursor, end, true).map_err(|source| {
                            MixedEventWalkError::MalformedPitchBend { cursor, source }
                        })?;
                    require_bend_data(&decoded, cursor)?;
                    let position =
                        add_position(previous_position, decoded.entry.timing_delta.value, cursor)?;
                    (
                        bend_item(position, decoded),
                        next,
                        position,
                        ActiveEventState::PitchBend,
                    )
                }
                observed => {
                    return Err(MixedEventWalkError::UnsupportedStatus {
                        cursor,
                        offset: timing_end,
                        observed,
                    });
                }
            };

            require_advance(cursor, next, end)?;
            items.push(item);
            cursor = next;
            previous_position = next_position;
            state = next_state;
        }

        Ok(())
    })();
    let error = match outcome {
        Ok(()) => None,
        Err(error) if retain_prefix => Some(error),
        Err(error) => return Err(error),
    };
    Ok((
        MixedEventWalk {
            event_range: bounds.event_range,
            items,
            consumed_range: start..cursor,
        },
        error,
    ))
}

fn decode_midi_controller(
    bytes: &[u8],
    cursor: usize,
    status_offset: usize,
    end: usize,
    previous_position: u32,
    status: LocatedByte,
    explicit_status: bool,
) -> Result<(MixedEventItem<'_>, usize, u32, ActiveEventState), MixedEventWalkError> {
    let data = status_offset + usize::from(explicit_status);
    let next = data
        .checked_add(2)
        .ok_or(MixedEventWalkError::EventPastBound {
            cursor,
            required_end: usize::MAX,
            event_end: end,
        })?;
    if next > end {
        return Err(MixedEventWalkError::EventPastBound {
            cursor,
            required_end: next,
            event_end: end,
        });
    }
    for (offset, &observed) in bytes.iter().enumerate().take(next).skip(data) {
        if observed > 0x7f {
            return Err(MixedEventWalkError::HighBitData {
                cursor,
                offset,
                observed,
            });
        }
    }
    let timing_delta = located_vlq(bytes, cursor, end, cursor)?;
    let position = add_position(previous_position, timing_delta.value, cursor)?;
    let controller = BoundedMidiController {
        representation_range: cursor..next,
        context: None,
        timing_delta,
        status,
        explicit_status,
        channel: (status.value & 0x0f) + 1,
        controller_number: LocatedByte {
            value: bytes[data],
            offset: data,
        },
        controller_value: LocatedByte {
            value: bytes[data + 1],
            offset: data + 1,
        },
    };
    Ok((
        MixedEventItem::Event(Box::new(PositionedEvent {
            position,
            event: MixedEventKind::MidiController(controller),
        })),
        next,
        position,
        ActiveEventState::MidiController { status },
    ))
}

fn dispatch_ff<'a>(
    bytes: &'a [u8],
    cursor: usize,
    ff_offset: usize,
    event_end: usize,
    previous_position: u32,
) -> Result<(MixedEventItem<'a>, usize, u32, ActiveEventState), MixedEventWalkError> {
    let tag_offset = ff_offset
        .checked_add(1)
        .ok_or(MixedEventWalkError::MalformedKnownTag {
            cursor,
            offset: ff_offset,
        })?;
    let observed = bytes
        .get(tag_offset)
        .copied()
        .filter(|_| tag_offset < event_end);
    match observed {
        Some(0x41) => {
            let required_end = ff_offset.checked_add(CONTROLLER_REMAINDER_LENGTH).ok_or(
                MixedEventWalkError::EventPastBound {
                    cursor,
                    required_end: usize::MAX,
                    event_end,
                },
            )?;
            if required_end > event_end {
                return Err(MixedEventWalkError::EventPastBound {
                    cursor,
                    required_end,
                    event_end,
                });
            }
            let controller = decode_bounded_controller_record(
                bytes,
                ControllerRecordBounds {
                    record_range: cursor..required_end,
                },
            )
            .map_err(|source| MixedEventWalkError::MalformedController { cursor, source })?;
            let position = add_position(previous_position, controller.timing_delta.value, cursor)?;
            Ok((
                MixedEventItem::Event(Box::new(PositionedEvent {
                    position,
                    event: MixedEventKind::Controller(controller),
                })),
                required_end,
                position,
                ActiveEventState::None,
            ))
        }
        Some(0x60) => {
            decode_context_mediated_note(bytes, cursor, ff_offset, event_end, previous_position)
        }
        _ => Err(MixedEventWalkError::UnsupportedFfTag {
            cursor,
            offset: tag_offset,
            observed,
        }),
    }
}

// This helper is called only at the validated range beginning in None state.
// Existing initial context/Note forms still use the unchanged normal dispatch.
fn decode_initial_context_patch_note(
    bytes: &[u8],
    cursor: usize,
    context_start: usize,
    event_end: usize,
    previous_position: u32,
) -> Result<Option<PatchDispatch<'_>>, MixedEventWalkError> {
    let leading_timing = located_vlq(bytes, cursor, event_end, cursor)?;
    let (context, after_context) = decode_ff60_context(bytes, context_start, event_end, cursor)?;
    let patch_timing = located_vlq(bytes, after_context, event_end, cursor)?;
    let tag = patch_timing.range.end;
    let pair = tag
        .checked_add(2)
        .and_then(|end| bytes.get(tag..end).filter(|_| end <= event_end));
    if pair != Some(&[0xff, 0x7c]) {
        return Ok(None);
    }
    let mismatch = || MixedEventWalkError::PatchContextMismatch {
        cursor,
        offset: tag,
        observed: bytes.get(tag).copied().filter(|_| tag < event_end),
    };
    if leading_timing.value != 0 || !matches!(context.payload_length.value, 7 | 8) {
        return Err(mismatch());
    }
    let mut outcome = decode_patch_transition(bytes, after_context, event_end, previous_position)?;
    let [MixedEventItem::PatchToNote(transition)] = outcome.items.as_mut_slice() else {
        return Err(mismatch());
    };
    if transition.context.is_some() {
        return Err(mismatch());
    }
    transition.initial_context = Some(BoundedInitialPatchContext {
        leading_timing,
        context,
    });
    transition.representation_range.start = cursor;
    Ok(Some(outcome))
}

fn decode_patch_transition(
    bytes: &[u8],
    cursor: usize,
    event_end: usize,
    previous_position: u32,
) -> Result<PatchDispatch<'_>, MixedEventWalkError> {
    let core = decode_bounded_patch_core(
        bytes,
        PatchCoreBounds {
            position_start: cursor,
            end: event_end,
        },
    )
    .map_err(|source| MixedEventWalkError::MalformedPatch { cursor, source })?;
    let payload_end = core.representation_range.end;
    let patch_position = add_position(previous_position, core.position.value, cursor)?;
    // A complete core at the exact musical-event bound needs no successor.
    // In particular, do not read the enclosing track tail as post-Patch timing.
    if payload_end == event_end {
        return Ok(PatchDispatch {
            items: vec![MixedEventItem::Patch(Box::new(PositionedPatch {
                position: patch_position,
                patch: core,
            }))],
            next: payload_end,
            next_position: patch_position,
            next_state: ActiveEventState::None,
        });
    }
    let post_pc = located_vlq(bytes, payload_end, event_end, cursor)?;
    let mut transition_cursor = post_pc.range.end;

    let following_tag = transition_cursor.checked_add(2).and_then(|end| {
        bytes
            .get(transition_cursor..end)
            .filter(|_| end <= event_end)
    });
    if following_tag == Some(&[0xff, 0x7c])
        || matches!(
            bytes
                .get(transition_cursor)
                .filter(|_| transition_cursor < event_end),
            Some(0xb0..=0xbf)
        )
    {
        // A length-delimited core can precede another explicit Patch or MIDI
        // Controller. Leave its successor's delta and payload to the common
        // walker: advancement is bounded, timing is added exactly once, and
        // no compact state is inherited across the Patch. The entire walk
        // still refuses transactionally if any successor is malformed.
        return Ok(PatchDispatch {
            items: vec![MixedEventItem::Patch(Box::new(PositionedPatch {
                position: patch_position,
                patch: core,
            }))],
            next: payload_end,
            next_position: patch_position,
            next_state: ActiveEventState::None,
        });
    }

    let controller_tag_end = transition_cursor.checked_add(2);
    if controller_tag_end.and_then(|end| bytes.get(transition_cursor..end)) == Some(&[0xff, 0x41]) {
        return decode_patch_controller_note(bytes, event_end, patch_position, core);
    }

    let (context, final_timing) = match bytes.get(transition_cursor).copied() {
        Some(0x90) if transition_cursor < event_end => (None, None),
        Some(0xff) if transition_cursor < event_end => {
            let (context, after_context) =
                decode_ff60_context(bytes, transition_cursor, event_end, cursor)?;
            let final_timing = located_vlq(bytes, after_context, event_end, cursor)?;
            transition_cursor = final_timing.range.end;
            (Some(context), Some(final_timing))
        }
        observed => {
            return Err(MixedEventWalkError::PatchContextMismatch {
                cursor,
                offset: transition_cursor,
                observed,
            });
        }
    };
    if bytes
        .get(transition_cursor)
        .copied()
        .filter(|_| transition_cursor < event_end)
        != Some(0x90)
    {
        return Err(MixedEventWalkError::PatchContextMismatch {
            cursor,
            offset: transition_cursor,
            observed: bytes.get(transition_cursor).copied(),
        });
    }

    let patch = decode_bounded_patch_representation(
        bytes,
        PatchRepresentationBounds {
            position_start: cursor,
            note_status_end: transition_cursor + 1,
        },
    )
    .map_err(|source| MixedEventWalkError::MalformedPatch { cursor, source })?;
    let (first_note, next) = decode_note_body_at(bytes, transition_cursor, event_end, true)
        .map_err(|source| MixedEventWalkError::MalformedNote { cursor, source })?;
    let interval = if let Some(final_timing) = &final_timing {
        add_position(post_pc.value, final_timing.value, cursor)?
    } else {
        post_pc.value
    };
    let first_note_position = add_position(patch_position, interval, cursor)?;
    let transition = BoundedPatchToNoteTransition {
        initial_context: None,
        representation_range: cursor..next,
        patch_position,
        first_note_position,
        patch,
        context,
        final_timing,
        first_note,
    };
    Ok(PatchDispatch {
        items: vec![MixedEventItem::PatchToNote(Box::new(transition))],
        next,
        next_position: first_note_position,
        next_state: ActiveEventState::Note,
    })
}

fn decode_patch_controller_note<'a>(
    bytes: &'a [u8],
    event_end: usize,
    patch_position: u32,
    patch: BoundedPatchCore<'a>,
) -> Result<PatchDispatch<'a>, MixedEventWalkError> {
    let controller_cursor = patch.representation_range.end;
    let timing = decode_7bit_be_vlq(bytes, controller_cursor, event_end).map_err(|source| {
        MixedEventWalkError::TimingVlq {
            cursor: controller_cursor,
            source,
        }
    })?;
    let controller_tag = controller_cursor.checked_add(timing.bytes_consumed).ok_or(
        MixedEventWalkError::EventPastBound {
            cursor: controller_cursor,
            required_end: usize::MAX,
            event_end,
        },
    )?;
    let controller_end = controller_tag
        .checked_add(CONTROLLER_REMAINDER_LENGTH)
        .ok_or(MixedEventWalkError::EventPastBound {
            cursor: controller_cursor,
            required_end: usize::MAX,
            event_end,
        })?;
    if controller_end > event_end {
        return Err(MixedEventWalkError::EventPastBound {
            cursor: controller_cursor,
            required_end: controller_end,
            event_end,
        });
    }
    let controller = decode_bounded_controller_record(
        bytes,
        ControllerRecordBounds {
            record_range: controller_cursor..controller_end,
        },
    )
    .map_err(|source| MixedEventWalkError::MalformedController {
        cursor: controller_cursor,
        source,
    })?;
    let controller_position = add_position(
        patch_position,
        controller.timing_delta.value,
        controller_cursor,
    )?;

    let mut items = vec![
        MixedEventItem::Patch(Box::new(PositionedPatch {
            position: patch_position,
            patch,
        })),
        MixedEventItem::Event(Box::new(PositionedEvent {
            position: controller_position,
            event: MixedEventKind::Controller(controller),
        })),
    ];
    let mut cursor = controller_end;
    let mut position = controller_position;
    let mut controller_count = 1;
    loop {
        let timing = located_vlq(bytes, cursor, event_end, cursor)?;
        let tag = timing.range.end;
        let observed = bytes.get(tag).copied().filter(|_| tag < event_end);
        let pair = tag
            .checked_add(2)
            .and_then(|end| bytes.get(tag..end).filter(|_| end <= event_end));
        let mismatch = || MixedEventWalkError::PatchContextMismatch {
            cursor,
            offset: tag,
            observed,
        };
        let (item, next, next_position, next_state) = if observed == Some(0x90) {
            let (note, next) = decode_note_at(bytes, cursor, event_end, true)
                .map_err(|source| MixedEventWalkError::MalformedNote { cursor, source })?;
            let next_position = add_position(position, note.timing.value, cursor)?;
            (
                MixedEventItem::Event(Box::new(PositionedEvent {
                    position: next_position,
                    event: MixedEventKind::Note(note),
                })),
                next,
                next_position,
                ActiveEventState::Note,
            )
        } else if pair == Some(&[0xff, 0x41]) && controller_count < 3 {
            controller_count += 1;
            dispatch_ff(bytes, cursor, tag, event_end, position)?
        } else if pair == Some(&[0xff, 0x60]) && controller_count <= 2 {
            // Only a single length-7/8 context immediately followed by an
            // explicit Note is evidenced in this Patch/Controller branch.
            let (context, after_context) = decode_ff60_context(bytes, tag, event_end, cursor)?;
            if !matches!(context.payload_length.value, 7 | 8) {
                return Err(mismatch());
            }
            let final_timing = located_vlq(bytes, after_context, event_end, cursor)?;
            if bytes
                .get(final_timing.range.end)
                .copied()
                .filter(|_| final_timing.range.end < event_end)
                != Some(0x90)
            {
                return Err(mismatch());
            }
            decode_context_mediated_note(bytes, cursor, tag, event_end, position)?
        } else {
            return Err(mismatch());
        };
        require_advance(cursor, next, event_end)?;
        items.push(item);
        cursor = next;
        position = next_position;
        // Controllers clear compact state. Never return a partial chain:
        // only its required explicit Note establishes the continuation state.
        if next_state == ActiveEventState::Note {
            return Ok(PatchDispatch {
                items,
                next: cursor,
                next_position: position,
                next_state,
            });
        }
    }
}

fn require_advance(
    cursor: usize,
    next: usize,
    event_end: usize,
) -> Result<(), MixedEventWalkError> {
    if next <= cursor {
        return Err(MixedEventWalkError::CursorDidNotAdvance { cursor });
    }
    if next > event_end {
        return Err(MixedEventWalkError::EventPastBound {
            cursor,
            required_end: next,
            event_end,
        });
    }
    Ok(())
}

fn decode_context_mediated_note(
    bytes: &[u8],
    cursor: usize,
    context_start: usize,
    event_end: usize,
    previous_position: u32,
) -> Result<(MixedEventItem<'_>, usize, u32, ActiveEventState), MixedEventWalkError> {
    let leading_timing = located_vlq(bytes, cursor, event_end, cursor)?;
    let (context, after_context) = decode_ff60_context(bytes, context_start, event_end, cursor)?;
    let following_timing = located_vlq(bytes, after_context, event_end, cursor)?;
    let following_offset = following_timing.range.end;

    // CCA-068: a single framed context followed by an explicit FF41 Controller.
    // Keep the ordinary Controller's exact range/timing and None continuation
    // state; the enclosing representation owns the additional context interval.
    if context.payload_length.value == 7
        && context.payload.bytes.starts_with(&[0x23, 0x60, 0])
        && following_offset
            .checked_add(2)
            .filter(|end| *end <= event_end)
            .and_then(|end| bytes.get(following_offset..end))
            == Some(&[0xff, 0x41])
    {
        let context_position = add_position(previous_position, leading_timing.value, cursor)?;
        let (item, next, position, state) = dispatch_ff(
            bytes,
            after_context,
            following_offset,
            event_end,
            context_position,
        )?;
        let MixedEventItem::Event(event) = item else {
            unreachable!()
        };
        let MixedEventKind::Controller(controller) = event.event else {
            unreachable!()
        };
        for field in [controller.controller_number, controller.controller_value] {
            if field.value > 0x7f {
                return Err(MixedEventWalkError::HighBitData {
                    cursor,
                    offset: field.offset,
                    observed: field.value,
                });
            }
        }
        return Ok((
            MixedEventItem::Event(Box::new(PositionedEvent {
                position,
                event: MixedEventKind::ContextMediatedController(
                    BoundedContextMediatedController {
                        representation_range: cursor..next,
                        context: BoundedControllerContext {
                            leading_timing,
                            context,
                        },
                        controller,
                    },
                ),
            })),
            next,
            position,
            state,
        ));
    }

    // Independently correlated in Sweeper and Reservist Revolt. Only this
    // length/prefix and an explicit Controller successor qualify. Context and
    // successor intervals advance the clock once each; compact state is then
    // established by the unchanged Controller decoder, never by the context.
    if context.payload_length.value == 7
        && context.payload.bytes.starts_with(&[0x57, 0x7f, 0])
        && matches!(
            bytes
                .get(following_offset)
                .filter(|_| following_offset < event_end),
            Some(0xb0..=0xbf)
        )
    {
        let context_position = add_position(previous_position, leading_timing.value, cursor)?;
        let (mut item, next, position, state) = decode_midi_controller(
            bytes,
            after_context,
            following_offset,
            event_end,
            context_position,
            LocatedByte {
                value: bytes[following_offset],
                offset: following_offset,
            },
            true,
        )?;
        let MixedEventItem::Event(event) = &mut item else {
            unreachable!()
        };
        let MixedEventKind::MidiController(controller) = &mut event.event else {
            unreachable!()
        };
        controller.representation_range.start = cursor;
        controller.context = Some(BoundedControllerContext {
            leading_timing,
            context,
        });
        return Ok((item, next, position, state));
    }

    if bytes
        .get(following_offset)
        .copied()
        .filter(|_| following_offset < event_end)
        == Some(0x90)
    {
        let (note, next) = decode_note_body_at(bytes, following_offset, event_end, true)
            .map_err(|source| MixedEventWalkError::MalformedNote { cursor, source })?;
        let total_delta = add_position(leading_timing.value, following_timing.value, cursor)?;
        let position = add_position(previous_position, total_delta, cursor)?;
        let representation = BoundedContextMediatedNoteEntry {
            representation_range: cursor..next,
            leading_timing,
            context,
            final_timing: following_timing,
            note,
        };
        return Ok((
            MixedEventItem::Event(Box::new(PositionedEvent {
                position,
                event: MixedEventKind::ContextMediatedNote(representation),
            })),
            next,
            position,
            ActiveEventState::Note,
        ));
    }

    let second_tag_end = following_offset.checked_add(2);
    if second_tag_end.and_then(|end| {
        bytes
            .get(following_offset..end)
            .filter(|_| end <= event_end)
    }) == Some(&[0xff, 0x60])
    {
        return decode_double_context_mediated_note(
            bytes,
            cursor,
            event_end,
            previous_position,
            leading_timing,
            context,
            following_timing,
        );
    }

    Err(MixedEventWalkError::PatchContextMismatch {
        cursor,
        offset: following_offset,
        observed: bytes.get(following_offset).copied(),
    })
}

fn decode_double_context_mediated_note<'a>(
    bytes: &'a [u8],
    cursor: usize,
    event_end: usize,
    previous_position: u32,
    leading_timing: LocatedVlq<'a>,
    first_context: BoundedFf60Context<'a>,
    inter_context_timing: LocatedVlq<'a>,
) -> Result<(MixedEventItem<'a>, usize, u32, ActiveEventState), MixedEventWalkError> {
    if first_context.payload_length.value != 6 {
        return Err(MixedEventWalkError::ContextLengthMismatch {
            cursor,
            offset: first_context.payload_length.offset,
            expected: 6,
            observed: first_context.payload_length.value,
        });
    }

    let second_context_start = inter_context_timing.range.end;
    let (second_context, after_second_context) =
        decode_ff60_context(bytes, second_context_start, event_end, cursor)?;
    if !matches!(second_context.payload_length.value, 7 | 8) {
        return Err(MixedEventWalkError::ContextLengthMismatch {
            cursor,
            offset: second_context.payload_length.offset,
            expected: 7,
            observed: second_context.payload_length.value,
        });
    }

    // The evidenced 6-to-8 composition requires both established routing-context
    // prefixes. Keep the earlier 6-to-7 decoder contract unchanged; channel
    // ownership is still resolved independently by the routing layer.
    if second_context.payload_length.value == 8 {
        for context in [&first_context, &second_context] {
            for (index, expected) in [0x57, 0x7f, 0x00].into_iter().enumerate() {
                if context.payload.bytes[index] != expected {
                    return Err(MixedEventWalkError::PatchContextMismatch {
                        cursor,
                        offset: context.payload.range.start + index,
                        observed: Some(context.payload.bytes[index]),
                    });
                }
            }
        }
    }

    let final_timing = located_vlq(bytes, after_second_context, event_end, cursor)?;
    let status_offset = final_timing.range.end;
    if bytes
        .get(status_offset)
        .copied()
        .filter(|_| status_offset < event_end)
        != Some(0x90)
    {
        return Err(MixedEventWalkError::PatchContextMismatch {
            cursor,
            offset: status_offset,
            observed: bytes.get(status_offset).copied(),
        });
    }

    let (note, next) = decode_note_body_at(bytes, status_offset, event_end, true)
        .map_err(|source| MixedEventWalkError::MalformedNote { cursor, source })?;
    let first_sum = add_position(leading_timing.value, inter_context_timing.value, cursor)?;
    let total_delta = add_position(first_sum, final_timing.value, cursor)?;
    let position = add_position(previous_position, total_delta, cursor)?;
    let representation = BoundedDoubleContextMediatedNoteEntry {
        representation_range: cursor..next,
        leading_timing,
        first_context,
        inter_context_timing,
        second_context,
        final_timing,
        note,
    };
    Ok((
        MixedEventItem::Event(Box::new(PositionedEvent {
            position,
            event: MixedEventKind::DoubleContextMediatedNote(representation),
        })),
        next,
        position,
        ActiveEventState::Note,
    ))
}

fn decode_ff60_context(
    bytes: &[u8],
    start: usize,
    event_end: usize,
    cursor: usize,
) -> Result<(BoundedFf60Context<'_>, usize), MixedEventWalkError> {
    let tag_end = start
        .checked_add(2)
        .ok_or(MixedEventWalkError::MalformedKnownTag {
            cursor,
            offset: start,
        })?;
    if tag_end > event_end || bytes.get(start..tag_end) != Some(&[0xff, 0x60]) {
        return Err(MixedEventWalkError::PatchContextMismatch {
            cursor,
            offset: start,
            observed: bytes.get(start).copied(),
        });
    }
    let length_offset = tag_end;
    let Some(length) = bytes
        .get(length_offset)
        .copied()
        .filter(|_| length_offset < event_end)
    else {
        return Err(MixedEventWalkError::MalformedKnownTag {
            cursor,
            offset: length_offset,
        });
    };
    let payload_start = length_offset + 1;
    let payload_end = payload_start.checked_add(usize::from(length)).ok_or(
        MixedEventWalkError::EventPastBound {
            cursor,
            required_end: usize::MAX,
            event_end,
        },
    )?;
    let Some(payload) = bytes
        .get(payload_start..payload_end)
        .filter(|_| payload_end <= event_end)
    else {
        return Err(MixedEventWalkError::EventPastBound {
            cursor,
            required_end: payload_end,
            event_end,
        });
    };
    Ok((
        BoundedFf60Context {
            range: start..payload_end,
            tag_range: start..tag_end,
            payload_length: LocatedByte {
                value: length,
                offset: length_offset,
            },
            payload: LocatedBytes {
                bytes: payload,
                range: payload_start..payload_end,
            },
        },
        payload_end,
    ))
}

fn located_vlq(
    bytes: &[u8],
    start: usize,
    end: usize,
    cursor: usize,
) -> Result<LocatedVlq<'_>, MixedEventWalkError> {
    let decoded = decode_7bit_be_vlq(bytes, start, end)
        .map_err(|source| MixedEventWalkError::TimingVlq { cursor, source })?;
    let vlq_end =
        start
            .checked_add(decoded.bytes_consumed)
            .ok_or(MixedEventWalkError::EventPastBound {
                cursor,
                required_end: usize::MAX,
                event_end: end,
            })?;
    Ok(LocatedVlq {
        value: decoded.value,
        bytes: &bytes[start..vlq_end],
        range: start..vlq_end,
    })
}

fn add_position(left: u32, right: u32, cursor: usize) -> Result<u32, MixedEventWalkError> {
    left.checked_add(right)
        .ok_or(MixedEventWalkError::PositionOverflow {
            cursor,
            left,
            right,
        })
}

fn require_pressure_data(
    decoded: &DecodedChannelPressureEntry<'_>,
    cursor: usize,
) -> Result<(), MixedEventWalkError> {
    let byte = decoded.entry.pressure_value;
    if byte.value >= 0x80 {
        return Err(MixedEventWalkError::HighBitData {
            cursor,
            offset: byte.offset,
            observed: byte.value,
        });
    }
    Ok(())
}

fn require_bend_data(
    decoded: &DecodedPitchBendEntry<'_>,
    cursor: usize,
) -> Result<(), MixedEventWalkError> {
    for byte in [decoded.entry.pitch_lsb, decoded.entry.pitch_msb] {
        if byte.value >= 0x80 {
            return Err(MixedEventWalkError::HighBitData {
                cursor,
                offset: byte.offset,
                observed: byte.value,
            });
        }
    }
    Ok(())
}

fn pressure_item(position: u32, decoded: DecodedChannelPressureEntry<'_>) -> MixedEventItem<'_> {
    MixedEventItem::Event(Box::new(PositionedEvent {
        position,
        event: MixedEventKind::ChannelPressure {
            entry: decoded.entry,
            entry_tag: decoded.entry_tag,
        },
    }))
}

fn bend_item(position: u32, decoded: DecodedPitchBendEntry<'_>) -> MixedEventItem<'_> {
    MixedEventItem::Event(Box::new(PositionedEvent {
        position,
        event: MixedEventKind::PitchBend {
            entry: decoded.entry,
            entry_tag: decoded.entry_tag,
        },
    }))
}

#[cfg(test)]
#[path = "explicit_program120_tests.rs"]
mod explicit_program120_tests;

#[cfg(test)]
#[path = "ff60_controller_bridge_tests.rs"]
mod ff60_controller_bridge_tests;

#[cfg(test)]
#[path = "sysex120_tests.rs"]
mod sysex120_tests;
