#!/usr/bin/env python3
"""Read-only probe of PS4 package bytes for literal FS IDs and inode identities.

No package format, encryption, or signing assumptions. Default: first 16 MiB.
Use --full for an exhaustive literal byte search and whole-file SHA-256.
Offsets in reports are logical offsets within each package, not disk offsets.
"""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import struct
import sys

CHUNK = 8 * 1024 * 1024


def assignment(s):
    name, sep, value = s.partition('=')
    if not sep or not name or not value:
        raise ValueError('expected LABEL=VALUE: ' + s)
    return name, value


def pair(s):
    parts = s.split(':')
    if len(parts) != 2:
        raise ValueError('expected two integers separated by a colon: ' + s)
    values = tuple(int(x, 0) for x in parts)
    if any(not 0 <= v < 2**32 for v in values):
        raise ValueError('identity words must be unsigned 32-bit integers')
    return values


def make_patterns(fsids, identities):
    patterns = {}

    def add(name, raw):
        patterns.setdefault(raw, []).append(name)

    for kind, values in [('fsid', fsids), ('inode', identities)]:
        for label, (a, b) in values.items():
            for endian, tag in [('<', 'le'), ('>', 'be')]:
                add(f'{kind}:{label}:pair32:{tag}', struct.pack(endian+'II', a, b))
                add(f'{kind}:{label}:pair64:{tag}', struct.pack(endian+'QQ', a, b))
                add(f'{kind}:{label}:word0:32:{tag}', struct.pack(endian+'I', a))
                add(f'{kind}:{label}:word0:64:{tag}', struct.pack(endian+'Q', a))
                if kind == 'inode':
                    # A generation alone is frequently a coincidental match.
                    add(f'{kind}:{label}:generation:32:{tag}', struct.pack(endian+'I', b))
            for value in (str(a), f'{a:08x}', f'{a:08X}', f'0x{a:08x}',
                          f'0x{a:08X}', f'{a}:{b}', f'{a},{b}', f'{a:08x}:{b:08x}'):
                for encoding in ('ascii', 'utf-16-le', 'utf-16-be'):
                    add(f'{kind}:{label}:text:{encoding}:{value}', value.encode(encoding))
    return patterns


def probe(path, patterns, limit, max_hits):
    before = path.stat()
    length = before.st_size if limit is None else min(before.st_size, limit)
    digest = hashlib.sha256()
    results = {p: {'patterns': names, 'bytes_hex': p.hex(), 'count': 0, 'offsets': []}
               for p, names in patterns.items()}
    # Retain a suffix so matches spanning a read boundary are not missed.
    overlap = max(map(len, patterns), default=1) - 1
    tail = b''
    first = b''
    done = 0
    with path.open('rb') as stream:
        while done < length:
            data = stream.read(min(CHUNK, length - done))
            if not data:
                raise OSError('unexpected EOF: ' + str(path))
            if not done:
                first = data[:256]
            digest.update(data)
            window = tail + data
            base = done - len(tail)
            for pattern, result in results.items():
                pos = 0
                while True:
                    pos = window.find(pattern, pos)
                    if pos < 0:
                        break
                    offset = base + pos
                    if offset + len(pattern) > done:
                        result['count'] += 1
                        if len(result['offsets']) < max_hits:
                            result['offsets'].append(offset)
                    pos += 1
            done += len(data)
            tail = window[-overlap:] if overlap else b''
    after = path.stat()
    if (before.st_ino, before.st_size, before.st_mtime_ns) != (
            after.st_ino, after.st_size, after.st_mtime_ns):
        raise OSError('package changed during read: ' + str(path))
    return {
        'size': before.st_size,
        'scanned_bytes': done,
        'complete_scan': done == before.st_size,
        'sha256': digest.hexdigest(),
        'header_hex_256': first.hex(),
        'matches': [r for r in results.values() if r['count']],
    }


