#!/usr/bin/env python3
"""
CLI entry points for the TART catalogue client.

Usage:
    uv run python -m tart_client.cli ecef [--date DATE] [--url URL]
    uv run python -m tart_client.cli celestial [--date DATE] [--lat LAT --lon LON] [--url URL]
    uv run python -m tart_client.cli benchmark [--url URL]
"""

import argparse
import datetime
import json
import os
import sys
import time

from tart_client import CatalogueClient


def cmd_ecef(args):
    client = CatalogueClient(base_url=args.url)
    results = client.ecef_positions(dt=args.date)
    print(json.dumps(results, indent=2))


def cmd_celestial(args):
    client = CatalogueClient(base_url=args.url)
    results = client.celestial_positions(
        dt=args.date, lat=args.lat, lon=args.lon, alt=args.alt
    )
    print(json.dumps(results, indent=2))


def cmd_horizontal(args):
    client = CatalogueClient(base_url=args.url)
    results = client.horizontal_positions(
        lat=args.lat, lon=args.lon, alt=args.alt, dt=args.date
    )
    print(json.dumps(results, indent=2))


def cmd_benchmark(args):
    N = args.count
    client = CatalogueClient(base_url=args.url)

    now = datetime.datetime.now(datetime.timezone.utc)
    week_ago = now - datetime.timedelta(days=7)
    step = (now - week_ago) / N

    t0 = time.perf_counter()
    total_positions = 0
    for i in range(N):
        dt = week_ago + step * i
        total_positions += client.count_satellites(dt=dt)
    elapsed = time.perf_counter() - t0

    from tart_client import CACHE_DIR

    cache_entries = len(list(CACHE_DIR.glob("*.json"))) if CACHE_DIR.exists() else 0

    print(
        json.dumps(
            {
                "server": client.base_url,
                "queries": N,
                "total_positions": total_positions,
                "elapsed_s": round(elapsed, 2),
                "positions_per_sec": round(total_positions / elapsed),
                "queries_per_sec": round(N / elapsed, 1),
                "avg_query_ms": round(elapsed / N * 1000, 1),
                "cache_entries": cache_entries,
            },
            indent=2,
        )
    )


def main():
    parser = argparse.ArgumentParser(description="TART Catalogue client")
    parser.add_argument(
        "--url",
        default=os.environ.get("TART_CATALOGUE_URL", "https://tart.elec.ac.nz/catalog"),
        help="Catalogue server URL",
    )
    parser.add_argument(
        "--date",
        # Parse here so subcommands always receive a datetime, never the raw
        # string (issue #16: a string --date crashed inside ecef_positions()
        # with AttributeError: 'str' object has no attribute 'tzinfo').
        # Python >= 3.11 (the package floor) accepts a trailing "Z".
        type=datetime.datetime.fromisoformat,
        default=None,
        help="UTC date in ISO format (default: now)",
    )

    sub = parser.add_subparsers(dest="command", required=True)

    p_ecef = sub.add_parser("ecef", help="Return ECEF positions")
    p_ecef.set_defaults(func=cmd_ecef)

    p_cel = sub.add_parser(
        "celestial", help="Return celestial (RA/Dec) positions (geocentric by default)"
    )
    p_cel.add_argument(
        "--lat",
        type=float,
        default=None,
        help="Observer latitude (deg) for topocentric RA/Dec; requires --lon",
    )
    p_cel.add_argument(
        "--lon",
        type=float,
        default=None,
        help="Observer longitude (deg) for topocentric RA/Dec; requires --lat",
    )
    p_cel.add_argument(
        "--alt", type=float, default=0.0, help="Observer altitude (m)"
    )
    p_cel.set_defaults(func=cmd_celestial)

    p_horiz = sub.add_parser("horizontal", help="Return horizontal (Az/El) positions")
    p_horiz.add_argument(
        "--lat", type=float, default=-45.87, help="Observer latitude (deg)"
    )
    p_horiz.add_argument(
        "--lon", type=float, default=170.60, help="Observer longitude (deg)"
    )
    p_horiz.add_argument(
        "--alt", type=float, default=100.0, help="Observer altitude (m)"
    )
    p_horiz.set_defaults(func=cmd_horizontal)

    p_bench = sub.add_parser("benchmark", help="Benchmark celestial position queries")
    p_bench.add_argument(
        "count",
        nargs="?",
        type=int,
        default=100,
        help="Number of positions to request (default: 100)",
    )
    p_bench.set_defaults(func=cmd_benchmark)

    args = parser.parse_args()
    args.func(args)


if __name__ == "__main__":
    main()
