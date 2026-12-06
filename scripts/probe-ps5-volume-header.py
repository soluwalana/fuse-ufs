#!/usr/bin/env python3
"""Read-only Sony extended-storage header fingerprint and identity comparison.

Requires ps-extended-storage on PYTHONPATH and its cryptography dependency.
Uses PS_DRIVE_KEY or a local hidden prompt. Never emits keys, seeds, raw
headers, or the candidate 16-byte value. No writes to the source.
"""
import argparse
import hashlib
import json
import struct
import sys
from pathlib import Path

from psstorage.block import RawReader
from psstorage.extended import read_master, decrypt_sector, derive, read_aligned

SECTOR = 512


def sha(data):
    return hashlib.sha256(data).hexdigest()


def find_all(data, pattern):
    pos = 0
    offsets = []
    while True:
        pos = data.find(pattern, pos)
        if pos < 0:
            return offsets
        offsets.append(pos)
        pos += 1


def inspect(path, master):
    with RawReader(path) as reader:
        raw = reader.read_at(0, SECTOR)
        header = decrypt_sector(master, raw, 0)
        if header[:16] != b'ExtHDD::MetaData':
            raise ValueError('invalid extended-storage header magic')
        if struct.unpack_from('<I', header, 16)[0] != 1:
            raise ValueError('unsupported header version')
        body, digest = header[:0x1e0], header[0x1e0:]
        if hashlib.sha256(body).digest() != digest:
            raise ValueError('header body SHA-256 mismatch')
        field = header[0x40:0x50]
        key = derive(reader, master)
        sb = read_aligned(reader, key, 0x10000, 8192)
        if struct.unpack_from('<I', sb, 1372)[0] != 0x19540119:
            raise ValueError('invalid mapped UFS2 superblock')
        # Compare only selected decoded records; avoid interpreting the
        # plaintext capacity sector and master-key headers through volume XTS.
        regions = [
            ('sony_metadata_primary', 0x5000, 512),
            ('sony_metadata_secondary', 0xd000, 512),
            ('ufs_primary_superblock', 0x10000, 8192),
        ]
        matches = {}
        for name, offset, length in regions:
            data = read_aligned(reader, key, offset, length)
            hits = find_all(data, field)
            if hits:
                matches[name] = [offset + hit for hit in hits]
        padding = reader.read_at(0x12000, 0xe000)
        return {
            'path': str(path),
            'bytes': reader.size,
            'version': 1,
            'raw_header_sha256': sha(raw),
            'seed_sha256': sha(header[0x20:0x40]),
            'field_40_sha256': sha(field),
            'field_40_all_zero': not any(field),
            'header_digest_valid': True,
            'secondary_raw_identical': raw == reader.read_at(0x8000, SECTOR),
            'reserved_14_1f_zero': not any(header[0x14:0x20]),
            'reserved_50_1df_zero': not any(header[0x50:0x1e0]),
            'raw_padding_12000_1ffff_zero': not any(padding),
            'fs_id': list(struct.unpack_from('<II', sb, 0x90)),
            'field_40_literal_matches': matches,
            'searched_regions': [dict(name=n, offset=o, length=l) for n,o,l in regions],
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('images', nargs='+', metavar='LABEL=IMAGE')
    parser.add_argument('-o', '--output', type=Path, help='new JSON file; default stdout')
    args = parser.parse_args()
    master = read_master()
    states = {}
    for item in args.images:
        label, sep, path = item.partition('=')
        if not sep or not label or not path or label in states:
            parser.error('expected unique LABEL=IMAGE arguments')
        states[label] = inspect(Path(path), master)
        print('checked ' + label, file=sys.stderr, flush=True)
    groups = {}
    for field in ('raw_header_sha256', 'seed_sha256', 'field_40_sha256', 'fs_id'):
        by_value = {}
        for label, row in states.items():
            value = row[field]
            key = tuple(value) if isinstance(value, list) else value
            by_value.setdefault(key, []).append(label)
        groups[field] = list(by_value.values())
    report = dict(schema=1, states=states, equality_groups=groups)
    if args.output:
        with args.output.open('x') as out:
            json.dump(report, out, indent=2)
            out.write('\n')
    else:
        print(json.dumps(report, indent=2))


if __name__ == '__main__':
    try:
        main()
    except (OSError, ValueError, EOFError, struct.error) as exc:
        sys.exit('error: ' + str(exc))
