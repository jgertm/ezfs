#!/usr/bin/env python3
"""Extract exact landmark request order from FLIGHTSIM_STREAM_TRACE stderr.

Use the resulting file with --profile-stream to replay CPU preparation without
GPU or flight timing differences. No server or device access is needed.
"""
import argparse
import hashlib
import json
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('trace', type=Path)
    parser.add_argument('--out', required=True, type=Path)
    args = parser.parse_args()
    requests, prepared = [], []
    for line in args.trace.read_text().splitlines():
        row = line.split(',')
        if row[0] == 'stream-request' and len(row) == 3:
            requests.append(row[2])
        elif row[0] == 'stream' and len(row) == 6:
            prepared.append(dict(at_ms=float(row[1]), path=row[2], bytes=int(row[3]),
                                 read_ms=float(row[4]), prepare_ms=float(row[5])))
    if not requests:
        parser.error('no stream-request rows; enable FLIGHTSIM_STREAM_TRACE=1')
    args.out.write_text('\n'.join(requests) + '\n')
    print(json.dumps(dict(requests=len(requests), completed=len(prepared),
                          request_sha256=hashlib.sha256(args.out.read_bytes()).hexdigest(),
                          slowest_preparation=sorted(prepared, key=lambda r: r['prepare_ms'], reverse=True)[:20]), indent=2))


if __name__ == '__main__':
    main()
