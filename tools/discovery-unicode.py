#!/usr/bin/env python3
"""Regenerate the Unicode data for discovery text normalization."""
from pathlib import Path
from struct import pack
from unicodedata import category, normalize, unidata_version

root = Path(__file__).resolve().parents[1] / 'crates/lw_core/src/discovery'
for form, filename in [('NFKD', 'unicode.bin'), ('NFD', 'unicode-sort.bin')]:
    payload = bytearray()
    records = bytearray()
    for code in range(128, 0x110000):
        if 0xAC00 <= code <= 0xD7A3:
            continue  # Rust decomposes Hangul algorithmically.
        character = chr(code)
        folded = ''.join(c for c in normalize(form, character) if not category(c).startswith('M'))
        if folded == character:
            continue
        encoded = folded.encode('utf-8')
        assert len(encoded) < 256 and len(payload) < 2**24
        records += pack('<II', code, len(payload) << 8 | len(encoded))
        payload += encoded
    (root / filename).write_bytes(pack('<I', len(records) // 8) + records + payload)
    print(f'Generated {len(records) // 8} {form} records from Unicode {unidata_version}')
