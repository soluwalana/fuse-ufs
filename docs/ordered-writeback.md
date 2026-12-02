# Experimental ordered append writeback (#29)

This is a restricted prototype, not full FreeBSD soft updates or a
journal. The default remains the synchronous implementation. Enable on a
disposable image with:

```sh
fuse-ufs --profile ps5 --writeback-mib 32 -f -orw,noatime /dev/mapper/PS5_CLONE /mnt/ps5
```

Aligned regular-file EOF appends into an existing indirect leaf enter an
in-memory epoch spanning multiple write requests. The overlay provides
read-your-writes for data, inodes, indirect pointers and allocation maps.
Pages in the prerequisite and publication sets must be disjoint.

Commit writes allocation maps, CG and superblock summaries and data in
sorted/coalesced runs; fences them; then writes indirect pointers and
inode records; fences again. There is no publication before the first
fence. A failed commit poisons the session and leaves the filesystem
dirty. A crash during publication can still cause leaks or accounting
discrepancies requiring native recovery. No transactional atomicity or
Sony allocation-table updates are claimed.

The page-byte threshold is soft (one request of at most 32 filesystem
blocks plus associated metadata may overshoot; the coalescing buffer is
bounded to approximately 1 MiB). Other mutations and fallback writes
commit first. Sync, close/flush, synchronous writes and clean unmount
commit outstanding work. No background timer. Mount options sync and
dirsync are rejected with this feature enabled. Partial/unaligned
writes, direct blocks, creation of indirect trees, and all deallocation
retain the existing ordered path. Those operations are not yet optimized.

Initial tests exercise phase ordering, overlay visibility, fence failure,
multi-request append and truncate. Real-device power-loss behavior and
native fsck validation remain outstanding. Use a fresh disposable clone
for each benchmark.