def files_at(root, title):
    if root.is_file():
        return [(root.name, root)]
    if not root.is_dir():
        raise ValueError('root does not exist: ' + str(root))
    files = []
    for path in root.rglob('*.pkg'):
        rel = path.relative_to(root)
        if title is None or title in rel.parts or title in root.parts:
            files.append((rel.as_posix(), path))
    return sorted(files)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', action='append', required=True, metavar='LABEL=PATH',
                        help='read-only SonyUFS mount, archive filesystem directory, or individual package')
    parser.add_argument('--title', help='filter package paths by title ID, e.g. CUSA00473')
    parser.add_argument('--fsid', action='append', default=[], metavar='LABEL=WORD0:WORD1')
    parser.add_argument('--inode', action='append', default=[], metavar='LABEL=INODE:GEN')
    parser.add_argument('--placement', type=Path, help='also scan identities from an existing placement manifest')
    parser.add_argument('--header-mib', type=int, default=16, help='scan this many MiB per file (default 16)')
    parser.add_argument('--full', action='store_true', help='scan and hash complete packages')
    parser.add_argument('--max-hits', type=int, default=32, help='retain at most this many offsets per byte pattern')
    parser.add_argument('-o', '--output', type=Path, help='JSON report, exclusive creation; default stdout')
    args = parser.parse_args()
    if args.header_mib <= 0 or args.max_hits < 0:
        parser.error('invalid scan limit')
    fsids = {k: pair(v) for k, v in map(assignment, args.fsid)}
    identities = {k: pair(v) for k, v in map(assignment, args.inode)}
    if args.placement:
        plan = json.loads(args.placement.read_text())
        if args.title and args.title != plan['title']:
            parser.error('placement title differs from --title')
        args.title = plan['title']
        for name, row in plan['packages'].items():
            a, b, _, _, _, _, ino, gen = struct.unpack('<8I', base64.b64decode(row['identity'], validate=True))
            fsids.setdefault('placement-source', (a, b))
            if fsids['placement-source'] != (a, b):
                parser.error('placement manifest mixes filesystem IDs')
            identities['placement:' + name] = (ino, gen)
    roots = {}
    for label, value in map(assignment, args.root):
        if label in roots:
            parser.error('duplicate root label: ' + label)
        roots[label] = Path(value)
    patterns = make_patterns(fsids, identities)
    report = {'schema': 1, 'title': args.title, 'fsids': fsids, 'identities': identities,
              'mode': 'full' if args.full else 'header', 'roots': {}, 'comparisons': []}
    for label, root in roots.items():
        rows = {}
        for rel, path in files_at(root, args.title):
            print(f'{label}: {rel}', file=sys.stderr, flush=True)
            rows[rel] = probe(path, patterns, None if args.full else args.header_mib * 1024**2,
                              args.max_hits)
        if not rows:
            raise ValueError('no matching packages: ' + str(root))
        report['roots'][label] = {'path': str(root), 'packages': rows}
    labels = list(roots)
    if len(labels) > 1:
        first = report['roots'][labels[0]]['packages']
        for label in labels[1:]:
            other = report['roots'][label]['packages']
            for rel in sorted(first.keys() | other.keys()):
                a, b = first.get(rel), other.get(rel)
                row = {'reference': labels[0], 'candidate': label, 'path': rel,
                       'present_in_both': a is not None and b is not None}
                if a is not None and b is not None:
                    row.update(size_equal=a['size'] == b['size'],
                               scanned_bytes_equal=a['scanned_bytes'] == b['scanned_bytes'],
                               scanned_sha256_equal=a['scanned_bytes'] == b['scanned_bytes']
                                   and a['sha256'] == b['sha256'],
                               header_256_equal=a['header_hex_256'] == b['header_hex_256'],
                               complete_file_comparison=a['complete_scan'] and b['complete_scan'])
                report['comparisons'].append(row)
    if args.output:
        with args.output.open('x') as out:
            json.dump(report, out, indent=2)
            out.write('\n')
    else:
        json.dump(report, sys.stdout, indent=2)
        print()


if __name__ == '__main__':
    try:
        main()
    except (OSError, ValueError, KeyError, struct.error) as exc:
        sys.exit(f'error: {exc}')
