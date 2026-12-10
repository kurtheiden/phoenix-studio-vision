# Studio Vision Pro 4.5.1 CD research

This note records read-only observations from a Studio Vision Pro 4.5.1 CD
image and a Phoenix baseline at revision `686fc76`. It is a starting point
for checking for prior work and reproducing the observations. The image,
executable, projects, and detailed local reports are held separately.

## Disc and sample provenance

- Image name: `Studio Vision Pro 4.5.1 CD.dmg`.
- Image SHA-256: `123afa9402f9fae93d410ee342e5f4e1af03dfd59daec3e15c55ce8750dfa9b0`.
- macOS verified the UDIF checksums but could not mount the volume. Its payload
  is classic HFS: the volume signature at image offset 1024 is `BD`.
  The catalog was read directly using the HFS allocation block geometry and
  catalog B-tree. Finder type and creator and both fork lengths came from
  catalog records. Hashes came from the logical data forks.
- The catalog contains 16 byte-distinct candidates tagged `MID2` / `MIDA`,
  all with empty resource forks. These comprise eight Beatboy drum sequences,
  three Drum Clips projects, four ProtoLab projects, and `Vision Grooves`.
  No hash matched the available repository records. `Vision Grooves` matches
  the name and 300,483-byte size in the [earlier inventory](ARTIFACTS.md);
  its earlier hash was unavailable. The owner's private collection has not
  been reconciled.
- The 107 catalog entries tagged `Midi` / `MIDA` have no verified pairing
  with these projects. The CD also contains MIDI and Audio Reference Manuals,
  a QuickStart guide, and release notes. Export settings should be checked
  against those manuals before declaring MIDI differences to be parser bugs.

## Executable observations

The CD file `StudioVision Pro 4.5.1` is tagged `APPL` / `MIDA`.
Both forks differ from the separately cataloged 4.5.1 application in
[ARTIFACTS.md](ARTIFACTS.md). A shared version label does not establish
that the two copies contain identical loaders or packaging.

| Fork | Bytes | SHA-256 |
| --- | ---: | --- |
| Data | 3,170,320 | `0d50641b80cba8bd21ba0d2127dacddc5f41bc76a4ebb6d24f21617ee85adfad` |
| Resource | 2,431,293 | `e88257646ede637e3c184c85b943b89e04fa556d02be3afc9a9b5ce05d304abb` |

The data fork starts at image offset `0xac3d600` and begins with
`Joy!peffpwpc`. The outer PEF section table gives these on-disk ranges;
offsets below are relative to the data fork.

| Section kind | Offset | Stored bytes |
| --- | ---: | ---: |
| Code (0) | `0x2a0` | 3,264 |
| Unpacked data (1) | `0xf60` | 1,830 |
| Loader (4) | `0x80` | 536 |

The last declared section ends at `0x1686`. The remaining 3,164,554 bytes
have measured Shannon entropy of 7.961 bits per byte. No second literal
PowerPC PEF signature was found in the fork. This is consistent with a
wrapper around compressed or otherwise packed data. The packing method,
purpose of the tail, and location of the project reader remain unknown.
Two large PowerPC PEF signatures elsewhere in the image resolve to catalog
entries for GrooveMaker demo and SoundApp PPC.

The CD resource map has 73 types, versus 65 in the older inventory.
The additional types are `ckid`, `Megn`, `PInt`, `HotK`, `pURL`,
`MegC`, `ICON`, and `SKey`. These are resource identifiers. No
relationship to project serialization has been established.

## Phoenix baseline

- The read-only `phoenix-census` reported `MalformedSequenceCandidate`
  and zero sequences on 15 projects. The census covers the 166-byte
  descriptor path. This result does not establish file corruption.
- On `Ultima.vsn` the census returned
  `application_sequence_coverage_mismatch`. Direct `AppService` inspection
  explained the mismatch: the app enumerates `ULTIMA 3000 #1` through
  `#6`, while the census enumerates zero. The six app entries report
  `IncompleteSequenceStructure`, no track count, and export disabled.
  The other 15 projects had zero sequences in direct app inspection.
- No native reference export was generated or compared. The two inspection
  paths measure structural coverage; they provide no MIDI parity result.
- Local evidence, when present on this workstation, is under
  `samples/cd-451-baseline/`. The inventory maps CD filenames to SHA-256
  and report IDs. The notes and TODO record the emulator work still pending.

## Questions to carry forward

1. **What exposes the six Ultima sequence names, and where does track
   recovery stop?** Trace that exact path in Phoenix before assuming the
   census and app should enumerate the same population. Record the first
   failed structural check and the evidence needed to interpret it. A
   project filename or Finder tag is insufficient evidence for a layout rule.
2. **Does the other 4.5.1 executable expose more code?** Compare its PEF
   section table and resource map first. If it exposes a substantially
   larger code section, use file I/O call sites as leads for tracing how the
   original reader selects a layout. If both copies have small outer code
   sections, the project data and native exports remain independent sources
   of evidence while the wrapper is investigated.
3. **Can original Studio Vision open and export these projects?** Start with
   `ULTIMA 3000 #1`, then try a smaller Beatboy case and a ProtoLab case.
   Record the original app build, sequence identity, options, warnings,
   and hashes. Compare MIDI by track, musical time, and event when Phoenix
   can export the same sequence.

Before repeating an experiment or proposing a decoder change, reconcile these
questions against the [current research status](DECISIONS.md#current-research-status-cross-reference).
