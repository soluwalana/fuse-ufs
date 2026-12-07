# Sony PS5 USB extended storage: on-disk research reference

**Research checkpoint:** 2026-12-06, incorporating the Z1 raw/decrypted reserved-prefix investigation; earlier sections retain the 2026-12-04 SF0–SF20 and retrospective coverage-v4 evidence.

This document records reverse-engineered *on-disk observations*, not an official Sony specification. The goal is native-compatible filesystem inspection and reliable backup/restore of legitimately acquired games and their metadata. Game payloads remain opaque. This is not a package authentication or licensing specification.

See [PS5 profile](ps5-profile.md) for implementation status, [SG experimental protocol](ps5-sg-experiments.md) for next experiments, and [ufs-inspect](../scripts/ufs-inspect/README.md) for acquisition.

## 1. Evidence and confidence

| Classification | Meaning |
|---|---|
| Verified (SF) | Recomputed from the supplied SF or SF-v4 archive, using raw payload bytes and hash validation |
| Historical | Recorded in the preceding S/SA/SB/SC/SE research or handoff; not all calculations were independently rerun for this document |
| Candidate | A plausible interpretation that fits some observations, not a supported writer specification |
| Native observation | Console behavior recorded by the operator; internal console state was not acquired |
| Verified (Z1 prefix) | Operator-supplied raw/decrypted sector classification, hexadecimal dumps and direct ciphertext comparison; capacity arithmetic independently recomputed from the reported Z1 counts |

Evidence inventory:

| Artifact | Scope |
|---|---|
| sony-S0-S9.tar.gz and sony-allocation-evidence.json.gz | Earlier 256 GB training sequence, exact indirect pointer evidence |
| sony-experiments-alpha.tar.gz | SA and SE transitions, shared/restored baselines |
| sony-SB, sony-SC.tar.zst | Stellar Blade and LittleBigPlanet experiments |
| SE-baseline.summary.json.gz | Original 4 TB volume, independent geometry |
| sony-SF.tar.zst | 500 GB SSD, 21 native/restored checkpoints, coverage v3 |
| sony-SF-v4.tar.zst | Retrospective SF0/SF1 capture, coverage v4 |
| sony-historical-v4.tar.zst | 22 retrospective captures across three geometries, coverage v4; see section 3.5 |

The last two original archives were reopened for this document. Their SHA-256 digests are:

    sony-SF.tar.zst
    5c001b1bcfbbc830bd6a4d7e508fea845f064d10dce124a2b2ee11905909a407
    sony-SF-v4.tar.zst
    08444f860a75cc24fb455565ad74b6ff6118cf802ed35e186a098182c85c290c

All 22,037 SF and 2,448 SF-v4 raw payload references (including indirect evidence) reconstructed with the advertised lengths and SHA-256 values. SF logical referenced payload bytes: 1,074,177,350; SF-v4: 122,972,211. These archives are research inputs held separately, not embedded here. No keys, download URLs, raw PDBs or package contents are published by this document.

Every SF checkpoint has zero recorded standard verifier findings, zero candidate claimed-free fragments, and zero bytes classified as unowned or provider tail by the expanded inspector. These are bounded checks, not a full fsck, proof of exclusive ownership, evidence of crash consistency, or certification of writable console compatibility. V3 did not collect many application payloads; absence of a captured PDB is not evidence that the PDB was absent.

## 2. Filesystem geometry and address conventions

All offsets in this document refer to the offline decoded UFS2 volume, unless explicitly relative to a structure or identified as **raw backing-device offsets**. The reserved 64 KiB prefix has mixed encryption domains at the same physical offsets (section 7.1). Numbers are little-endian for the Sony UFS2 samples except where explicitly marked otherwise. Physical encrypted images must be acquired and analyzed through the existing read-only storage workflow.

| Parameter | Observed value |
|---|---:|
| Primary superblock byte offset | 0x10000 |
| UFS2 magic | 0x19540119 at superblock +0x55c |
| Logical sector accounting unit (di_blocks) | 512 bytes |
| Fragment | 8,192 bytes |
| Full filesystem block | 65,536 bytes (8 fragments) |
| Fragments per full CG (fpg) | 425,984 |
| Complete blocks per full CG | 53,248 |
| Inodes per CG (ipg) | 26,624 |
| Inodes per full inode block | 256 |
| Indirect pointers per full block | 8,192 (64-bit) |
| sblkno / cblkno / iblkno / dblkno | 16 / 24 / 32 / 864 fragments |
| csaddr | 864 fragments |
| Full CG span | 3,328 MiB = 3.25 GiB |
| Ordinary Sony allocation region | 2,048 complete blocks = 128 MiB |
| Regions per full CG | 26 (0 through 25) |

| Sample | Raw device bytes | CGs | Inode 3 record bytes |
|---|---:|---:|---:|
| 256 GB Samsung (historical) | 256,641,603,584 | 74 | 3,848 |
| 500 GB SF | 500,107,862,016 | 144 | 7,488 |
| 4 TB original (historical) | 4,000,787,030,016 | 1,147 | 59,644 |

A normal CG layout (not to scale):

    CG base (fragment cg * fpg)
    +-------------------+-----------------------+-------------------+
    | pre-SB space      | alternate SB / CG     | inode table       |
    +-------------------+-----------------------+-------------------+
    0                  16                      32                 864
    |<------ special handling in region zero ---------------------->|
    Region 0 includes reserved structures and ordinary data
    Region 1 ... Region 25: ordinary 2,048-block regions

The CG0 prefix before the alternate superblock is reserved; later CGs can use pre-superblock space for ordinary data. The global summary extent is also reserved. Never assume an entire region zero is physically reserved.

For a full CG, local bitmap byte i describes complete block i: bit j is the free bit for fragment 8*i+j. One means free. 0xff means all fragments free; 0x00 all allocated; other bytes mixed. Compute using cg.ndblk, not bitmap padding, and ignore incomplete final blocks when counting full-block region eligibility.

Historical final CG caveats: the 256 GB sample has 28,936 complete blocks (264 + 14*2,048); the 4 TB sample has 24,957 complete blocks plus three fragments. Some counter fits favor a shortened **first** region, while fixed mask alignment with a shortened **last** region explains many observations. Do not unify these hypotheses without independent tests. Exact-multiple and partial-fragment edge cases remain open.

## 3. Hidden inode 3

This is a proprietary allocation table stored in a structurally ordinary UFS2 regular inode, not a generic UFS2 feature. The PS5 profile must reserve it; normal UFS2 inode 3 remains ordinary.

Verified SF0 inode attributes: mode 0o100000 (regular file, no permission bits), nlink 1, size 65,536, di_blocks 128, direct[0] = 880, all other direct/indirect and external attribute pointers zero. No directory link is expected. The address 880 is an observation, **not a constant**. Resolve the inode, validate the entire extent and its allocation bitmap, and preserve it even if a malformed directory references it.

### 3.1 Table layout

    Inode 3 data (65,536 bytes)
    +--------+--------+--------+------------+------------+-----+----------+
    | word 0 | bytes  | marker | CG0 record | CG1 record | ... | tail     |
    +--------+--------+--------+------------+------------+-----+----------+
    0x0000   0x0004   0x0008   0x000c       0x0040
     u32      u32      u32        52 B          52 B          unspecified

| Offset | Encoding | Meaning / observation |
|---|---|---|
| 0x00 | u32 | 48,136 (0x0000bc08), observed invariant in the 97-capture sweep; semantics unknown |
| 0x04 | u32 | Record area length = ncg * 52 |
| 0x08 | u32 | Mutation marker; equals low 32 bits at primary superblock +0x290 |
| 0x0c | array | One 52-byte record per CG in CG order |
| 12 + ncg * 52 | bytes to EOF | Uninterpreted trailing region; preserve exactly |

For SF, records end at 7,500 (0x1d4c), leaving 58,036 tail bytes. For 74 CGs records end at 3,860, leaving 61,676 bytes; for 1,147 CGs records end at 59,656, leaving 5,880 bytes.

### 3.2 Coupled superblock fields

Offsets below are relative to the primary superblock, not the disk.

    +0x290    +0x294    +0x298    +0x29c    +0x2a0    +0x2a4
    [marker]  [  0  ]   [  2  ]   [  0  ]   [  3  ]   [0x140000]
       |
       +-------------------- matches inode 3 header +0x08

All six values are observed u32 words. Treat these as raw Sony bytes, even if a stock UFS2 decoder assigns them conventional names. The values 2 and 3 help recognize the extension together with geometry and table validation; inode number alone is insufficient. The upper word 0x140000 is not part of inode number 3.

**Historical sweep (2026-12-06):** reconstructed and SHA-256-verified all 97 primary superblocks, corresponding inode 3 payloads and 13,268 captured cylinder-group superblocks from S0–S9, SB, SC, SF, SF-v4, SG, S105–S114, P, SP, X and Z. This covers 95 named states (two retrospective duplicates), 74- and 144-CG geometries, not the 4 TB baseline. The five words following the primary marker were exactly 0, 2, 0, 3, 0x00140000 in every capture; the marker matched inode 3 header +0x08 in all 97 captures. Every captured cylinder-group superblock had **all 24 bytes at +0x290–0x2a7 zero**, including the CG0 copy. Do not propagate the primary extension into these alternate copies. Preserve the five observed primary-format constants rather than assigning speculative semantic names. The raw extension occupies the final 24 bytes of the region decoded as fsmnt by the current UFS decoder, beyond the NUL-terminated mountpoint string. The value 0x140000 equals 20 filesystem blocks in the sampled geometry, but a length interpretation is not established.

Across the sampled primary superblocks the bytes after the UFS2 magic at +0x560 through the end of the 8 KiB captured extent were all zero. Variation in the preceding bytes was confined to the marker and decoded ordinary filesystem fields (geometry, filesystem identity, time, CG rotor and free/directory/inode counters). No further changing opaque superblock field was found in this sweep.

### 3.3 Per-CG record layout

Record n starts at 12 + 52*n.

    Offset   00    04    08    0c    10    14    18
             [ W0 ][ NB ][ NF ][ H0 ][ H1 ][ H2 ][ H3 ]
    Offset   1c    20    24    28    2c    30
             [ H4 ][ H5 ][ H6 ][ H7 ][ FREE ][ PART ]
             All 13 words are 32-bit little-endian.

| Offset | Name used in research | Interpretation |
|---|---|---|
| 0x00 | W0 | Observed invariant: zero; semantics unknown |
| 0x04 | NB | Region-zero free full-block count candidate, high bit observed set |
| 0x08 | NF | Region-zero free-fragment count candidate |
| 0x0c | H0 | Candidate incomplete-terminal-block indicator; see 3.3.1 |
| 0x10 | H1 | Free contiguous fragment runs of length 1, candidate |
| 0x14 | H2 | Length 2 |
| 0x18 | H3 | Length 3 |
| 0x1c | H4 | Length 4 |
| 0x20 | H5 | Length 5 |
| 0x24 | H6 | Length 6 |
| 0x28 | H7 | Length 7 |
| 0x2c | FREE | Completely free region advertisement / eligibility mask |
| 0x30 | PART | Partial-region eligibility mask (stateful; not simply every mixed region) |

High bit 31 is an observed invariant on NB, FREE and PART in all 13,268 swept records. Its semantics are unknown. Bits 0–25 of FREE and PART index regions; bits 26–30 were clear in every swept record. Preserve the existing upper bits on write; a genuinely different layout requires independent validation. Region zero is generally omitted from PART. In a full CG with a fixed coordinate convention, region r covers complete blocks [2048*r, 2048*(r+1)). Keep mask coordinates and counter coordinates separate in candidate models.

The counter interpretations are strong historical candidates, not immutable identities. In particular:

- CG0 summary/root fragment accounting can differ from ordinary counts. Historical 256 GB CG0 had two 0xfe bitmap bytes but Sony counted seven free fragments; historical 4 TB CG0 had 0xf8 and 0xfe, with Sony reporting five free fragments and one length-seven histogram run.
- Historical H3/H6 reached 0xffffffff after earlier zero counts. This suggests stale incremental accounting or a wrong field interpretation; do not intentionally reproduce unsigned underflow.
- Final CG counter and mask coordinates may differ. Historical S7 showed an advertised-free region with occupied blocks in the final CG. SF has no such false positives under the fixed region calculation, but that is not a universal invariant.
- Historical tails include zero, all-0xff, high entropy and increasing integer sequences; they can change independently of the record array. Their purpose is unknown. Preserve them; do not treat them as an operation log or disposable padding.

