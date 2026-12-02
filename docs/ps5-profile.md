# PS5 UFS2 extension (initial read-only profile)

Use the already mapped, decoded UFS2 device:

```sh
fuse-ufs --profile ps5 -f -oro /dev/mapper/PS5_DEVICE /mnt/ps5
```

The standard profile remains the default. The observed Sony marker
combination and geometry cause ordinary writable opens to fail closed.
The PS5 profile audits inode 3 and reports both region-map comparisons,
including differences. It never updates allocation metadata and rejects
writable mounts. This is not an exhaustive detector for every Sony format.

Observed layout on the 4 TB sample:

- 64 KiB blocks, 8 KiB fragments, 425984 fragments per full group.
- Inode 3 is a hidden, allocated 64 KiB regular file; its first direct
  fragment is 880 on that image (not hardcoded).
- Superblock raw little-endian words at 0x290, 0x298, 0x2a0 are
  a nonzero marker, 2, 3. The marker matches header word 2.
- Table header: 3 little-endian u32 values. Word 0 remains unexplained;
  word 1 is the record area length, word 2 matches the superblock marker.
- One 52-byte record per cylinder group; offsets 0x2c and 0x30 are
  region bitmaps. Each low bit represents 2048 full UFS2 blocks.
  The audit excludes incomplete filesystem blocks, allows a shortened
  final region, and excludes region zero from the partial map.
  The high bit is observed set, but its meaning is unknown.
- Offsets 0x00..0x2b include unidentified words and specialized counts.
  Their semantics and update rules are not yet established.

Before writable support: obtain differential PS5 allocation transitions,
decode the remaining fields, reserve inode 3 and its extents in all
allocator/reclamation paths, maintain the extension at allocation
transitions with appropriate durability ordering, preserve Sony-specific
superblock bytes and establish native console remount/transfer validation.
Do not use an unmodified FreeBSD repair utility on a Sony image as if
the hidden extension were ordinary UFS2 data.
