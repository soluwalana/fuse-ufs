#!/usr/bin/env python3
"""Export a dense, full-block PS4 package layout from unpacked deduplicated capture evidence."""
import argparse
import base64
import hashlib
import json
import struct
from pathlib import Path


def export(directory, state, title):
    s = json.loads((directory/'summaries'/f'{state}.json').read_text())
    e = json.loads((directory/'evidence'/f'{state}.json').read_text())
    chunks = (directory/'chunks.bin').read_bytes()
    g = s['manifest']['geometry']
    assert g['_endian'] == '<'
    bs, fs, n = g['bsize'], g['fsize'], g['nindir']
    frag = bs//fs

    def raw(row):
        d = row['raw_zlib_b64']
        out = b''.join(chunks[o+4:o+4+struct.unpack_from('<I',chunks,o)[0]] for o in d['offsets'])
        if len(out) != d['length'] or hashlib.sha256(out).hexdigest() != d['sha256'] or hashlib.sha256(out).hexdigest() != row['sha256']:
            raise ValueError('captured payload hash mismatch')
        return out

    packages = {}
    seen = set()
    for item in s['manifest']['coverage']['omitted_regular_files']:
        path = item['path'].lstrip('/')
        if title not in path.split('/') or not path.endswith('.pkg'):
            continue
        ino = item['inode']
        f = s['records'][f'inode/{ino}']['fields']
        inode = raw(s['records'][f'inode/{ino}'])
        if len(inode)!=256 or struct.unpack_from('<I', inode,80)[0]!=f['gen'] or list(struct.unpack_from('<12q', inode,112))!=f['db'] or list(struct.unpack_from('<3q',inode,208))!=f['ib']:
            raise ValueError('inode evidence mismatch')
        size = f['size']
        if size != item['size'] or size % bs or f['flags'] & 0x60000000 != 0x60000000 or f['extsize'] != 0:
            raise ValueError('unsupported package geometry or inode')
        total = size//bs
        if total > 12+n+n*n or total < 12:
            raise ValueError('unsupported package size')
        data = f['db'][:]
        tables = []
        visited = set()
        rows = {int(v['volume_offset'])//fs: (k,v) for k,v in e['indirect'].items() if k.startswith(f'indirect/{ino}/')}

        def walk(ptr, level, start):
            if ptr in visited or ptr not in rows:
                raise ValueError('missing or repeated table')
            visited.add(ptr)
            k,v = rows[ptr]
            if v['volume_offset'] % fs or v['fields'] != {'level':level,'logical_start':start}:
                raise ValueError('table location mismatch')
            tables.append([level,start,ptr])
            values = struct.unpack(f'<{n}Q',raw(v))
            stride = n**(level-1)
            for j,x in enumerate(values):
                lbn = start+j*stride
                if lbn >= total:
                    if x: raise ValueError('pointer after EOF')
                elif not x:
                    raise ValueError('sparse package is unsupported')
                elif level == 1:
                    if lbn != len(data): raise ValueError('non-sequential logical block')
                    data.append(x)
                else:
                    walk(x,level-1,lbn)
        start = 12
        for level,ptr in enumerate(f['ib'],1):
            if start < total:
                walk(ptr,level,start)
            elif ptr:
                raise ValueError('root after EOF')
            start += n**level
        if len(data)!=total or visited!=set(rows) or f['blocks']!=(total+len(tables))*bs//512:
            raise ValueError('incomplete or inconsistent block accounting')
        runs=[]
        for ptr in data:
            if runs and ptr == runs[-1][0]+frag*runs[-1][1] and ptr//g['fpg']==runs[-1][0]//g['fpg']:
                runs[-1][1]+=1
            else:
                runs.append([ptr,1])
        for ptr in data+[r[2] for r in tables]:
            if ptr<=0 or ptr%frag or ptr+frag>g['size'] or ptr in seen:
                raise ValueError('invalid or overlapping physical block')
            seen.add(ptr)
        identity = struct.pack('<8I',g['id0'],g['id1'],g['ipg'],g['fpg'],fs,g['iblkno'],ino,f['gen'])
        packages[path] = dict(identity=base64.b64encode(identity).decode(),size=size,runs=runs,tables=tables)
    if not packages:
        raise ValueError('no package found')
    return dict(schema=1,source_state=state,title=title,block_size=bs,fragment_size=fs,packages=packages)


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('directory',type=Path,help='unpacked deduplicated archive directory')
    p.add_argument('state'); p.add_argument('title'); p.add_argument('-o', '--output',type=Path,required=True)
    a=p.parse_args()
    result=export(a.directory,a.state,a.title)
    with a.output.open('x') as f: json.dump(result,f,indent=2);f.write('\n')
