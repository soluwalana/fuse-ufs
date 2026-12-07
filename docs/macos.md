# macOS / macFUSE (initial read-only port)

The Darwin Cargo feature uses the existing fuser adapter, not the separate
fuse2rs adapter. fuser 0.16 discovers macFUSE through the fuse pkg-config
package and uses its libfuse2 compatibility transport. No Sony allocator,
metadata or on-disk layout changes are made in this phase.

## Build on a Mac

Install macFUSE from https://macfuse.github.io/ and approve its kernel
extension if using that backend. Install Rust (1.90 or newer), pkg-config
and zstd. Confirm that pkg-config can see the installed macFUSE package:

```sh
pkg-config --modversion fuse
make
cargo test -p rufs --ignore-rust-version
```

If pkg-config cannot locate fuse.pc, add the actual macFUSE pkgconfig
directory to PKG_CONFIG_PATH. Both arm64 and x86_64 need validation.

## First mount

Use a decrypted UFS2 image (not the encrypted Sony backing device).
Keep the daemon in a terminal; Darwin selects foreground execution even
without -f.

```sh
mkdir -p "$HOME/sony-ufs"
./fuse-ufs-bin --profile ps5 -f -o ro,nodev,nosuid,noexec /path/to/decrypted.img "$HOME/sony-ufs"
# In another terminal:
ls -la "$HOME/sony-ufs"
umount "$HOME/sony-ufs"
```

Test file contents against the Linux baseline and compare the backing image
hash before and after mounting. The companion ps-extended-storage Darwin
branch provides an initial image export path. A direct encrypted-device
backend is not implemented in this phase.

## Write gate

Darwin rejects rw before opening the backing file. The pinned fuser
0.16 release predates the macOS rename decoding fix in 0.19. A targeted
backport or adapter upgrade and real mount tests are required before
enabling writes. See https://github.com/cberner/fuser/blob/master/CHANGELOG.md.

Required validation: mount/unmount on macFUSE, byte-identical file reads,
directory traversal, large offsets, xattrs, then disposable-image rename,
unlink, allocation, dirty/clean lifecycle, fsync and PS5 acceptance.
FSKit is a separate follow-up; this phase does not claim support for it.