#### 3.3.1 Historical record sweep and final-CG geometry

The same 97 captures yielded 13,268 inode 3 records (740 from the 74-CG geometry and 12,528 from the 144-CG geometry). Each decoded record matched the recorded parsed words. W0 was zero everywhere, bit 31 was always set on NB/FREE/PART, and FREE/PART bits 26–30 were always clear. The leading inode 3 word was 0xBC08 in all captures. These are observed format invariants, not proof of their semantic names.

H0 was zero in every record except the final CG of the 144-CG geometry, where it was 1 in all 87 capture instances. The final CG has 132,611 fragments (16,576 complete blocks plus three fragments), while the final CG of the 74-CG geometry has 231,488 fragments (28,936 complete blocks). The terminal bitmap byte on the 144-CG volume varied: 0x07 (all three fragments free) in 69 captures, 0x00 (none free) in 16, and 0x04 (one free) in two. H0 remained 1 regardless of the allocation state, while NF was respectively 3, 0 and 1. Thus the strongest candidate for H0 is a geometric incomplete-terminal-block indicator, rather than a count of free runs. It matched bool(cg.ndblk % fs_frag) for every sampled final CG. The historical 4 TB final CG also had a partial block and a nonzero H0 according to the earlier record, but its exact bytes were not included in this sweep. Preserve H0 on existing volumes until additional geometries validate synthesis.

For the final CG's NB count (with bit 31 masked off), the short-first-region candidate is materially better than a fixed first region or a short last region:

| Candidate NB window | 74-CG matches (of 10) | 144-CG matches (of 87) | Total (of 97) |
|---|---:|---:|---:|
| First shortened region, full_blocks % 2048 (or 2048) | 8 | 74 | 82 |
| Fixed first 2048 blocks, minus missing blocks | 7 | 57 | 64 |
| Fixed first 2048 blocks | 0 | 1 | 1 |
| Last shortened region | 0 | 0 | 0 |

Computed by counting 0xff bitmap bytes in the specified windows; final partial bitmap byte excluded. On clean empty baselines the short first region contains 264 or 192 full blocks, of which 158 or 86 are free, respectively (106 metadata blocks). Remaining mismatches include S8/S9 (advertised 183, physical 158), SF5–SF9/SF17–SF20 and SB4 (87 vs 86), and SF15/SB2/SB8 (0 vs 86). These are not explained by the simple candidate; stale native incremental accounting and differences in update policy remain plausible. Do not assert that masks share the counter window's coordinates. The existing eager writer already uses the short-first counter candidate and preserves H0, W0 and upper flag bits.

High-valued H1–H7 words (at least 0x80000000) occurred in 58 slot observations across the sweep, reinforcing that raw native histogram values are not always physical run counts. Do not deliberately reproduce apparent underflows.

### 3.4 Tail structure and allocator-workspace hypothesis (SF follow-up)

Reconstructed the inode 3 payload in each of SF0–SF20 directly from the
deduplicated archive and verified its advertised SHA-256 before analysis.
In SF the record array ends at byte 7500 (0x1d4c). The tail is therefore
58,036 bytes, or 14,509 little-endian u32 words. There are eight distinct
tail SHA-256 values. The following digest prefixes identify exact byte
equality, not merely similar visual patterns.

| Tail SHA-256 prefix | Snapshots | Observed layout |
|---|---|---|
| e2d0ca77f39a | SF0 | 3,372 repeating 16-byte tuples (0, 0, 256, 0), then zeros |
| 9e6c1119c6d6 | SF1, SF3, SF7, SF15, SF16 | One zero u32, then 14,508 words of 0xffffffff |
| 2e2d0442f2ef | SF2, SF5, SF11 | Identical high-entropy bytes; 708 leading zero bytes; byte entropy ~7.981 bits |
| 688c0ad29bdb | SF4, SF9, SF10, SF12–14, SF17 | All zero |
| 0e112d3ab907 | SF6 | Zero u32, then 14,508 strictly increasing block-number candidates |
| 3daa3c9b022c | SF8 | Zero u32, 13,079 strictly increasing block-number candidates, then 1,429 words of 0xffffffff |
| 10ffe5ecd134 | SF18 | Structured 16-byte tuples, followed by zeros |
| b3ff2c6fe0d9 | SF19, SF20 | Zero u32, then 14,508 strictly increasing block-number candidates |

Illustrative layouts (all offsets relative to the tail, not the inode
record or the volume):

    SF6 / SF19 / SF20:
    +--------+-------------------------------------------+
    | u32 0  | 14,508 ascending candidate block indices  |
    +--------+-------------------------------------------+

    SF8:
    +--------+-----------------------+-------------------+
    | u32 0  | 13,079 indices        | 1,429 0xffffffff  |
    +--------+-----------------------+-------------------+

    SF0, grouped from tail offset zero:
    +--------+--------+--------+--------+
    | u32 0  | u32 0  | u32 256| u32 0  | x 3,372
    +--------+--------+--------+--------+
    followed by zero bytes

    SF18, first four tuples at tail offset zero:
    (0, 7196, 256, 366)
    (0, 7196, 256, 367)
    (0, 7196, 256, 368)
    (0, 7196, 256, 369)
    ... additional tuples; semantics unknown.

The tuple grouping is a candidate layout, not evidence of a C struct.
The value 256 also happens to equal the observed number of inodes per
inode-table block; no semantic link has been established. In particular,
do not assign descriptor fields solely because their values look familiar.

#### Integer arrays: physical bitmap cross-check

Treat zero and 0xffffffff separately from the candidate block indices.
With 53,248 complete blocks per full CG, a candidate global block number
b maps to CG floor(b / 53248), local block b % 53248, global fragment
8*b, and byte offset 65536*b. Under this interpretation all candidate
indices in each observed array fall within ONE CG, not a random
filesystem-wide distribution.

| Snapshot | Index count | Global inclusive range | CG | Local inclusive range | Missing indices inside span |
|---|---:|---|---:|---|---:|
| SF6 | 14,508 | 0x1ffe34–0x2036f5 | 39 | 20,020–34,549 | 22 |
| SF8 | 13,079 | 0x23f679–0x2429b4 | 44 | 13,945–27,060 | 37 |
| SF19/20 | 14,508 | 0xbf067–0xc2915 | 14 | 36,967–51,477 | 3 |

All listed indices are unique, strictly increasing and point to complete
bitmap-free blocks (0xff) both before and after the corresponding
operation (SF5→SF6, SF7→SF8, SF18→SF19). SF19→SF20 retains the exact
tail. The missing indices within each span are also bitmap-free at both
endpoints. Thus the gaps are NOT explained by occupied blocks in the
captured endpoint bitmaps. The lists cannot simply be a complete scan
of all currently free blocks within their span.

All three lists overlap bitmap-free regions excluded from the Sony FREE
mask; SF8 also overlaps advertised region 6. The candidate CGs' FREE/PART
words and standard rotor/frotor fields are unchanged across the respective
transitions. The standard rotor positions (in fragments) are 16376,
344056, and 425976 for CG39, CG44, and CG14, respectively; none directly
matches the candidate list start. A separate Sony search cursor remains
possible.

#### Competing explanations

| Hypothesis | Supporting observation | What would weaken it |
|---|---|---|
| H-T1: Persisted allocator scratch/workspace or reused temporary buffer (leading candidate) | Multiple incompatible layouts; capacity-filling arrays; sentinel padding; identical high-entropy contents after unrelated operations | A reproducible persistent schema whose entries track live state across operations/restart |
| H-T2: Cached free-block candidates / bounded search worklist | Sorted, nearly consecutive, CG-local free indices; repeated maximum list length; excluded regions represented | Candidate indices routinely outside valid geometry or unrelated to allocator/search state; no stable address interpretation |
| H-T3: Proprietary persistent secondary allocation/index structure | Structured tuples, list persistence across SF19→SF20 | No stable invariants across geometry, lifecycle or relevant mutations; reproducible arbitrary buffer remnants |

H-T1 and H-T2 need not be mutually exclusive: a transient candidate
worklist may be serialized as part of an entire 64 KiB allocation-table
buffer. Identical high-entropy data is not proof of uninitialized memory,
and persistence over a single reconnect is not proof of required durable
state. The endpoint evidence cannot show whether a candidate was used
temporarily or whether a gap reflects a transient allocation, filtering
rule or earlier search history. Do not infer causal direction from
coincidence with eager/deferred release.

The SG protocol defines checks for these hypotheses, including identical
operations repeated from an exact baseline, attach-only/restart controls,
cross-geometry capacity scaling and correlations with the authoritative
bitmap, region masks, standard rotors and newly allocated/freed extents.

**Implementation rule:** retain the complete tail verbatim. No zeroing,
reconstruction, allocation decisions derived from candidate indices, or
tail modification is justified yet.

### 3.5 Cross-geometry evidence: probable uninitialized-buffer persistence

The retrospective coverage-v4 archive (22 states across 256 GB, 500 GB
and 4 TB geometries) materially changes the ranking of H-T1–H-T3.
The preceding analysis validated 29,930 payload references representing
1,540,848,402 logical bytes. SD remains held out.

All offsets below are absolute within the 65,536-byte inode 3 data
payload, not relative to the tail or volume.

#### Unrelated application telemetry in SC1

SC1 (LittleBigPlanet installation, 144 CGs) contains UTF-16LE telemetry
JSON in the area following the allocation records:

| Start offset | Characters | Validation |
|---|---:|---|
| 0x8010 | 527 | Partial JSON |
| 0xc010 | 850 | Complete, parses as JSON |

The complete object contains application/network telemetry configuration
including isBgsSource, config.events, client:ApplicationError,
client:NetworkError and client:SmartPrefetch. The strings begin 16 KiB
apart, each 16 bytes after a 16 KiB boundary. Neither the alignment nor
the contents establish the original memory allocator or privilege level.
Full telemetry strings and any embedded values are intentionally omitted.

This is direct evidence that unrelated application data exists in the
nominal tail, not merely an inference from entropy or numerical patterns.

#### Cross-volume identical suffix

SE0 (4 TB, 1,147 CGs) and SF2 (500 GB, 144 CGs) contain identical
bytes at every absolute inode-relative offset from 0xe90c through
0xffff inclusive: 5,876 of 5,876 bytes match.

The 4 TB record area ends at 0xe908, followed by a zero u32 and that
suffix. The 500 GB record area ends at 0x1d4c. This favors a common
fixed-size buffer or common data source over a volume-specific
allocation structure anchored to the start of the tail. High entropy
does not establish that bytes are cryptographic material.

#### Fixed-offset candidate arrays

| Observation | S1 | SB1 |
|---|---:|---:|
| CG count | 74 | 144 |
| Tail size | 61,676 B | 58,036 B |
| Candidate u32 count | 1,449 | 1,449 |
| Start offset | 0x6e90 | 0x6e90 |
| End offset (exclusive) | 0x8534 | 0x8534 |
| Unique indices | 1,449 | 1,449 |
| Valid, bitmap-free global block candidates | All | All |

The arrays occupy exactly 5,796 bytes at identical absolute offsets
despite different record lengths and tail capacities. This weakens a
universal tail-relative worklist format. It remains possible that some
remnants originate in allocation candidate arrays; their presence
does not establish that they are subsequently consumed by the driver.

    S1:   [header + 74 records] [fill ...] [1,449 u32] [fill ...]
                                 0x0f14    0x6e90     0x8534
    SB1:  [header + 144 records] [fill ..] [1,449 u32] [fill ...]
                                  0x1d4c   0x6e90     0x8534
    SC1:  [header + records] [...] [JSON ...] [...] [JSON ...]
                                    0x8010           0xc010
    SE0:  [header + 1,147 records ........] [0] [identical suffix]
                                             0xe908  0xe90c

#### Other structured remnants

Representative 16-byte tuples, interpreted as four LE u32 values:

| State | Tuple |
|---|---|
| S4 | (895452, 0, 9715, 256) |
| SA0 | (138, 0, 7196, 256) |
| S5 | (0, 0, 0, 256) |
| SB0 | (0, 0, 256, 0) |

