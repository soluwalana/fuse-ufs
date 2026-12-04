# SG — transfer metadata and deferred allocation

Prerequisites: capture coverage v4, a disposable PS5 external volume, Magicka
installed on the console, and a usable backup or reinstall source. Preserve
SF images and original SF capture directories. Record console firmware, title
IDs, provenance, per-leg duration, reported free space, exact prompt text and
selection, and any database repair/eject. Capture metadata after a safe eject;
never attach the same device to two hosts simultaneously.

Recapture retained SF0 and SF1 images with v4 into a separate study directory.
Do not claim historical v3 snapshots contain the missing PDB bytes. Do not
attach restored SF1 to the console simply to recapture its metadata.

## Transfer lifecycle

| Label | Native operation before capture |
| --- | --- |
| SG0 | Format fresh external volume; baseline, no games |
| SG1 | Magicka console to external, safe eject |
| SG2 | Reconnect, move Magicka external to console, safe eject |
| SG3 | Reconnect only; record duplicate prompt if any, preserve console copy, safely eject |
| SG4 | Magicka console to external to console in one uninterrupted session, safe eject |
| SG5 | Reconnect only, record prompt and any cleanup, safe eject |
| SG6 | Repeat Magicka one-session round trip, safe eject |
| SG7 | Reconnect only, record prompt and any cleanup, safe eject |
| SG8 | LBP (PS4 disc) one-session round trip, safe eject |
| SG9 | Reconnect only, safe eject |
| SG10 | Witcher (PS4 disc base confirmed by SF1 BGFT source; record actual patch provenance) one-session round trip, safe eject |
| SG11 | Reconnect only, safe eject |

A duplicate prompt is an observation, not a reason to delete the console
copy. If it is necessary to resolve the prompt, retain the console copy
and record the action separately; SG3/5/7/9/11 can include reconciliation.
A clean transfer without a prompt is a useful control. If Magicka is missing
or cannot be safely moved, stop this sequence and record the actual state.
If all trials succeed, repeat Magicka pairs under additional labels before
starting the pressure experiment or note the negative result. Do not
interpret absence of a prompt as proof of no latent inconsistency.

## Allocation pressure (no reformat or restore between rounds)

Use the four-game CD, Witcher, Astro, LBP workload already measured in SF18
(~185 GB). Confirm all four exist on the console and sufficient free space
exists before starting. Each leg uses one uninterrupted session; safe eject
only at the checkpoints.

| Label | Native operation before capture |
| --- | --- |
| SG12 | Move batch console to external, same order |
| SG13 | Move batch external to console, same order |
| SG14 | Repeat SG12 |
| SG15 | Repeat SG13 |
| SG16 | Repeat SG12 |
| SG17 | Repeat SG13 |
| SG18 | Repeat SG12 only if more pressure needed |
| SG19 | Repeat SG13 if SG18 performed |
| SG20 | Reconnect without transfer; safe eject |

Track per-CG bitmap-free-but-mask-excluded regions, their actual block counts,
mask transitions, counter residuals, marker delta, payload placement and
PDB paths/content hashes. Pressure is measured by excluded-region state,
not just cumulative writes. Stop when reuse is observed or no exclusions
accumulate; additional cycles cannot prove a threshold if releases are eager.
No snapshots are taken mid-transfer, so direct endpoint transitions cannot
establish within-transaction ordering.

If the pressure sequence does not reproduce lazy release, perform a separate
single-title delete-vs-move experiment on a backed-up, reinstallable title
and record a new baseline; never delete the sole copy of a game.

## Analysis targets

- Associate BGFT task payload fields with title/content IDs and compare before
  and after a failed reconnect and successful control.
- Distinguish changes to app/patch/PlayGo metadata, prefix 0x6020, stamps, and
  inode 3. Do not treat correlation as proof of causality.
- Compare excluded regions and marker/counter residuals per CG against physical
  free bitmap; determine whether eager and lazy release correlate with task
  type or state.
- Test whether reuse occurs before apparent eligibility exhaustion at global
  and per-CG scales. No on-disk writer for uncertain fields until validated.

## Cross-title task control (SG21–SG26)

This extension preserves the existing SG0–SG20 labels. SF-v4 identified a
PlayGo d0 reference from LBP to Magicka's BGFT task. Test coexistence
without conflating it with the single-title round trips.

| Label | Native operation before capture |
| --- | --- |
| SG21 | Magicka console to USB |
| SG22 | LBP console to USB, Magicka remains present |
| SG23 | Magicka USB to console, leave LBP on USB |
| SG24 | Reconnect only; record any duplicate prompt or cleanup |
| SG25 | LBP USB to console |
| SG26 | Reconnect only |

