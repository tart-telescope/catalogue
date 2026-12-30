# Changelog

## Unreleased

### Fixed
- Server `FileCache`: one CelesTrak failure no longer turns into an hour of
  errors (incident of 2026-11-20, where every date of a `/bulk_az_el` request
  failed with "Already attempted" and buried the real cause under a traceback
  per fallback day):
  - `urlopen` now has a 20 s timeout (it previously could hang a worker
    thread for ever), sends an identifying `User-Agent`, and retries
    transient errors (dropped connections, timeouts, 429/5xx) up to three
    times with backoff
  - responses are validated as TLE data *before* they are written, so an
    error page from a rate limiter can never become a "good" cached file
  - request starts are spaced 1.5 s apart per host: a cold cache answering a
    multi-date request used to fire dozens of simultaneous requests at
    CelesTrak, which is what got the client cut off in the first place
  - when a download still fails, the nearest cached file (preferring an
    earlier date) answers the request with one warning instead of walking
    back a day per request and logging a full traceback at every step; with
    nothing cached the walk stays bounded at five days
  - the "already attempted" throttle message now carries the original
    exception, so the root cause survives to the caller instead of being
    replaced by a bare timestamp
  - existence-check and download are serialised per cache, so concurrent
    requests cannot duplicate a download or race the failure throttle