S4 includes 3,280 unique candidate block addresses in CG16, all
bitmap-free; the analogous SA0 field includes repeated small values,
some corresponding to occupied blocks. A universal descriptor
interpretation is not established. The S5 and SB0 last nonzero words
are at absolute offset 0xf004, leaving approximately 4 KiB of zeros.
Compare absolute offsets as well as tail-relative offsets.

#### Revised model and possible kernel origin

    64 KiB inode 3 data block
    +-----------------------------------------------+
    | 12-byte header                                |
    +-----------------------------------------------+
    | ncg * 52-byte allocation records              |
    +-----------------------------------------------+
    | Remaining bytes: probable reused buffer       |
    |   candidate arrays / descriptor-like data     |
    |   unrelated telemetry / fill patterns         |
    |   high-entropy bytes                          |
    +-----------------------------------------------+

H-T1 (reused buffer remnants) is strongly supported. H-T2 (allocator
candidate workspace) remains plausible as the origin of some remnants.
H-T3 (the entire tail is a required persistent allocation index) is
substantially weakened, although a smaller meaningful structure within
some tails is not excluded.

The leading architectural hypothesis is incomplete initialization of a
kernel-side filesystem buffer before full-block writeback. Inode 3 is
hidden from the normal directory namespace, stores per-CG allocation
metadata, and carries a mutation marker coupled to the superblock.
These are normally managed by the kernel filesystem implementation,
not ordinary application file writes.

A candidate sequence:

    acquire/reuse a 64 KiB buffer
        -> initialize header and ncg records
        -> leave some remaining bytes unchanged
        -> persist the full block

Application telemetry is compatible with this mechanism: kernel-managed
I/O buffers can contain data supplied by userspace. A privileged
userspace service, shared buffer, deliberate common template, or
incomplete copying from another source cannot be excluded. There is no
native code or runtime memory instrumentation establishing the actual
write path, buffer provenance, or privilege boundary.

#### Confidentiality implications

Persisting unrelated data on removable storage may constitute an
unintended information disclosure, even when the filesystem remains
structurally valid. If the source is recycled privileged memory, the
possible impact could extend beyond telemetry to sensitive state or
internal addresses. Such outcomes are conditional, not observed
findings. No kernel pointer, credential, cryptographic key,
privilege-boundary crossing, or exploitability has been demonstrated.
The volume's encryption and access requirements matter to actual impact.

Keep original evidence access-controlled. Publish structural findings,
offsets, lengths and hashes rather than raw unrelated memory contents.
If evidence establishes a security defect, consider coordinated
disclosure to Sony. Do not claim confirmed kernel-memory leakage or
severity on disk evidence alone.

**Writer implication:** preserve existing tail bytes verbatim for now.
The observations substantially reduce the likelihood that every byte
must be reverse engineered, but do not establish that clearing the tail
is native-compatible. Never serialize uninitialized host memory when
constructing new metadata. Any deliberate tail initialization requires
separate validation on disposable images.

SG should continue checking persistence across attach/restart, equivalent
operations and different geometries, comparing fixed absolute offsets
and classifying rather than publishing unrelated application data.

## 4. Allocation management

### 4.1 Physical truth versus eligibility

Standard UFS2 fragment bitmaps, valid geometry and ownership determine whether a physical block can be reused. Sony masks add a state-dependent allocation index; they are not an authoritative measure of available capacity. A cleared mask bit is not evidence of a live owner. A set bit is not permission to overwrite data.

Observed endpoint state diagram:

    +-------------------------+
    | Bitmap-free / advertised|
    +------------+------------+
                 | allocate
                 v
    +-------------------------+
    | Occupied / not advertised|
    +-------+-----------+-----+
            |           |
     eager  |           | deferred release
     release|           v
            |   +-------------------------+
            |   | Bitmap-free / excluded  |
            |   +-----------+-------------+
            |               | later reuse
            |               +----> occupied
            v
      free / advertised

A partially free region has additional PART state. The diagram deliberately omits unresolved partial eligibility transitions. The excluded-to-occupied edge is verified at snapshot endpoints, **not** a claim that Sony never sets the free bit transiently inside the transaction.

### 4.2 Allocation classes (historical evidence)

PS4 app.pkg and patch.pkg payload inodes often carry flags 0x60000000 and occupy large contiguous runs outside region zero; their indirect tables were observed in region zero. A historical S1 Magicka payload occupied 47,719 contiguous data blocks. S5 LBP payload runs included 51,200-block runs (25 nonzero regions per CG). Unflagged PS5 payloads have been observed in both region zero and nonzero regions. These are allocation patterns, not fully decoded flag semantics.

A candidate PART rule requires at least one complete free block and accounts for previous eligibility / allocation class. Mixed fragments alone do not explain all observations. Do not write a PART reconstruction based only on nonzero free bitmap bytes. Logical pointer order is not a chronological allocation trace.

### 4.3 Eager and deferred release

Two distinct accounting outcomes occur:

| Outcome | Standard bitmap | Sony record / marker |
|---|---|---|
| Eager release | Frees payload blocks | Marker commonly rises near one per full block; availability is restored for many regions |
| Deferred release | Frees payload blocks | Marker increases by only a few or a few dozen; formerly occupied regions can remain excluded |

These names describe observed effects, not confirmed internal function names. Neither PS4/PS5, disc/digital, move/delete, nor title identity alone determines the behavior. Same-title controlled repeats are necessary. The marker is not a reliable operation count: historical PS4 allocation was approximately one increment per block, PS5 allocations often approximately two; SF11 and SF13 depart from simplistic fixed multipliers. A round trip can increment the marker millions of times with almost no net bitmap changes.

### 4.4 SF transition evidence (recomputed)

Counts A and D are complete blocks transitioning from all-free to not-all-free and vice versa, not counts of allocator calls. Excluded regions = all bitmap bytes 0xff in a complete-block region under the fixed 2,048-block alignment, with corresponding FREE bit clear. Count actual blocks for shortened regions.

| State | Operation | A | D | Marker delta | Excluded regions | Reused excluded regions |
|---|---|---:|---:|---:|---:|---:|
| SF0 | Empty | — | — | — | 0 | — |
| SF1 | Seven games to USB, one session | 4,087,310 | 0 | 6,787,204 | 0 | 0 |
| SF2 | CD to console | 0 | 1,308,451 | 1,308,471 | 0 | 0 |
| SF3 | Witcher to console | 0 | 1,114,641 | 29 | 547 | 0 |
| SF4 | BotDW to console | 0 | 713,172 | 59 | 897 | 0 |
| SF5 | Stellar to console | 0 | 499,225 | 499,239 | 897 | 0 |
| SF6 | LBP to console | 0 | 226,477 | 226,503 | 897 | 0 |
| SF7 | Astro to console | 0 | 177,612 | 20 | 897 | 0 |
| SF8 | Magicka to console | 0 | 47,727 | 7 | 921 | 0 |
| SF9 | LBP to USB | 226,479 | 0 | 226,573 | 921 | 0 |
| SF10 | Astro to USB | 177,609 | 0 | 355,151 | 917 | 4 |
| SF11 | Stellar to USB | 499,226 | 0 | 988,898 | 914 | 3 |
| SF12 | BotDW to USB | 713,171 | 0 | 1,426,306 | 914 | 0 |
| SF13 | Witcher to USB | 1,114,639 | 0 | 1,114,869 | 914 | 0 |
| SF14 | CD to USB | 1,308,453 | 0 | 2,615,110 | 794 | 120 |
| SF15 | Delete all, reverse order | 0 | 4,039,576 | 33 | 2,710 | 0 |
| SF16 | Restore SF1 | — | — | reset | 0 | — |
| SF17 | All games to console, one session | 0 | 4,087,302 | 4,087,400 | 0 | 0 |
| SF18 | Four-game round trip, one session | 2 | 2 | 5,832,781 | 595 | 0 |
| SF19 | Magicka round trip | 0 | 3 | 95,516 | 595 | 0 |
| SF20 | Reconnect only | 0 | 0 | 0 | 595 | 0 |

SF15 -> SF16 is NOT a native transition. SF16 restores SF1 and starts a separate branch of the experiment. The marker returns from 15,548,484 to 6,787,216. SF17 is measured from restored SF16.

SF15 excludes 5,548,224 fully free blocks = 338.75 GiB, while the console reports approximately 459.1 GB free (459.2 GB at format). SF14 consumes at least some space in 120 previously excluded regions spanning 15 GiB. This is **not** a measurement of 15 GiB of allocated bytes: occupation of any block changes region state. Across SF9–SF14, 127 regions transition to occupied and none are observed reappearing as advertised fully free at checkpoint boundaries.

SF10/11 reuse shows the fallback is not necessarily gated by global exhaustion. Per-CG exhaustion, allocation class, locality, contiguous run size or an internal search policy may explain the choice. Do not claim a precise threshold. The operator observed slow transfers during SF13–SF18 (~90 MB/s outward, ~140 MB/s returning in SF18 intervals); SSD cache exhaustion/garbage collection and filesystem work are confounded. Internal PS5 allocation behavior is unmeasured.

### 4.5 Earlier experiment constraints (historical)

- S5 -> S6: release of LBP app and patch, about 226,473 fully allocated blocks; marker +15; 111 region exclusions. Subsequent ordinary attach/eject S8 -> S9 did not repair them.
- SA1 -> SA2: Astro deletion, marker +15 despite ~177,610 full blocks released; SA4 -> SA5 later eager release of essentially the same size. Therefore the behavior is not confined to PS4.
- SB1 -> SB2 and SB7 -> SB8: historical Stellar release marker +36; SB3 -> SB4 marker +499,232 for a similar full-block release.
- SC1 -> SC2, SC5 -> SC6 and SC7 -> SC8: historical LBP lazy release; after the last cycle exclusions reportedly accumulated to 222 regions. LBP SF6 was eager.
- SE-baseline -> SE0: historical 4 TB combined move-out released ~676,834 blocks with marker +676,852.
- Historical fitted models and exact scores are not certified here. Evaluate changed fields and residuals, not just whole-record agreement dominated by unchanged CGs. SD remains independent held-out validation.

## 5. Application bookkeeping layout

Filesystem ownership and application registration are distinct layers. The console may reconcile the external filesystem with its own database at attachment. An empty directory or stale task is not automatically an orphaned filesystem extent.

    /
    |-- media_event_listener/
    |   `-- stamps
    |-- user/
    |   |-- app/CUSAxxxxx/                 PS4 base packages + metadata
    |   |-- patch/CUSAxxxxx/               PS4 patches + metadata
    |   |-- bgft/task/100000xx/
    |   |   |-- d0.pdb
    |   |   `-- d1.pdb
    |   `-- playgo/app/<content-id>/00/
    |       |-- d0.pdb
    |       |-- d1.pdb
    |       `-- f0.pdb (sometimes empty)
    |-- system_data/
    |   |-- playgo/CUSAxxxxx/
    |   |   |-- pfs.pbm
    |   |   `-- pfs.pbm.backup
    |   `-- temp/move/                    transfer scratch namespace
    `-- ps5/
        |-- user/app/PPSAxxxxx/           PS5 split packages and metadata
        |   |-- app.json / app.json.org
        |   |-- app.xml / app.crc
        |   |-- app.pbm / app.pbm.backup
        |   |-- d0.pdb / d1.pdb / f0.pdb
        |   `-- app_*.pkg                opaque payload
        |-- user/addcont/PPSAxxxxx/        DLC namespace (historical)
        `-- system_data/priv/appmeta/PPSAxxxxx/disc_info.dat

The tree combines observed and historical paths; not every title has every file. The disc_info.dat file is not a sufficient provenance discriminator. Base source in a BGFT record is stronger evidence; a disc base may coexist with a downloaded patch.

## 6. PDB container format (verified SF-v4)

All 20 nonempty SF1 PDBs parse to their exact end using this layout. The 6 BGFT d0/d1 records have header 0; the 14 PlayGo/PS5 application d0/d1 records have header 1. Five f0.pdb files in this capture are empty and should not be parsed as malformed nonempty containers.

    version 0:
    +-------------+-------------------------------------+
    | u32 version | repeated field records               |
    +-------------+-------------------------------------+

    version 1:
    +-------------+-------------------------------------+---------------+
    | u32 version | repeated field records               | u32 CRC32C    |
    +-------------+-------------------------------------+---------------+

    one record (no alignment padding observed):
    +--------------+------------+------------+------------------+
    | u32 field ID | u32 len A  | u32 len B  | len B raw bytes  |
    +--------------+------------+------------+------------------+
    offset 0       4            8            12

All integers are little-endian. No record-count field was needed. Zero-length records are valid. All observed len A and len B agree; their distinct meanings and behavior for unequal lengths are unknown. Reject or preserve unsupported encodings rather than guessing their lengths. Fields need not be sorted or unique; preserve order, duplicates, unknown IDs, raw payloads, zero-length fields and trailing NUL bytes. A string may contain a NUL terminator; the recorded length counts bytes, not Unicode characters.

Version 1 has a reflected CRC32C (Castagnoli, polynomial 0x82f63b78, initial and final XOR 0xffffffff) stored little-endian. It covers every byte preceding the last four, including the version word. All 14 checksums match. Version 0 consumes the file without a checksum trailer in these samples. An empty file is a separate observed state.

### 6.1 Minimal read-only reference decoder

This parser intentionally supports only the observed equal-length variants.

```python
import struct

