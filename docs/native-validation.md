# Native UFS2 validation (roadmap #26)

The Rust regression suite verifies driver invariants; native `fsck_ffs`
provides an independent oracle. Run on a FreeBSD host or VM with FUSE
available, the repository's normal test dependencies, and noninteractive
privileges for mdconfig/fsck_ffs/chown.

```sh
sudo -v
make test-native
```

For every writable integration fixture of native byte order, this checks a
disposable copy before mutation and again after a successful FUSE unmount.
The harness attaches it as a **read-only** vnode md device and invokes
`fsck_ffs -f -n`, detaching it afterward. It requires successful exit and
evidence that phase 5 ran, and rejects common unresolved/declined repair
diagnostics. Inspect the full transcript on failure. Opposite-endian images
are still tested by Rust/FUSE, but explicitly skipped by native fsck;
use an appropriate native-endian FreeBSD environment to independently
validate those images.

Baseline failures must be investigated separately: do not ascribe an
existing fixture problem to the driver. A failed post-write image is
retained at the reported path for diagnosis. No repair is performed.

The opt-in native checker is not run by the ordinary Linux `make test`
target. This workflow is infrastructure, not evidence that the current
implementation passes native fsck. PS5 validation must separately start
with an untouched Sony-formatted image and establish its native baseline.