- Python client CLI: `--date` is now parsed with `datetime.datetime.fromisoformat`
  (issue #16). Previously it reached the client methods as a raw string and
  crashed inside `ecef_positions()` / `count_satellites()` with
  `AttributeError: 'str' object has no attribute 'tzinfo'`. The trailing `Z`
  form is accepted (Python ≥ 3.11, the package floor), a malformed date is
  rejected by argparse before any network call, and CLI smoke tests now drive
  `main()` end-to-end.
- Rust client `celestial_positions()` now reports GCRS RA/Dec, not raw TEME
  (issue #17). The ECEF position is rotated back to TEME with `-GMST` and then
  into the geocentric celestial reference frame (IAU 2006 precession plus a
  truncated nutation series) in the new `tart-catalogue-core::frames` module,
  before RA/Dec are computed. TEME and GCRS drift apart by ~0.3-0.6° at current
  epochs (and keep growing), so quoting TEME RA/Dec as celestial coordinates
  mislabels every satellite. The `tart-catalogue-core` and client reference-vector
  tests now pin the celestial values against the astropy vectors to 0.01°.

### Changed
- Docker Compose log rotation raised from 1 MB × 2 to 10 MB × 5 files: the
  first (real) exception of an incident had already rotated out of the logs
  by the time the errors were collected.

## v0.6.5

### Fixed
- Python client `celestial_positions()` returned barycentric RA/Dec: every
  satellite landed within ~0.03° of the Earth's own direction as seen from the
  Sun, because ECEF positions were transformed to `ICRS`, which is centred on
  the Solar System barycentre. Positions are now transformed to `GCRS`
  (geocentric) instead, so each satellite gets its real direction (issue #14).
  The reference vectors in `test-vectors/` carried the same error and have been
  regenerated; a regression test pins the fix.

### Added
- `celestial_positions()` accepts optional `lat`/`lon`/`alt` and then returns a
  *topocentric* RA/Dec, computed by subtracting the observer's `GCRS` position
  from the satellite's (a pure rotation). Without an observer the result is
  geocentric, matching the Rust client. The CLI gains `--lat`/`--lon`/`--alt`
  for the `celestial` subcommand.

### Changed
- `celestial_positions()` no longer uses the `ICRS` frame at all. Callers that
  need an inertial direction get `GCRS`; the values change from the previous
  (incorrect) ones.

## v0.6.4

### Changed
- The Python and Rust clients are released in lockstep and always share a
  version number. `invoke release` sets the Python client version to the Rust
  client version, so the two packages can no longer drift apart (which
  previously caused PyPI to reject the re-published Python wheel and fail the
  publish workflow).

## v0.6.3

### Fixed
- Python client publish: the client is now versioned independently and
  bumped with `--bump-py`, so `package.yaml` builds a fresh filename instead
  of re-publishing an existing `tart_catalogue_client` version (PyPI rejects
  duplicate filenames with HTTP 400).

## v0.6.2

### Added
- Release tooling (`tasks.py`, `RELEASE.md`): `invoke release` runs the
  pre-release gate (cargo workspace + Python client tests), bumps versions,
  stamps `CHANGES.md`, tags `vX.Y.Z`, and monitors the PyPI and crates.io
  publish workflows. No changes to the published client code.

## v0.6.1

### Fixed
- Rust client `benchmark`: a run that completes below timer resolution
  (a fully cache-hit `bench` with a small count) measured as exactly 0.0 s,
  turning `queries_per_sec` into JSON `null` and saturating
  `positions_per_sec` to `u64::MAX`. The elapsed time is now floored at 1 ns
  so the rate fields always serialize as finite numbers.

### Changed
- `benchmark` default count reduced from 1000 to 100 in both clients. 1000
  queries over the benchmark's one-week window land in ~168 distinct hourly
  TLE-cache buckets, more than the cache's 100-entry LRU limit, so the
  default run evicted and re-fetched its own entries against the live
  server; 100 stays within the cache.

## v0.6.0

### Added
- `tart-catalogue-core` crate: the TLE propagation and coordinate transforms
  (time/geo/propagation, plus the bulk many-instants-by-many-satellites entry
  point) extracted from the Rust client into a pure, I/O-free library that also
  builds for `wasm32-unknown-unknown` — the shape proposed in issue #10, so the
  TART web app's wasm wrapper can depend on it instead of reimplementing the
  maths. Gated by parity tests against `test-vectors/test_vectors.json`, vendored
  into the crate with a drift check against the canonical copy
- Root Cargo workspace covering the core and the Rust client
- Optional `code` key for satellites (issue #4): `"E11"` (Galileo, official
  GSC SV ID table), `"C14"` (BeiDou), `"PRN 13"` (GPS), QZSS PRN codes; the
  key is omitted where no guaranteed match exists. Included in `/catalog`,
  `/position`, `/bulk_az_el` and `/ephemerides`, and passed through by both
  clients
- `/bulk_az_el`: optional `elevation` filter (parity with `/catalog`)
- Test harnesses for the bulk endpoint and the ephemeris file cache
  (issues #1, #5): offline tests for per-date data isolation, download
  throttling regressions, determinism across server restarts, bulk==catalog
  parity, and a full server-chain check against the astropy reference vectors
  (measured agreement ~0.002°)

### Fixed
- Rust client: two date bugs made every position wrong (issue #9)
  - the SGP4 propagation interval mixed `Elements::epoch()` (years since
    J2000) with days since 1949-12-31, a ~74-year error; propagation now uses
    `Elements::datetime_to_minutes_since_epoch()`
  - `julian_day()` returned a Julian Day *Number* (noon-based) where a Julian
    *Date* was expected, rotating GMST by ~180.5°; it is now midnight-based
  - regression tests pin the client to the astropy reference vectors in
    `test-vectors/test_vectors.json` (0.05° tolerance); both bugs would have
    been caught by these tests
- Server `FileCache`: download throttling is per target file and only applies
  to failed attempts (issue #5). The throttle used to be keyed by the
  CelesTrak URL, which is date-independent: in a multi-date `/bulk_az_el`
  request only the first date downloaded its own TLEs, and every other date
  silently fell back to the wrong day's data
- Server `FileCache`: TLE data downloaded for a past date is also filed under
  its own TLE epoch (with a logged warning) instead of masquerading as the
  requested day (issue #5); downloads are written atomically so a failed
  transfer leaves no partial file
- `/bulk_az_el`: debug `print` replaced with logging

### Changed
- `tart-catalogue-client` is now a thin CLI over `tart-catalogue-core`; its
  local copies of the propagation/coordinate maths are gone (including the
  date-bug-prone `julian_day` arithmetic, superseded by the core's
  astropy-validated time handling), along with the direct `sgp4` dependency.
  The client's wire record keeps the optional satellite `code` and passes it
  through to every output; the core's minimal record does not carry it
- CLI JSON output (`ecef`, `azel`, `celestial`) is now grouped by date rather
  than by satellite, following the core's bulk loop shape; each row still
  carries both `name` and `date`
- crates.io publish workflow tests the whole workspace and publishes the core
  before the client, which now depends on it; a crate whose version is already
  on crates.io is skipped rather than failing the release, so a tag that bumps
  only one of the two still publishes the other
- Python client `celestial_positions`: the ITRS -> ICRS transform now runs once
  over all satellites at their shared epoch instead of once per satellite; the
  outputs are unchanged (0 mismatches over 140 live TLEs and the pinned
  astropy-vector tests) and a call for 140 satellites drops from ~3 s to ~45 ms.
  This removes ~18 s from a tart2ms `--add-model` conversion
  (tart-telescope/tart2ms#53).

## v0.5.2

### Fixed
- Server `/bulk_az_el`: invalid or >24h-future dates now return HTTP 400 instead
  of being re-wrapped as a 500 error
- Server `FileCache`: `get_object()` recursion on repeated download failure is
  now bounded (raises `RuntimeError` after 5 days of fallback); `os.makedirs()`
  uses `exist_ok=True` instead of silently swallowing errors
- Python client: `count_satellites()` with no `dt` argument no longer crashes
- Rust client: celestial Right Ascension is normalized to the [0, 24) hour range
  (was emitting negative values for roughly half of satellites); replaced
  panic-prone `.unwrap()` map lookups with descriptive errors

## v0.5.1

### Fixed
- Python client: prevent astropy from attempting IERS table downloads
  (`iers.conf.auto_max_age = None` alongside `auto_download = False`)

## v0.5.0

### Added
- `min_elevation` and `name_regex` filter parameters to `horizontal_positions()` in both clients
- Server: flux data loaded from `flux.json`, included as `jy` field in `/ephemerides` response
- Server: bug fixes (Pydantic v2 deprecation, /position error handler, stale debug log)

## v0.4.1

### Added
- `horizontal` CLI subcommand in both clients with configurable observer location

## v0.4.0

### Added
- `horizontal_positions()` method in both clients: ECEF → ENU → Az/El using WGS84 ellipsoid
- `geodetic_to_ecef()` helper in Rust for observer position computation
- Astropy-generated test vectors in `test-vectors/test_vectors.json` with TEME, ECEF, celestial, and horizontal reference values for 4 dates
- Coordinate transform tests: ECEF vs astropy TEME→ITRS, celestial vs astropy ITRS→ICRS, horizontal vs astropy AltAz
- GMST, Julian day, rotation matrix, and SGP4 orbital property tests in Rust
- `cargo test` in `publish-crate.yml` CI workflow

### Changed
- Caching now uses nearest-match within 12 hours instead of per-file staleness
- `count_satellites()` in Rust no longer does full SGP4 propagation (was 1000× slower than Python)
- Benchmark outputs JSON instead of plain text, includes `cache_entries` field
- Both client READMEs updated with full API documentation and coordinate transform tables

## v0.3.3

### Added
- `tart-catalog-client-py`: Python client fetching TLEs from `/ephemerides` and computing ECEF or celestial (RA/Dec) positions via SGP4 propagation
- `tart-catalog-client-rs`: Rust client with same ECEF/celestial output, using `sgp4` crate and GMST rotation
- `benchmark` subcommand in both clients: measures throughput with configurable iteration count, reports positions/sec, queries/sec, avg query time, and cache size
- `count_satellites()` method in both clients for fast satellite count without position computation
- `CatalogueClient` library API for both clients with `fetch_tles()`, `ecef_positions()`, `celestial_positions()`

### Changed
- Moved server package into `tart-catalogue/` subdirectory for cleaner project layout
- Renamed client directories from `python-client`/`rust-client` to `tart-catalog-client-py`/`tart-catalog-client-rs`
- Renamed packages to `tart-catalogue-client` for consistency
- Both clients default to `https://tart.elec.ac.nz/catalog` when `TART_CATALOGUE_URL` is unset
- Celestial positions are derived from ECEF positions (not computed independently)
- Migrated server from Poetry to `uv` for dependency management

### Performance
- Local ephemerides cache in `~/.cache/tart-catalogue/` with 12-hour freshness window and LRU eviction at 100 entries
- Nearest-match cache lookup: any cached entry within 12 hours of requested time is reused
- In-memory cache of pre-parsed SGP4 propagators avoids re-parsing TLE lines on repeated calls
- Pre-computed GMST rotation matrices per date in Rust, avoiding redundant trig per satellite
- Direct TEME→ECEF rotation in Python, replacing heavy astropy coordinate frame transform

### Fixed
- Circular import in `tart_catalogue` package exposed by uv editable install
- Dockerfile: `uvicorn` not found (switched to `uv run uvicorn`)
- Rust `count_satellites()` was doing full SGP4 propagation (now just counts TLE records)
- `Satrec` objects not pickleable (switched to in-memory dict cache)

## v0.3.2

### Changed
- Bumped version across all packages
- Updated README and TESTING documentation

## v0.3.0

- Initial uv-based release with FastAPI server, app_skyfield tools, and GitHub Actions publishing