def crc32c(data):
    crc = 0xffffffff
    for byte in data:
        crc ^= byte
        for _ in range(8):
            crc = (crc >> 1) ^ (0x82f63b78 if crc & 1 else 0)
    return crc ^ 0xffffffff

def parse_pdb(data):
    if not data:
        return None, []
    if len(data) < 4:
        raise ValueError("truncated version")
    version, = struct.unpack_from("<I", data)
    if version not in (0, 1):
        raise ValueError("unknown version")
    end = len(data)
    if version == 1:
        if end < 8:
            raise ValueError("truncated CRC")
        end -= 4
        expected, = struct.unpack_from("<I", data, end)
        if crc32c(data[:end]) != expected:
            raise ValueError("CRC32C mismatch")
    pos, fields = 4, []
    while pos < end:
        if end - pos < 12:
            raise ValueError("truncated record")
        field, a, b = struct.unpack_from("<III", data, pos)
        pos += 12
        if a != b or b > end - pos:
            raise ValueError("unsupported or truncated record")
        fields.append((field, a, b, data[pos:pos+b]))
        pos += b
    return version, fields
```

CRC32C test vector: crc32c(b"123456789") == 0xe3069283. This is an integrity check, not an authentication or signing algorithm.

### 6.2 Observed field meanings

| Field ID | Type / length observed | Interpretation |
|---|---|---|
| 0x69 | text | Display title |
| 0x74 | 36 bytes | Content ID (including termination) |
| 0x7c | 9 bytes | Title ID (including termination) |
| 0x7a | 8 bytes, LE u64 | Application size plus patch size in the observed d0 records; candidate total-size semantics |
| 0x84 | 5 bytes | Application version text |
| 0x1388 | variable text | Base package source, disc path or download URL; can be empty |
| 0x1390 | bytes | Base application JSON, can be empty |
| 0x13b0 | bytes | Patch JSON |
| 0xf431a | 33 bytes | BGFT task directory path in observed PlayGo records |

The IDs above were verified by inspecting fields and matching metadata; do not extrapolate to every PDB context. Five nonempty embedded JSON values (three base, two patch) are byte-for-byte equal to the associated standalone JSON. Preserve formatting, not just parsed JSON semantics. Source URLs may be private or time-sensitive; they are intentionally not reproduced.

### 6.3 Task identities and the cross-title reference

| Task | Title | d0.pdb bytes | d1.pdb bytes | Observed base source |
|---|---|---:|---:|---|
| 10000001 | CUSA02421 (Magicka 2) | 2,165 | 369 | Download URL |
| 10000002 | CUSA00473 (LittleBigPlanet 3) | 1,898 | 369 | /mnt/disc/ |
| 10000003 | CUSA00527 (The Witcher 3) | 4,612 | 369 | /mnt/disc/ |

SF1 PlayGo field 0xf431a references (dash = field absent):

| Title | d0.pdb | d1.pdb |
|---|---|---|
| Magicka | — | 10000001 |
| LBP | **10000001** | 10000002 |
| Witcher | 10000003 | — |

    Magicka PlayGo d1 ---------------> BGFT task 10000001 (Magicka)
    LBP PlayGo d0 ------------------^
    LBP PlayGo d1 --------------------> BGFT task 10000002 (LBP)
    Witcher PlayGo d0 ----------------> BGFT task 10000003 (Witcher)

The cross-title reference is real, not a conclusion from filenames. It could reflect task reuse, installation history or stale bookkeeping. Whether it is erroneous or causes duplicate detection remains unknown. No tool should automatically delete or rewrite it.

## 7. Other verified consistency relationships

SF1 v4 reconstructed 82 selected files, totaling 12,648,999 logical bytes, and inventoried 17 excluded package files.

| Relationship | SF1 result |
|---|---|
| Nonempty PDB structural parse | 20/20 |
| Version-1 CRC32C | 14/14 |
| SHA-256(app.crc) equals app.json playgoChunkCrcHashValue, case-insensitive hex | 4/4 |
| PBM file equals corresponding .backup byte-for-byte | 12/12 |
| BGFT embedded nonempty base/patch JSON equals standalone JSON | 5/5 |

Note the hash direction: the SHA-256 of app.crc is stored as hexadecimal in app.json, NOT a hash of JSON stored in app.crc. The PBM structure and app.crc entry count are decoded further in section 7.4; package digest calculation, CRC algorithm, PDB field schema beyond the identified IDs and transaction update ordering remain unresolved. Matching checksums does not establish package authenticity, launchability or licensing.

### 7.1 Reserved prefix: mixed encryption domains and plaintext capacity accounting (Z1)

**Supersedes the earlier opaque-field/digest hypothesis at 0x6020.** The volume-decrypted view is not authoritative for every sector in the prefix: the derived-volume AES-XTS mapping transforms plaintext sectors and master-key ciphertext into misleading high-entropy bytes. This explained the apparent digest-like output, the historical equality/inequality observations and the failed hash comparisons. Do not write those transformed bytes back through UFS, expose them as replayable inode xattrs, or infer a cryptographic digest from their entropy.

The operator classified all 128 sectors of the first 64 KiB of the native Z1 Witcher image, a 500 GB PS5-formatted extended storage volume. Offsets in this subsection are absolute raw disk byte offsets; the mapped view uses the same numerical offsets. The sector size is 512 bytes.

| Offset(s) | Length / count | Raw storage representation | Contents |
|---|---:|---|---|
| 0x0000 | 512 B | Master-key AES-XTS, tweak 0 | Primary encryption header, magic ExtHDD::MetaData |
| 0x5000 | 512 B | Derived-volume AES-XTS, absolute sector 40 | Primary PS4 External Storage Metadata header |
| 0x6000 | 512 B | **Plaintext** | PS4 External Storage Metadata R capacity record |
| 0x8000 | 512 B | Master-key AES-XTS, **tweak 0** | Exact raw ciphertext duplicate of 0x0000 |
| 0xd000 | 512 B | Derived-volume AES-XTS, absolute sector 104 | Duplicate of the decoded 0x5000 header |
| All other sectors in [0x0000, 0x10000) | 123 sectors / 62,976 B | Derived-volume AES-XTS, absolute sector index | All 512 decrypted bytes zero; includes 0xe000 |
| 0x10000 | Outside prefix | Derived-volume AES-XTS | Primary UFS2 superblock |

The five non-padding sectors total 2,560 B. Together with 62,976 B of encrypted zero padding this accounts for the entire 65,536 B prefix in Z1. There is no secondary capacity record at 0xe000 in this sample. This is a complete **sector classification**, not a full semantic decoding of every header field or a claim that all firmware versions/geometries use the same prefix.

#### 7.1.1 Redundant headers

The raw 0x8000 sector equals the raw 0x0000 sector byte for byte (operator verified using cmp with two file operands and different skip offsets). Decryption with the master key and tweak 0 yields exactly the same 512-byte plaintext header at both offsets, including 415 zero bytes. Master-key tweaks 1, 8 and 64 did not match. This is a copied ciphertext header, not an independently encrypted sector at its physical offset. Do not publish decrypted encryption headers or keys as evidence.

The headers at 0x5000 and 0xd000 are identical after normal derived-volume decryption using their respective absolute sector indices. Each has 482 zero bytes and exactly these nonzero fields:

| Relative offset | Encoding | Observed content |
|---|---|---|
| 0x00–0x1c | ASCII, 29 bytes | PS4 External Storage Metadata |
| 0x1d–0x1f | Bytes | Zero |
| 0x20–0x23 | Bytes / candidate BE u32 | 00 00 00 07 (observed invariant; big-endian 7, possible format revision) |
| 0x24–0x1ff | Bytes | Zero |

Preserve these headers unchanged. The observed byte pattern is an invariant of the sampled format; interpreting it as a format revision remains a candidate, not a supported modification.

#### 7.1.2 Plaintext capacity record

The raw 0x6000 sector has 468 zero bytes. Its meaningful structure occupies the first 64 bytes; the remaining 448 bytes are zero in Z1.

| Absolute offset | Relative offset | Encoding | Z1 value / meaning |
|---|---|---|---|
| 0x6000 | 0x00 | ASCII + NUL, 32 B | PS4 External Storage Metadata R |
| 0x6020 | 0x20 | LE u32 | 0; observed format invariant, semantics unknown |
| 0x6024 | 0x24 | LE u32 | 3; observed format invariant, semantics unknown |
| 0x6028 | 0x28 | LE u64 | 386,129,502,208 B available to ordinary allocations |
| 0x6030 | 0x30 | LE u64 | 499,107,381,248 B total filesystem data capacity |
| 0x6038 | 0x38 | LE u64 | 426,058,088,448 B total free capacity including reserve |
| 0x6040–0x61ff | 0x40–0x1ff | Bytes | Zero padding in all 95 recovered named states |

Raw bytes from the operator's native Z1 dump:

    00006020  00 00 00 00 03 00 00 00 00 a0 1c e7 59 00 00 00
    00006030  00 40 1e 35 74 00 00 00 00 80 0a 33 63 00 00 00

The three u64 values exactly match the reported Z1 UFS2 superblock accounting. In fragment units, use integer arithmetic:

    free_fragments      = fs_cstotal.cs_nbfree * fs_frag + fs_cstotal.cs_nffree
    reserved_fragments  = floor(fs_dsize * fs_minfree / 100)
    available_fragments = max(0, free_fragments - reserved_fragments)
    available_bytes     = available_fragments * fs_fsize
    total_bytes         = fs_dsize * fs_fsize
    free_bytes          = free_fragments * fs_fsize

Z1 worked example: fs_frag = 8, fs_fsize = 8192, fs_minfree = 8, fs_dsize = 60,926,194 fragments, nbfree = 6,501,126 blocks, nffree = 36 fragments. Thus free_fragments = 52,009,044, reserved_fragments = 4,874,095 and available_fragments = 47,134,949. All three resulting byte counts match the raw record exactly. The 386.130 decimal GB available value also rounds to the operator's 386.1 GB console observation. The zero clamp is the implementation's conservative nonnegative convention; behavior when below the reserve has not been independently observed.

The Z3 restored filesystem's reported nbfree = 6,501,131 and nffree = 0 yield 52,009,048 free fragments, four more than Z1 (32 KiB). This illustrates why the destination record should be derived from its own accounting rather than copied verbatim from the source title archive. Historical comparisons of transformed 0x6020 bytes (including SF1/SF16, SF15/SF17, SF8/SF18 and SF19/SF20) remain valid as equality comparisons within the same encryption identity, but do not establish the raw numeric contents of those states. Older captures with only the decoded prefix need raw-sector evidence or local key-assisted reconstruction before claiming exact plaintext values.

#### 7.1.3 Historical invariants and native reconciliation

The operator ran the historical capacity-record probe against four original encrypted images (S0, SF0, S105 and Z1), recovering the raw plaintext capacity records from the archived decoded-sector evidence. The probe reported no unmatched encryption groups. Counts below refer to named states reported by the probe, not duplicate retrospective capture instances.

| Encryption group (representative) | Geometry | Named states | Capacity words +0x20/+0x24 |
|---|---|---:|---|
| S0 | 74 CGs | 10 | 0 / 3 in every state |
| SF0 | 144 CGs | 40 | 0 / 3 in every state |
| S105 | 144 CGs | 39 | 0 / 3 in every state |
| Z1 | 144 CGs | 6 | 0 / 3 in every state |
| Total | Two geometries | 95 | No exceptions |

In all recovered records the 448-byte tail is entirely zero. The reported historical decoded metadata-header comparisons likewise found the byte pattern 00 00 00 07 and matching primary/secondary decoded headers throughout the sampled states. Treat 7 (BE representation), 0 and 3 (LE representation), and the observed padding as **format invariants for this sampled layout**, not universal invariants of every PlayStation firmware or format. Their precise semantic names remain unknown; preserve them rather than regenerating or modifying them. Other layouts require independent recognition and validation. The historical plaintext probe was not repeated on the 4 TB geometry.

The recovered raw capacity counts also establish a stale-record transition in the Z experiment:

| State | Recorded available bytes | Recorded total bytes | Recorded free bytes |
|---|---:|---:|---:|
| Z0, Z2, Z3 | 459178655744 | 499107381248 | 499107241984 |
| Z1 | 386129502208 | 499107381248 | 426058088448 |
| Z5, Z6 | 386129534976 | 499107381248 | 426058121216 |

Z3 contains the restored payload but retains the empty baseline's record: its recorded free capacity exceeds its superblock-derived free capacity by 73,049,120,768 bytes. By Z5 (native attachment/ejection) the record has been corrected to the observed restored-filesystem accounting. The console can therefore reconcile this discrepancy, at least in this experiment; the stale record is not established as the sole cause of the persistent PS4 restore failure. The reserve in recovered records is constant per geometry: 20,490,190,848 B for the 74-CG group and 39,928,586,240 B for the 144-CG groups, consistent with the observed 8% minimum-free policy and fragment rounding.

#### 7.1.4 Writer ownership and durability

The plaintext record belongs to the raw backing-device management layer, not the UFS driver. The experimental implementation is in ps-extended-storage (feature/title-backup-restore, commit b230ffe29bf763712dc85afa5cc3c104145eb001): after clean FUSE shutdown, read the final decoded superblock while the mapping is still available; prepare a validated capacity update and retain it in the managed recovery record; close the mapping and detach any loop device; update the raw 512-byte sector at 0x6000, preserving all bytes except the three u64 values at 0x6028–0x603f; fsync and verify readback. Do not write through dm-crypt. Preserve both unknown u32 words, the signature, and padding. Unrecognized formats must not be normalized speculatively. The earlier decrypted-sector synthetic xattr/replay approach has been withdrawn.

This is an implemented experimental path with committed regression coverage, **not yet runtime-validated on the console** at this checkpoint. It is not established that stale capacity metadata is necessary or sufficient to explain unplayable PS4 restores. Further testing should compare the raw record and destination superblock at the clean-unmount boundary, before the first console attachment.

Future evidence acquisition should capture both the raw and volume-decrypted 64 KiB prefix (or a sector classification and explicitly selected non-sensitive records), clearly label encryption domains and hash the respective bytes separately. Store any encryption-header evidence privately; no keys or decrypted master-key headers in published reports. The Z1 proof is complete for sector classification; repeat on other formats/geometries before broadening the writer's recognized layout. The three numeric words (header 7, record 0 and 3) are observed format invariants; their semantic labels are deliberately unspecified.

#### 7.1.5 Decoded master-key header and format-lineage identity (2026-12-06)

The operator locally decrypted the raw primary headers of Z0 and S100 with the master key and XTS tweak 0, redacted the seed, and verified that their secondary raw headers at 0x8000 are exact ciphertext duplicates. Both decoded headers have the following layout:

| Relative offset | Length | Meaning / confidence |
|---|---:|---|
| 0x000–0x00f | 16 B | ASCII ExtHDD::MetaData |
| 0x010–0x013 | 4 B | LE version 1 |
| 0x014–0x01f | 12 B | Zero in both samples |
| 0x020–0x03f | 32 B | Volume-key derivation seed; do not publish |
| 0x040–0x04f | 16 B | Unknown, differs between Z0 and S100 |
| 0x050–0x1df | 400 B | Zero in both samples |
| 0x1e0–0x1ff | 32 B | SHA-256 of plaintext bytes [0, 0x1e0), verified by operator on both images |

The tail digest is unkeyed SHA-256, not an HMAC. It detects changes to the header body, but is not evidence of keyed authentication. The 16-byte field at 0x40 is a candidate independent volume identifier or derived verification value; no semantic name or writer behavior is established. The operator tested SHA-256, MD5 and selected HMAC-SHA256 derivations using the seed, header prefix/body/zero-tail and volume key as messages, and master, swapped master and volume key as HMAC keys. The only reported matches were the SHA-256 header-body digest for 0x1e0 in both images. This is a limited candidate search, not proof that 0x40 is random or independent of the seed. Do not publish keys, seeds, or complete decoded headers.

The mapped region [0x12000, 0x20000) (56 KiB after the primary superblock) previously appeared high entropy and stable within each encryption lineage. The operator read the corresponding **raw** 112 sectors from both Z0 and S100 and obtained SHA-256 4f81904a9b06c58572a0e5769b3b4ffb99e7bd4be88ee8c2b64a804f483d9dc6, identical to 57,344 zero bytes. Thus this region is raw zero padding in both samples, not an independent opaque volume identifier. Its transformed bytes are an artifact of reading raw zeros through different volume keys. Do not synthesize or replay them.

Next: compare header fingerprints across same-format lifecycle snapshots, and independently formatted snapshots of the same physical device (record device provenance; a label alone is insufficient). Determine whether 0x40 remains stable within a lineage and changes on reformat; search for literal copies in decoded volume metadata. A stable header field does not establish its participation in console registration. Use the read-only probe in scripts/probe-ps5-volume-header.py, with ps-extended-storage on PYTHONPATH. Reports intentionally contain fingerprints rather than the field bytes or key material. The initial prefix scan is bounded, not a whole-volume search.

### 7.2 Media event stamps: session-relative tick counter

The root-reachable /media_event_listener/stamps file has the following observed 12-byte layout:

| Relative offset | Encoding | Interpretation |
|---|---|---|
| 0x00 | LE u32 | 0xcafe0001 (bytes 01 00 fe ca); observed format invariant |
| 0x04 | LE u64 | Session-relative tick counter, approximately 1.5963 billion ticks per second |

A 2026-12-06 sweep reopened the S0–S9, SC, SF, SF-v4, SG-v4, S105–S114, P, SP, X and Z archives (88 capture instances). The early S0–S9 summaries contain inode metadata but not the stamp payload. The remaining 78 instances (76 named states, 65 distinct stamp values) contained 12-byte payloads reconstructed from their archived chunks and verified against the recorded SHA-256 hashes. Every payload has the same four-byte signature. SB and the 4 TB baseline were not included in this sweep. All identical stamp payloads have identical recorded stamp-inode modification times, even when observed in different captures.

Interpret the trailing eight bytes as a single little-endian unsigned integer. Linear fits against the stamp inode's integer-second mtime give:

| Candidate uninterrupted counter session | Number of observations | Fitted ticks/sec (GHz) | Range of (mtime - ticks / 1.5963e9), seconds |
|---|---:|---:|---:|
| SF1–SF20 and SG1–SG17, excluding restored SF16 and including S105's retained baseline stamp | 37 | 1.596290696 | 0.9514 |
| S106–S109 | 4 | 1.596356264 | 0.7449 |
| S111–S114 | 4 | 1.595799492 | 0.5897 |
| SC1, SC2, SC4 | 3 | 1.596533863 | 0.6318 |
| SC5–SC8 | 4 | 1.597291039 | 0.6455 |
| Z0, Z1, Z5, Z6 | 4 | 1.596290395 | 0.8376 |
| X3, X4, X6, X7 | 4 | 1.596539558 | 0.8319 |

The widest session spans 24,913 seconds between SF1 and SG17. With integer-second timestamp quantization, its pairwise compatible frequency interval is approximately 1.596284–1.596310 GHz. A fixed 1.5963 GHz rate fits each listed session with less than one second of intercept spread. This establishes a strong elapsed-time interpretation, not the exact hardware clock source. A nominal 1.6 GHz counter is plausible, but the data cannot distinguish a hardware TSC from a derived software clock at the same frequency.

Counter resets are visible in native transitions; approximate elapsed seconds below are ticks divided by 1.5963e9, not measured console uptime:

| Transition | Stamp mtime advance | Counter before (s) | Counter after (s) |
|---|---:|---:|---:|
| SC4 -> SC5 | 100 s | 2021.435 | 71.127 |
| S109 -> S111 | 2928 s | 21047.700 | 2827.644 |
| X2 -> X3 | 50 s | 1337.520 | 14.366 |

The counter origin therefore resets or changes across sessions. The actual reset trigger and precise relationship to console boot are not proven by offline captures alone.

Z0/Z2/Z3 retain the same stamp and inode mtime, despite Z3's Linux payload restoration. S105/P101/SP101/X1/X5 also retain one identical baseline stamp and mtime. Native Z5 and Z6 advance the counter; the original SF19/SF20 observations likewise show changes with an unchanged allocation table. These establish that the stamp is not a payload-capacity checksum or a counter incremented once per inode-3 mutation.

Writer policy: preserve the existing destination stamp and let the console update it. Do not synthesize it using wall time, the host's timestamp counter, or the fitted frequency. Its validation and lifecycle semantics remain unknown, and the observed native rewrite is not evidence that every attachment will repair it. No writer change follows from this decoding alone.

### 7.3 Inode lifecycle (historical)

Initialized inode-table blocks are distinct from uninitialized regions, which may contain unrelated bytes. Native deleted records can retain timestamps/generation/revision while clearing allocation-relevant fields; reuse changes generation. Do not infer that retained fields imply a live inode. Preserve the distinction between inode number and generation in cross-state ownership analysis.

### 7.4 PBM and app.crc layout (2026-12-06)

Reconstructed logical metadata files from the SF-v4, SG-v4, S105–S114, P, SP, X and Z deduplicated archives. Each contributing chunk's reconstructed record length and SHA-256 were checked against the summary. The selected files were fully covered by captured logical blocks. The older SC and SF archives did not supply usable path-bearing metadata payloads for this sweep; SB and the 4 TB baseline were excluded. The seven usable archive sets contain 31 named states with selected payloads, 173 primary PBM instances (120 pdbm, 53 ppbm), corresponding backups and 32 app.crc instances. These are repeated observations of 20 unique primary PBM/CRC paths (11 pdbm, 3 ppbm, 6 CRC); each path has exactly one observed content hash. Do not treat repeated states as independent title formats.

All 173 PBM instances have a 256-byte header and a 32-byte SHA-256 footer equal to SHA-256 of all preceding file bytes. All 173 have byte-identical .backup files. These are integrity/consistency checks only; the checksum does not establish authenticity or entitlement. The payloads in the captures are complete-install states, not active downloads.

#### 7.4.1 Package bitmap (pdbm)

| Relative offset | Encoding | Observed interpretation |
|---|---|---|
| 0x00 | ASCII, 4 B | pdbm |
| 0x04 | ASCII, 10 B | Title ID, NUL terminated |
| 0x0e | ASCII, 6 B | Version string, NUL terminated or zero |
| 0x14 | LE u32 | 0x990, observed constant |
| 0x18–0x21 | Bytes | Header flags/type; preserve |
| 0x22 | LE u32 (at least) | Number N of logical 64 KiB package blocks |
| 0x26–0x5f | Bytes | Zero in sampled pdbm headers |
| 0x60 | 32 B | Package digest, identical to JSON packageDigest decoded from hex |
| 0x80–0x9f | Bytes | Zero |
| 0xa0 | LE u32 | 1 |
| 0xa4 | LE u32 | 0 |
| 0xa8 | LE u32 | 0x100, bitmap start |
| 0xac | LE u32 | L = ceil(N / 8), bitmap length |
| 0xb0–0xff | Bytes | Zero |
| 0x100 | L bytes | MSB-first bitmap; all N valid bits set in sampled completed packages |
| 0x100 + L | 32 B | SHA-256 of preceding header and bitmap |

The count is ceil(JSON originalFileSize / 65536). The file length is 288 + ceil(N / 8). All four relationships (count, length, digest equality and full valid-bit mask with unused low bits clear) hold for all 120 observations. The observed count fits a u32, but the format's maximum count and actual field width beyond sampled values have not been established. Version is absent for the Magicka base sample. The type bytes at +0x1e vary among 0x00, 0x11 and 0x31; preserve rather than assign speculative provenance semantics.

#### 7.4.2 PlayGo bitmap (ppbm)

The three PS4 pfs.pbm files share magic ppbm, title/version fields at the same offsets as pdbm, LE word 0x1000 at +0x14, and invariant sampled bytes 00 00 01 00 01 01 02 00 00 00 at +0x18–0x21. Eight little-endian counts are visible at +0x22, +0x2a, +0x32, +0x3a, +0x42, +0x4a, +0x52 and +0x5a. Read their low 32 bits for these samples; intervening bytes are zero. Full field widths and exact meanings of the second and fourth counts per package are not established. Two 32-byte package digests at +0x60 and +0x80 match the associated base and patch pdbm headers (zero patch digest if absent). All 53 observations satisfy these digest/count relationships and the third count equals the first minus the second for each package.

| Title | Base counts (four) | Patch counts (four) | File bytes |
|---|---|---|---:|
| CUSA02421 | 47719, 208, 47511, 47485 | 0, 0, 0, 0 | 12176 |
| CUSA00473 | 186113, 200, 185913, 185998 | 40330, 96, 40234, 40391 | 56896 |
| CUSA00527 | 472657, 352, 472305, 500595 | 641829, 264, 641565, 642308 | 282416 |

Four 16-byte descriptors at +0xc0, +0xd0, +0xe0 and +0xf0 each consist of four LE u32 values: present (1 or 0), reserved zero, absolute file byte offset, bitmap byte length. Their bit counts correspond to the third and fourth base counts and the third and fourth patch counts respectively. All 212 descriptors match the expected presence flag, reserved zero, 16-byte alignment for present maps, ceil(bit count / 8) length and completed MSB-first bitmap (unused low bits clear). Absent descriptors are all zero. The final file footer is SHA-256 of every preceding byte including alignment padding. The first bitmap starts at +0x100. The four bitmap roles and meaning of the omitted-block count and alternate bit count remain candidates, not a specification of PFS mapping. In particular the alternate bit count can be larger or smaller than the package count; do not equate it with the number of package blocks.

#### 7.4.3 app.crc

All 32 instances across six PS5 titles satisfy:

    len(app.crc) = 4 * ceil(app.json.originalFileSize / 65536)
    SHA256(app.crc) = hex_decode(app.json.playgoChunkCrcHashValue)

The observed layout is consistent with a flat array of four-byte entries, one per logical package block, with no extra header/footer. A block CRC interpretation is plausible; neither polynomial, initialization, byte order nor exact covered input bytes are established. Repeated 4-byte values near the end of several titles are compatible with repeated padding blocks but are not proof of their contents. Package payloads were intentionally excluded from these metadata captures, so no direct package-block checksum validation is possible here.

#### 7.4.4 Native placement comparison (2026-12-06)

The operator ran the read-only mounted-image probe in ps-extended-storage (feature/title-backup-restore, 7c3f7ec) and subsequently compared PBMs by path independently of package sample fingerprints. The reported results are:

| Package | Native capture pair | Inode numbers | First data byte offsets | Geometry |
|---|---|---|---|---|
| CUSA00473 base | S5 / SC1 | 905221 / 2902020 | 118782689280 / 380507258880 | 74 / 144 CGs |
| CUSA00473 patch | S5 / SC1 | 1011714 / 3008514 | 132741332992 / 394465902592 | 74 / 144 CGs |
| CUSA02421 base | S1 / SG1 | 905220 / 931844 | 118782689280 / 122272350208 | 74 / 144 CGs |

Correction: Magicka's inode in S1 is 905220; LBP's base inode in S5 is 905221. The repeated first data address is not a shared package identity.

For LBP, app.pbm, patch.pbm and pfs.pbm are each byte-identical across the pair. For Magicka, app.pbm and pfs.pbm are each byte-identical across the pair. The operator's comparison also confirms identical header hashes, bitmap body hashes and the first embedded package digest for all five files. Whole-file equality additionally covers the second digest where present. No differing header bytes were reported.

The corresponding package sizes match between states, but their three-sample fingerprints differ. Consequently the automatic same-payload comparison excluded these pairs; this is a same-title, same-size, same-PBM comparison, not proof of identical package bytes. The different first data addresses nevertheless establish different physical placement, and the different inode numbers establish different inode identity. The five matching PBMs strongly disfavor dependencies on absolute UFS block addresses, inode numbers or disk geometry in these observed native states. Logical package/PFS addressing remains the leading interpretation. This does not rule out dependencies on other metadata external to PBM, or prove every PBM format behaves identically. Full package identity and the reason for differing sample hashes remain unresolved. No package modification is proposed.

#### 7.4.5 Restore implications

The reconstructed Witcher base, patch and PFS PBM payloads are byte-identical at Z1, Z3, Z5 and Z6, spanning native installation, Linux restore and failed native reconciliation. Each passes footer and backup checks. Combined with the independent native placement comparisons above, the PBM contents are unlikely to require rewriting merely because package blocks or inode numbers change. No PBM or app.crc writer changes follow from this result. Preserve original metadata byte for byte; checksum validity is not native compatibility. Investigate PDB field/lifecycle differences, filesystem placement/identity and internal console reconciliation separately.

### 7.5 Native directory fragment padding and PS4 allocation locality (2026-12-06)

The Z1 native Witcher installation and Z3 Linux restoration differ in bytes beyond the logical directory EOF, and in the placement of package data and indirect blocks.

#### 7.5.1 Empty directory records beyond EOF

Rechecked the deduplicated Z-series directory payloads against their recorded SHA-256 and length. All sampled directory records occupy an 8192-byte fragment with a logical size of 512 bytes. Native non-root directories initialize each of the remaining fifteen 512-byte slots as an empty directory record:

| Offset within unused slot | Length | Value |
|---|---:|---|
| 0 | 4 | inode number = 0 |
| 4 | 2 | record length = 512 (little endian, 00 02) |
| 6 | 1 | type = 0 |
| 7 | 1 | name length = 0 |
| 8 | 504 | all zero |

The complete slot starts with hex 00 00 00 00 00 02 00 00 and has 504 trailing zero bytes. The logical inode size remains 512 bytes; these slots are allocated slack, not additional live entries.

| State | Native-pattern slack | All-zero slack | Other (root inode 2) |
|---|---:|---:|---:|
| Z0 | 7 | 0 | 1 |
| Z1 | 25 | 0 | 1 |
| Z2 | 7 | 0 | 1 |
| Z3 | 7 | 14 | 1 |
| Z5 | 7 | 14 | 1 |
| Z6 | 7 | 14 | 1 |

The root fragment is an exception, not a target for normalization. The fourteen Linux-created directories retained zero slack through native attachment and failed move. The driver now initializes unused slots on directory creation/growth and retained slack on shrink for Profile::Ps5 only. It does not extend logical EOF or rewrite existing native slack on ordinary in-place edits. No regular file or ordinary UFS2 padding policy is changed. See rufs/src/ufs/dir.rs, inode.rs and ialloc.rs, through commit b42806204add79374abde9aad06ca223deaf3054.

#### 7.5.2 PS4 inode-home allocation

Rechecked captured inode fields (ipg = 26624, fpg = 425984 fragments). Inode numbers are identical between Z1 and Z3, but placement differs:

| Package | Inode | Home CG | Z1 first data fragment | Z3 first data fragment | Z1 / Z3 indirect root CGs |
|---|---:|---:|---:|---:|---|
| Base | 1624068 | 61 | 26001408 (CG61) | 16384 (CG0) | 61 / 0 |
| Patch | 1863682 | 70 | 29933568 (CG70) | 3948544 (CG9) | 70 / 0 |

Both initial data offsets differ by 25985024 fragments (61 CGs). Native direct and indirect-root locality motivated a narrow allocator change: when the Sony allocator handles a PS4 package, its initial aligned payload search begins at the inode home CG; the first indirect-table search prefers region zero of the home CG. Subsequent payload placement follows the previous logical data block; existing indirect-root locality and ENOSPC fallback remain. PS5 allocation policy is unchanged. The complete native allocation algorithm and exact reproduction of every pointer remain unproven.

#### 7.5.3 Adopted writer invariants

For the current SonyUFS writer, retain all three compatibility policies as operational invariants:

- Initialize unused allocated directory slots as 512-byte empty records on creation, growth and shrink; preserve existing native directory contents and the root exception.
- Prefer the inode home CG for initial PS4 payload and indirect-table allocation, retaining the existing bitmap-validated continuation and fallback policies.
- Synchronize the plaintext capacity record with the final clean filesystem accounting on managed writable unmount.

These are adopted compatibility requirements for subsequent restore experiments, not a proof that Sony independently enforces each rule. Do not relax them or spend further experiments isolating their necessity unless new evidence contradicts the working configuration. The allocation preference is not a requirement that every data or indirect block reside in the home CG.

#### 7.5.4 Z7/Z8 experiment and current outcome

The operator discarded the physical test SSD, restored the Z0 image using sparse dd, mounted writable with the Sony allocator and restored the existing CUSA00527 backup with --preserve-inode-identity. Z7 combines the two driver fixes above with the newer psstorage plaintext capacity synchronization on clean unmount. No deliberate support-directory fix was added for this experiment. The operator reported correct capacity and initial title recognition when attaching Z7, safely ejected to capture Z8, then reported that the native move started at approximately 150 MB/s. This is a substantial functional improvement over the earlier failed moves. The operator subsequently confirmed a clean game launch after the native move (2026-12-06). This demonstrates a successful end-to-end file-level restore, native migration to internal storage, and launch for CUSA00527. Broader PS4 title compatibility and independent post-move structural validation remain outstanding. Z7/Z8 raw captures have not yet been inspected here. The experiment does not isolate which of the three changes is necessary; all three are adopted writer invariants for now. Preserve the working configuration and capture the successful lifecycle before further changes. Performance tuning and isolation experiments are deferred.

#### 7.5.5 Z7–Z9 captured validation and residual differences

The expanded Z-series archive supplied by the operator includes Z7 (restored), Z8 (recognized and safely ejected), and Z9 (successful move to internal storage). Reconstructed record payloads, including indirect-pointer evidence and the CG records and Sony table, were checked against captured SHA-256 hashes and lengths.

Z7 and Z8 each have 21 directories with native initialized slack, no all-zero directory slack and the original root exception. Z1 has 25 native-pattern directories plus root; the four missing support directories remain absent in Z7/Z8. Their absence therefore did not prevent this title from being moved and launched. Existing parent directory modrev/nlink differences and small metadata physical placement differences also persisted.

The Z1/Z7/Z8 direct data pointers for the two Witcher packages are identical, as are every leaf indirect data pointer, including all unused slots: 472657 base and 641829 patch data pointers, 1114486 total. All 137 level-1 indirect tables have identical contents; the two level-2 tables differ in their child table addresses. Their roots are now in the native inode home CGs, but individual indirect-table addresses differ. Thus exact indirect-table placement is unnecessary for this observed successful move. This does not prove exact data placement is required.

Z7 -> Z8 native reconciliation changes the PlayGo d0.pdb from 5133 to 5088 bytes, with exactly the same resulting SHA-256 as failed-state Z5. The paired d1.pdb remains 5133 bytes and byte-identical to Z7 (unlike Z5, in which both were shortened). Both file inodes change location/modrev; the media stamp also changes. The successful move therefore does not require the paired PDB payloads to be identical or the BGFT-reference removal to occur in both before migration. Preserve original PDBs and allow native reconciliation.

| State | nbfree | nffree | ndir | nifree | Sony marker | Candidate mask matches |
|---|---:|---:|---:|---:|---:|---|
| Z0 | 7615768 | 33 | 8 | 3833844 | 12 | 144/144, 144/144 |
| Z7 | 6501131 | 0 | 22 | 3833812 | 1114676 | 144/144, 144/144 |
| Z8 | 6501130 | 8 | 22 | 3833812 | 1114681 | 144/144, 144/144 |
| Z9 | 7615768 | 24 | 17 | 3833835 | 2229341 | 144/144, 144/144 |

All three new captures report zero structural verification findings, zero claimed-free fragments, zero unknown/unowned bytes and complete candidate ownership audit. The primary marker equals inode 3's low 32 bits throughout. Z9 has no remaining package payloads or indirect tables. The move leaves nine additional directories relative to Z0, consuming nine 8 KiB fragments (73728 bytes) and nine inodes, including empty title-specific base/patch directories. Full free-block count returns to baseline. The marker increases by 1114660 during Z8 -> Z9 rather than resetting; it is not a current allocation count. These are observed native outcomes, not requirements to synthesize deletion history.

The captures omit actual package payload bytes and do not establish whole-package byte equality or internal-console database state. The reserved decrypted prefix is not independent evidence of the raw plaintext capacity record. Correct reported capacity, successful migration and launch are operator observations. No new writer fix is indicated by the residual differences above. Next validation: additional PS4 titles on the same post-move Z9 volume, without reformatting.

#### 7.5.6 Z10–Z13 mixed-title restore without exact inode identity

Operator states: Z10 after restoring Astro Bot PPSA01325, LBP CUSA00473 and Magicka CUSA02421 onto Z9 without --preserve-inode-identity; Z11 after first attachment; Z12 after reconnect (LBP appears); Z13 after failed LBP move, CE-109573-5. The earlier X7 Witcher move also returned CE-109573-5 according to the operator's historical report; the Z6 numeric code was not recorded.

Inspected the new deduplicated archive and verified SHA-256 and length of reconstructed directory and changed application-metadata records. Z10/11/12/13 have 37/35/30/32 native-pattern directory fragments plus root, zero zero-padded fragments, no reported structural findings, complete candidate ownership audit, zero referenced-free fragments, zero unowned bytes, and 288/288 candidate allocation-mask matches. There is no observed regression in directory padding or basic accounting.

| Package | Native reference | Native inode / generation | Z10 inode / generation | Native home / first data / indirect-root CGs | Z10 home / first data / indirect-root CGs |
|---|---|---|---|---|---|
| LBP base | SC1 | 2902020 / 55815 | 28 / 31 | 109 / 109 / 109 | 0 / 0 / 0 |
| LBP patch | SC1 | 3008514 / 57861 | 30 / 33 | 113 / 113 / 113 | 0 / 4 / 0 |
| Magicka base | SG1 | 931844 / 17927 | 29 / 32 | 35 / 35 / 35 | 0 / 3 / 0 |

All three PS4 package inodes retain mode 0100770, flags 0x60000000, modrev 6, blksize 0, ckhash 1 and native dirent type 0x88. Native references are independent installations of the same titles, not necessarily the precise backup source. Without exact identity, all restored package inodes were allocated in CG0. Initial data for LBP patch and Magicka fell back to other CGs. This experiment therefore varies both inode identity and package locality, as well as title composition and backup provenance; it cannot establish whether exact inode number/generation is independently mandatory.

Z10 -> Z11 removes the two retained empty Witcher app/patch directories. Magicka d0.pdb shortens 2222 -> 2177 bytes; both LBP d0/d1 shorten 2381 -> 2336 bytes. Z11 -> Z12 removes Magicka's complete package and associated app, PFS, appmeta and PlayGo tree, plus LBP f0.pdb. nbfree rises by 47726; nffree rises by 15. Z12 -> Z13 recreates Magicka's two PlayGo PDBs and their parents, without recreating the package; LBP f0.pdb reappears. LBP d0 changes at equal length on reconnect, d1 at equal length on failed move. Astro and LBP payload inode identities and sizes persist. Astro launch was not reported. This is consistent with native reconciliation of stale or conflicting registration, but console-internal databases and whole-package contents remain uncaptured.

Next controlled test: recapture a native source backup with identity preservation, restore one PS4 title at a time to a compatible fresh baseline, and preserve all previously adopted writer invariants. Cross-volume original inode identity may not be compatible with target geometry; do not force incompatible identities. If that succeeds, later test native-style distributed inode allocation without requiring exact source identity, rather than assuming the observed failure proves exact identity alone is required.

#### 7.5.7 Z14–Z17 portable distributed package inode experiment

Z14 is a fresh Z0-based restore of Astro Bot followed by LBP and Magicka, without exact inode identity, using the new portable package creation policy (driver 8c9a01f, psstorage c99a06e). Operator reports only Astro recognized at first attachment (Z15), LBP recognized at second attachment (Z16), and attempted LBP move failed (Z17). No numerical error code was supplied for Z17.

The supplied Z14–Z17 archive was inspected directly. All directory fragments and captured application metadata were reconstructed with length and SHA-256 verification. Z14 has 35 native-padding directory fragments plus root; Z15/16/17 have 30/32/32 plus root. No zero-padded directories, structural findings, claimed-free fragments or unknown/unowned bytes in any state. Ownership candidate coverage is complete.

| Package | Z14 inode | generation | home CG | first data CG | both indirect root CGs |
|---|---:|---:|---:|---:|---|
| LBP base | 79872 | 1539 | 3 | 3 | 3 |
| Magicka | 186368 | 3587 | 7 | 7 | 7 |
| LBP patch | 239616 | 4611 | 9 | 9 | 9 |

All three start at home-relative fragment 16384; indirect roots at home-relative fragments 864 and 872. Flags 0x60000000 and modrev 6 retained. The portable allocator therefore successfully produced distributed homes and local first payload and indirect roots; this is insufficient for native acceptance of these titles.

Z14 -> Z15 deletes Magicka package and its app/PFS/PlayGo metadata; nbfree increases by 47725 and nffree by 23. LBP d0 shortens 2381 -> 2336 and f0 disappears. Z15 -> Z16 recreates Magicka PlayGo d0/d1 at 2141/2096 bytes without restoring the package, shortens LBP d1 to 2336 and recreates f0. Z16 -> Z17 changes LBP d0 at equal length and removes f0. LBP and Astro payload inodes and sizes persist. Z14 has 144/144 matches for each candidate Sony mask; Z15–Z17 have 143/144 each, solely CG7 after native Magicka removal. Stored CG7 masks remain identical to Z14 while bitmap-derived masks change. This is native deferred reconciliation, not an initial portable writer accounting discrepancy.

Exact identity preservation is now the leading operational hypothesis, not independently demonstrated necessity. Successful Z7 used exact identity and the same-title/source baseline; Z14 uses different titles, cross-source backups and mixed-title installation. To isolate identity, repeat the known successful Witcher Z0-based restore with the same archive and new portable allocation but without exact preservation, or create native LBP/Magicka backups from the target volume and compare exact vs portable restores with identical baselines. Do not force cross-volume identities past the existing identity/geometry checks. Retain the portable implementation as experimental; do not treat its successful allocation as proof of native title compatibility. No further writer modifications based on this capture.

#### 7.5.8 Q series: same-volume identity, recognition and launch (2026-12-06)

Z0 and S100/Q3 are independently formatted empty 144-CG bases of the same geometry, with 12 allocated inodes, 9 root-reachable paths and the same free capacity. Native source Z20 shares the S100 lineage. Their primary and alternate superblocks differ in filesystem IDs and timestamps in the earlier raw comparison; the initial /media_event_listener, /system_data and /user directory placements differ, with corresponding bitmap/accounting changes. S100 fs_id is (1796423437, 1); Z0 fs_id is (1796542364, 1). The outer master-key header differs independently of fs_id (section 7.1.5).

| State | Operation and operator observation |
|---|---|
| Q0 | Z0, LBP and Magicka, package-only exact inode identity with cross-volume override |
| Q1 | Q0 with fs_id changed to S100; package maps unchanged |
| Q2 | Neither recognized; Magicka package removed |
| Q3 | Native S100 empty base |
| Q4 | S100 full exact inode-identity restore, ordinary Sony allocator |
| Q5 | LBP recognized; Magicka removed |
| Q6 | LBP migration failed, CE-107552-0 |
| Q7 | Repeated S100 restore with readback; internal database rebuilt with experimental drive disconnected |
| Q8 | Both titles recognized |
| Q9 | Both migrated; Magicka launched; LBP launch failed |

Q1/Q4/Q7 package data block maps were identical. Q4 and Q7 had identical captured application metadata, CG and Sony table hashes, with a few directory and primary superblock timestamp changes; readback and database rebuild were not independently controlled. Native Z20 versus Q7: all 47,719 Magicka and 40,330 LBP patch data pointers matched, but only the first 51,200 of 186,113 LBP base pointers matched (27.51%; first divergence at LBN 51,200 = 3.125 GiB). Native and restored indirect roots differed. These observations motivated exact-placement replay rather than proving a placement requirement.

#### 7.5.9 QZ series: exact package placement and cross-volume failure

The experimental implementation on research/lbp-restore reserves native physical data and indirect-table addresses via the existing UFS accounting path, with a strict bitmap collision check and no relocation fallback. The package's inode number and generation are preserved. The initial dense full-block PS4 implementation preallocates/initializes the data before copying; resume is unsupported. psstorage validates the placement manifest against the source archive; cross-volume mode rebinds only the request's filesystem ID when geometry matches, requiring package-only identity preservation. It does not change the destination fs_id or outer header. Ordinary metadata is restored normally. See scripts/export-ps4-placement.py and the ps-extended-storage exact-placement documentation.

Native Z20 LBP package data runs (64 KiB logical blocks, 8 KiB fragments):

| Package | Starting LBN | End LBN exclusive | CG | First absolute fragment |
|---|---:|---:|---:|---:|
| Base | 0 | 51200 | 28 | 11943936 |
| Base | 51200 | 69632 | 29 | 12632064 |
| Base | 69632 | 120832 | 30 | 12795904 |
| Base | 120832 | 137216 | 31 | 13500416 |
| Base | 137216 | 184320 | 32 | 13680640 |
| Base | 184320 | 186113 | 33 | 14336000 |
| Patch | 0 | 40330 | 34 | Native captured pointer map |

QZ1 (S100, LBP alone, full identity and exact placement): operator confirmed recognition, successful migration, launch and existing save data/gameplay. The game displayed a nonfatal profile warning; it did not prevent use of the save or gameplay. Prior capture comparison reported all 226,443 data pointers, all 30 indirect tables and both full package inode records identical to Z20, zero structural findings, 288/288 Sony masks matching and zero unowned allocated bytes. This demonstrates one sufficient configuration, not necessity of each identity or placement component.

QZ2 (Z0, LBP alone, package-only identity + cross-volume override + exact placement): no games on first connect; safe eject. On second connect console reported corrupted USB extended storage. QZ3 (third reconnect): no games recognized. Prior capture comparison reported both full package inode records and all 30 indirect tables unchanged from QZ1, clean filesystem, 44 allocated inodes, 288/288 masks, no structural findings and no unowned bytes in QZ2/QZ3. QZ2->QZ3: both PlayGo d0/d1 PDBs shortened from 2381 to 2336 bytes, relocated from CG36 to CG0; f0.pdb generation changed 36->37; stamps, inode 3 marker (226516->226522) and tail changed; total free bytes unchanged. These are observations of metadata processing despite failed recognition; they do not establish why the console reported corruption.

QZ1 and QZ2 vary together in outer encryption lineage, fs_id, initial directory identity and ordinary restored inode identity. A literal scan of captured application metadata and the first 16 MiB of both archived LBP packages reported no direct fs_id or native inode identity matches; this does not exclude derived/encrypted identifiers, other package regions or internal-console database references. Q1 previously failed despite rebinding fs_id, but also lacked exact package placement. QZ4 (Z0 exact placement plus patched fs_id) is proposed, not performed at this checkpoint. Do not infer title registration semantics from the empty bases. Native console registration/migration is outside the captured UFS structures.


#### 7.5.10 Original-lineage capacity reduction: native PS4 transfer and launch (2026-12-06)

The same restoration approach was subsequently exercised on a smaller physical USB device, using the original-lineage stripped template associated with the LBP archive. This is a positive native-console result, rather than only a Linux mount or structural audit. The operator reported recognition, completion of migration to internal storage, and successful launch. Existing-save/gameplay validation was reported for the earlier QZ1 run; it was not separately reported for this smaller-device run.

| Parameter | Original template | Smaller destination |
|---|---:|---:|
| Raw device capacity (bytes) | 500,107,862,016 | 256,641,603,584 |
| Cylinder groups | 144 | 74 |
| Fragments per CG | 425,984 | 425,984 |
| Inodes per CG | 26,624 | 26,624 |
| Block / fragment size | 64 KiB / 8 KiB | 64 KiB / 8 KiB |
| Outer volume lineage and UFS fs_id | Original | Preserved |

The new final CG contains 231,488 fragments. The original header lineage and archived PS4 inode identities were preserved. The operator subsequently clarified that actual package extent relocation was exercised with modulo placement, including an extent in source CG134. With 74 destination CGs the modulo policy maps CG134 to CG60 (134 % 74 = 60), preserving the local fragment offset. This destination CG follows from the implemented policy; the exact extent type, addresses, length and total remap count have not been independently recovered from the final restore log. The earlier Z20 map in section 7.5.9 must not be assumed to be the complete placement plan of the later archived restore.

The initial shrink preflight refused to discard CG136 because it still contained six allocated inodes. A read-only inventory of the actual stripped template identified a directory-only PS5 support hierarchy:

| Path | Original inode | Original generation |
|---|---:|---:|
| ps5 | 3620864 | 69635 |
| ps5/system_data | 3620865 | 69636 |
| ps5/system_data/priv | 3620866 | 69637 |
| ps5/system_data/priv/appmeta | 3620867 | 69638 |
| ps5/user | 3620885 | 69656 |
| ps5/user/app | 3620886 | 69657 |

The staging workflow verified that these were eligible empty support directories, removed them using the filesystem's normal accounting path, and recreated them after the exact PS4 restore. Their original inode identities could not exist on a 74-CG destination. The original archive and template were not modified. The companion psstorage implementation updates the shortened filesystem geometry, CG accounting, summary, Sony inode-3 record array and raw capacity record on the staging image, with metadata readback and ownership checks before deployment.

**Interpretation.** The successful launch, including the operator-reported CG134 relocation, is evidence that original raw capacity, total CG count, the identities of these six support directories, and at least the relocated package extent's original absolute address are not immutable prerequisites for native acceptance of this LBP installation. Taken together with QZ1 and QZ2/QZ3, the results support an original-lineage dependency. They do not identify the binding's representation or establish that any one of the outer header, fs_id, package inode/generation, physical placement, other metadata or console-side state is individually necessary.

| Candidate condition | Same-lineage exact restore (QZ1) | Independent-lineage exact package restore (QZ2/QZ3) | Smaller original-lineage restore |
|---|---|---|---|
| Original outer header lineage and fs_id | Yes | No | Yes |
| Original package inode identity | Yes | Yes | Yes |
| All original package extent addresses | Yes | Yes | No (CG134 relocation reported) |
| Original raw capacity and CG count | Yes | Yes | No |
| Original identities of all support directories | Preserved in the full exact restore | Not guaranteed | No |
| Native recognition | Yes | No | Yes |
| Native transfer and launch | Yes | Not reached | Yes |

A checksum or authenticated volume association inside the separately encrypted package is a plausible hypothesis, not a decoded field or a demonstrated authentication mechanism. The earlier bounded literal scan did not find direct fs_id or native inode identity matches. Such a negative result does not establish that the association is absent, encrypted, hashed, or stored in the package rather than accompanying metadata or the console's internal database. The package contents remain opaque and unmodified by the restoration workflow.

The companion implementation now selects collision-free package CG placements automatically on smaller destinations, preferring original usable addresses. Native recognition, transfer and launch were achieved with actual modulo relocation according to the operator's CG134 observation. This is distinct from the later collision-driven CG advancement policy, which still requires separate native validation. The observation also does not isolate data-run versus indirect-table relocation or establish that arbitrary changes of placement are accepted. Independent structural captures of the final downsized state, the original archived placement manifest, and replication across other titles/devices would strengthen the evidence.

See [psstorage volume templates and smaller-drive restoration](https://github.com/soluwalana/ps-extended-storage/blob/research/lbp-restore/docs/volume-template.md). This result does not establish general resizing support, independence from the original encryption lineage, cross-console portability, or a method for modifying package authentication.

## 8. Intermittent Magicka duplicate-title defect

Operator reports a duplicate-title prompt on reattachment after an apparent successful move to the console. The SF8 and SF17 endpoints retain the original BGFT task; the second prompt is reported during attachment leading to SF18, not during SF17's transfer. SF18 included resolution selecting deletion of the external copy, not the console copy, and a four-title round trip. Exact ordering inside that checkpoint is not recoverable from the final snapshot alone.

| Snapshot | Magicka payload files | Magicka app directory | BGFT task 10000001 |
|---|---|---|---|
| SF7 | Present | Present | Present |
| SF8 | Absent | Empty | Present |
| SF15 | Absent | Empty | Present |
| SF17 | Absent | Empty | Present |
| SF18 | Absent | Absent | Absent |
| SF19 | Absent | Empty | Absent |
| SF20 | Absent | Absent | Absent |

SF8 and SF17 task directory and d0/d1 inode records have identical hashes. V4 SF1 confirms those task IDs refer to Magicka. V3 lacks later task payload bytes, so identical inode hashes cannot prove that the later PDB bytes remained identical. SF8 uses deferred release; SF17 uses eager release; SF19/SF20 succeeds without a duplicate prompt while 595 excluded regions persist. Thus stale eligibility is neither necessary nor sufficient in this observed set to explain the defect.

SF19 -> SF20: inode 3 SHA identical; marker identical; complete-block bitmap transitions zero; app directory removed; transformed prefix capacity-record bytes and stamps change. As established by the Z1 investigation (section 7.1), the prefix is not an opaque application digest. These observations do not identify the exact raw capacity words in SF19/SF20 or imply that every attach performs identical cleanup.

Most promising hypothesis: stale transfer bookkeeping or internal/external application database reconciliation. LBP cross-title reference is a testable lead, not proven causality. The internal PS5 database was not acquired. Never resolve an experimental prompt by deleting the only verified copy of a title.

## 9. Safe implementation boundary

Historical implementation boundary below predates the QZ exact-placement and smaller-volume validation; see sections 7.5.8–7.5.10 for newer writer and console results.

Current implementation at that earlier checkpoint:

- PS5-profile recognition and structural audit; protect hidden inode 3 and its dynamically located extent. Ordinary UFS2 unchanged.
- Read-only accounting diagnostics for physical free regions versus advertised eligibility. Do not use mask exclusions as physical ENOSPC.
- V4 metadata capture: root-reachable small regular files <= 1 MiB plus explicitly recognized application/PDB/PBM/patch metadata at full logical length; exclude .pkg and .pfs payloads; preserve paths, sparse holes, logical offsets, hash and omission inventory.
- No supported live Sony allocation-record writer or package-registration writer. The current experimental RW profile can still make the extension stale; use disposable clones only.

Future allocator constraints:

1. Standard bitmap/ownership verification always precedes allocation or freeing; never overwrite inode 3 or other reserved structures.
2. Preserve unknown bytes/flag bits and the primary/alternate superblock relationship; no speculative normalization.
3. Treat FREE/PART as an advisory secondary index. Native fallback, region-class placement and exact counter/marker increments are not yet determined.
4. Implement a validated state-transition model before updating records; specify error and crash recovery behavior. Correct standard accounting alone cannot establish Sony compatibility.
5. For a future writer, coordinate table/header marker, CG bitmap/counters, inode and indirect-pointer publication, superblock changes and durable fences; ordering across power loss is not inferable from clean snapshots.
6. Keep package registration, checksum/manifest verification and stale transfer task reconciliation as a separate layer. Do not regenerate opaque metadata merely because a known checksum can be recomputed.

Roadmap: #36 characterize metadata; #37 protect proprietary objects; #38 decode lifecycle; #39 maintain Sony summaries; #40 durability; #41 native round-trip; proposed #42 application registration consistency. #26 native FreeBSD validation remains deferred. Regression tests were added with the preceding branch changes, but their execution and console validation have not been demonstrated in this document.

## 10. Reproducing the analysis

Capture only offline and through the existing read-only mapping. Keep original captures and use a new study directory for upgrades.

```sh
python3 scripts/ps5-experiments.py run SF0 SF1 \
    --study-dir /mnt/devdrive/sony-study-v4 \
    --mountpoint /mnt/ps5-analysis-nvme \
    --unknown-byte-limit -1 --no-diff --dedup \
    -o /mnt/devdrive/sony-SF-v4.tar.zst
