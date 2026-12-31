# Publishing a PengVIn source update

1. Bump `version` in both manifests, update the changelog and test the intended commit. Keep `pengvin-pulse` as the mod ID.
2. Prepare the local SDK as in the README. Run `python3 scripts/release.py` (Python 3.11+). Check the catalog diff and the six files inside the archive. `path` is deliberately absent: launcher installs use the verified release, not the developer-only SDK symlink.
3. Commit all intended changes, including `catalog.json`. Push a new `vX.Y.Z` tag for that commit and publish the two versioned artifacts from `dist` to that GitHub Release. Never replace an existing release archive.
4. Check the anonymous release download and checksum before pushing `main`. Refresh the repository source in PengVIn. The launcher detects the changed version and checksum. A code push alone is not a release.
