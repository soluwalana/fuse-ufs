# SH — controlled BGFT task reintroduction

SG2 and SG14 retained Magicka's byte-identical BGFT task after moving the
game to console; SG3 and SG15 produced duplicate prompts. SG4/6 removed
the task and SG5/7 did not produce prompts. This is a controlled
sufficiency test, not a package or license experiment.

The tool restores only the two original SG2 files under
/user/bgft/task/10000001/ on a clean disposable clone. It verifies their
source hashes, original mode/ownership, writes via the PS5-profile FUSE
mount, safely unmounts, then captures and packages SH0/SH1. No packages,
PlayGo files, app directories or direct inode writes are introduced.

Current psstorage allows RW only for a regular disk image. The script
requires a new work directory and reflink-capable filesystem by default;
use --full-copy explicitly when a reflink is unavailable. The original
baseline remains unchanged. No physical drive restore is performed.

Run from the repository after building the PS5-profile fuse-ufs binary
and exporting PS_DRIVE_KEY:

```sh
python3 scripts/ps5-bgft-injection.py \
    --baseline /mnt/devdrive/sg0-ps5.img \
    --archive /mnt/devdrive/sony-SG-v4.tar.zst \
    --work-dir /mnt/devdrive/sony-sh-injection \
    --mountpoint /mnt/ps5-analysis-nvme
```

Use a native clean baseline with Magicka installed on console and no
external Magicka registration. Prefer a baseline already tested on the
console without a duplicate prompt, keeping that observation in notes.
A separately generated --control-only clone from the same baseline
tests RW mount/unmount without inserting files; use a different work
directory. Compare native behavior of the no-op control and injection
clone before attributing a prompt to the task itself.

| State | Operation |
|---|---|
| SH0 | Capture clean baseline read-only |
| SH1 | Clone, inject SG2 task, unmount and capture read-only |
| SH2 | Attach injected clone on disposable external media, record prompt; preserve console copy |
| SH3 | Capture a distinct post-reconciliation checkpoint if applicable |

SH2/SH3 are native observations, not automated by the script.
Do not claim a separate SH2 on-disk state if resolving the prompt was
necessary before safe eject; record prompt and reconciliation together.
The output image is sh1-ps5.img, and the pre-attach evidence bundle is
sony-SH-pre-attach.tar.zst in the work directory. Use an independently
verified disposable target for any later physical restore.

The writer still does not maintain proprietary Sony allocation records.
Standard verification and valid PDB contents cannot establish native
compatibility. Record database repair, format prompts and any unexpected
behavior. A format/repair prompt or failed attach is not a negative
result for task sufficiency; stop and investigate the writer confound.
Do not delete the only verified console copy. Neither task reinsertion
nor a duplicate prompt establishes package entitlement.

Source bytes are recovered locally from the SG archive and are not
checked into the repository. Preserve the exact archive and notes.