python3 scripts/ps5_dedup.py unpack /mnt/devdrive/sony-SF-v4.tar.zst \
    -o /mnt/devdrive/sony-SF-v4-unpacked
```

Use unique mountpoints for concurrent acquisitions. If a mount lifecycle race occurs, stop and inspect managed mount state; do not automatically unmount unknown stacked mounts. Capture and packaging must never modify the source. Unpacking restores compressed summaries and pointer evidence, not original raw snapshot directories.

In a rehydrated schema-1 summary:

```python
import base64, gzip, json, struct, zlib
with gzip.open("SF1.summary.json.gz", "rt") as f:
    s = json.load(f)
def raw(encoded):
    return zlib.decompress(base64.b64decode(encoded))
table = raw(s["sony"]["raw_zlib_b64"])
header = struct.unpack_from("<3I", table)
assert header[1] == 52 * len(s["groups"])
for g in s["groups"]:
    cg, f = g["cg"], g["fields"]
    words = struct.unpack_from("<13I", table, 12 + 52*cg)
    b = raw(g["raw_zlib_b64"])
    bitmap = b[f["freeoff"]:f["freeoff"] + f["ndblk"]//8]
    for first in range(0, len(bitmap), 2048):
        region = first // 2048
        physical_free = all(x == 0xff for x in bitmap[first:first+2048])
        advertised = bool(words[11] & (1 << region))
        if physical_free and not advertised:
            print(cg, region, "excluded")
```

This fixed-alignment classifier reproduces SF exclusions; it is deliberately not a universal counter/mask decoder. To compare states, derive the physical free/occupied status independently, then compare Sony bits, marker and counter residuals. Separate restored images from native transitions.

App-metadata records are keyed by inode and logical block; use coverage.app_files for path and file size, record logical_offset for placement, and hole_ranges for missing logical zero runs. Reconstruct file length exactly; validate each raw record SHA before assembling. Do not concatenate by lexical key order, hash physical slack, or confuse absent records from older coverage with file deletion.

The dedup bundle stores raw_zlib_b64 payloads as descriptors containing length, SHA-256 and offsets in chunks.bin. Each referenced chunk starts with a little-endian u32 length followed by bytes; concatenate in order and verify length/hash. Use the existing unpacker rather than altering evidence.

## 11. Next experiments

See [SG protocol](ps5-sg-experiments.md). Prioritize V4 before/after evidence for failed and successful Magicka transfers, including separate safe-eject and reconnect checkpoints; repeat with LBP present on USB to test the cross-reference.

SG12–SG17 now follow SG11 directly (the former repeated batch-pressure proposal is retired because SF already covered it). Record actual predecessors:

| State | Operation |
|---|---|
| SG12 | Magicka to USB |
| SG13 | LBP to USB |
| SG14 | Magicka to console, leave LBP on USB |
| SG15 | Reconnect and observe |
| SG16 | LBP to console |
| SG17 | Reconnect and observe |

Record exact prompts, actions, console firmware, title/patch version, base provenance, per-direction timing, free-space report and session boundaries. Compare PDB field-level changes, task IDs, embedded manifest bytes, raw capacity accounting, decoded prefix, stamps and inode 3 independently. Reuse SF for allocation-pressure analysis; no repeat batch workload is required. Any future targeted pressure study should be independent of SG and control eligibility, capacity and placement. Optional SG18–SG23 provide attach/restart and small-title tail controls.

Tail-specific measurements and falsification criteria are in the SG protocol; retain the complete tail at every checkpoint, even when the table marker and record array are unchanged.

Research questions still open:

- Native incremental allocation bookkeeping and CG0/final-CG counter residuals; validate H0 on additional geometries. Header word 0, W0 and upper mask bits are observed invariants of the sampled format; their semantic names and the inode 3 tail remain unknown, but are not active synthesis targets.
- Trigger and ordering of eager/deferred bookkeeping, partial eligibility, marker deltas and fallback policy.
- Whether the internal PS5 filesystem shares the same reservation mechanisms.
- Native validation of plaintext capacity-record synchronization and recognition of any genuinely different format. The sampled prefix constants 7/0/3 are no longer active decoding targets. Media stamp layout and approximate elapsed-tick rate are established; exact clock source, reset triggers and console validation semantics remain open, not writer synthesis targets.
- PDB remaining field IDs, unequal-length semantics, task lifecycle and console database reconciliation; exact ppbm bitmap roles and app.crc per-block checksum algorithm (requires controlled payload evidence). PBM framing, counts, digest equality, footer and completed bitmap encoding are established for the sampled states.
- Crash-consistent update ordering and native PS5 acceptance of driver-written changes.

Do not turn unresolved correlations into writer invariants. Keep the raw experimental evidence, and update this reference when a hypothesis is contradicted or independently verified.