Safe eject and capture after each row. Start only when both games have
verified console copies. Compare BGFT IDs, PDB 0xf431a paths, task payload
hashes, embedded manifests, directory presence, prefix/stamps and inode 3
before/after. Do not presume the historical cross-reference recurs after a
fresh install. Keep the verified console copy when resolving prompts.

## Inode 3 tail investigation (apply to every SG capture)

See [research reference, section 3.4](ps5-on-disk-research.md#34-tail-structure-and-allocator-workspace-hypothesis-sf-follow-up).
The tail is already included in the full inode 3 payload; no new raw
capture scope or additional large image is required for these checks.

For each state, record:

- Tail start = 12 + record_area_length; size = inode logical size minus
  tail start. SHA-256 of the header, record array and tail separately.
- Tail byte entropy, counts of zero/0xffffffff u32 words, exact runs,
  first/last nonzero positions, repeated 16-byte tuple frequencies and
  changed byte ranges. Report actual lengths and alignment; do not assume
  SF's 58,036-byte capacity on other geometries.
- For candidate integer lists, test little-endian global full-block,
  fragment, CG-relative and other plausible address interpretations
  against valid extents; report out-of-range values, duplicates, monotonic
  runs, missing indices, CG/region distribution and sentinel positions.
  Choose interpretations based on independent bitmap evidence, not just
  numeric magnitude. Never silently discard unexpected values.
- Cross-tabulate every valid candidate against prior/current bitmap state
  (all-free / mixed / allocated), prior/current FREE and PART bits,
  newly allocated/freed blocks, known metadata ownership, and candidate
  list gaps. Count overlap with excluded regions and compare against the
  background fraction of free/excluded blocks in the same CG and region;
  a nearly empty volume makes arbitrary valid indices likely to be free.
- Record both standard rotor/frotor values and any candidate proprietary
  search position, in explicit units. Check whether list endpoints
  cluster at region boundaries, current/next allocations, prior release
  runs or metadata blocks.
- For 16-byte candidates, retain every word, repeated tuples, transitions
  and coordinate ranges. Compare fields to CG/region indices, block
  counts, inode-table indices and initialized-inode watermarks; do not
  assign semantics without repeatable independent matches.
- Track tail identity independently of marker, record changes, prefix
  hash, PDB state, session boundaries and eager/deferred classification.
  Compare whether a tail persists or is overwritten after a no-transfer
  attachment, restart, identical operation, or unrelated game operation.

### Additional tail controls (SG27–SG32, optional)

These are low-cost metadata checkpoints, except for the two small-title
transfers. Continue from SG26 only if Magicka and LBP are safely back on
the console; otherwise record the actual state and defer the branch.
Do not reformat between these controls.

| Label | Native operation before capture | Principal question |
| --- | --- | --- |
| SG27 | Reconnect, idle for a recorded interval, safely eject | Does tail change absent a transfer? |
| SG28 | Reconnect, full console restart while external storage is attached, then safe eject | Does a new boot replace/preserve workspace? |
| SG29 | Magicka console to USB, safe eject | Is a new candidate list/tuple layout produced? |
| SG30 | Magicka USB to console, safe eject | Does the list track the actual release or another CG? |
| SG31 | Repeat the Magicka round trip in one session, safe eject | Is the same operation history-dependent? |
| SG32 | Reconnect only, safe eject | Does tail persistence correlate with application reconciliation? |

Record restart type and duration, idle interval, automatic background
updates/repairs, and exact chronological predecessors. Use normal console
shutdown/restart and safe eject, never intentional power loss.

If repeatability remains unclear, use an independent exact-baseline
branch with a retained full image and matched console game inventory:
perform the same single-title move twice, restoring only the external
baseline between trials and ensuring console state is equivalent as far as
observable. Label each restored baseline explicitly and do not treat
restore as a native mutation. This is not a complete reset of the
console's internal state. Avoid this control if it risks a sole copy or
the expected internal state cannot be recovered.

For geometry scaling, first reuse existing S/SA/SB/SC/SE/SF evidence rather
than acquire additional full images. Compare maximum observed list capacity
to floor((65536 - (12 + 52*ncg))/4), accounting separately for a leading
word or sentinel. A capacity-limited worklist should change maximum length
with the available tail size; persistent descriptor arrays should instead
show reproducible geometry-dependent semantics. Treat either result as
evidence, not proof.

### Decision criteria

H-T1 (scratch/workspace) gains support if identical operations with
comparable state produce different unrelated payloads, or otherwise idle
events replace the tail without changing allocation state. H-T2
(candidate worklist) gains support if valid sorted CG-local addresses are
enriched for subsequent allocation/reuse, show a repeatable coordinate
system and capacity behavior, or track a reproducible search cursor.
H-T3 (persistent index) gains support if fields predict a stable live
state across repeats, restarts and geometries. None of these observations
alone establishes causation. No tail writer is authorized by SG merely
because one hypothesis fits.

