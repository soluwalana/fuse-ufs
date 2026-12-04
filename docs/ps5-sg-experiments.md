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
| SG10 | Witcher (PS4 PSN if provenance confirmed; otherwise record actual provenance) one-session round trip, safe eject |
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
