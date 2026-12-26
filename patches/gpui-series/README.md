# Maintaining GPUI patches

Moonlit follows [Quiet.md's patch workflow](https://github.com/s1dashu/quiet-md/blob/3dfcda41ac218eb246b3f60d8e014aa1f4f4d15e/vendor/PATCHES.md).
Cargo builds the four checked-in GPUI directories under `patches/` directly.
Only maintainers and CI need the replay tool (Python 3.9+, Git and curl).
It leaves `block` and `taffy` alone.

`upstream.txt` pins each crates.io package by name, version and SHA-256.
The tool caches verified archives in `target/gpui-patches/`, omits package
metadata, lockfiles, examples, tests, benches and docs at the archive root,
then applies the numbered diffs in order relative to `patches/`.
The first patch for each crate also carries any manifest adjustments.

## Record a change

Start with `script/gpui-patches check`. Edit the checked-in sources, keeping
one logical change per patch. For example, after fixing a resize issue, run

```sh
script/gpui-patches save resize -m "Keep the selected row visible after resizing."
script/gpui-patches check
```

`save` includes every difference in the four crates, including new files.
Review and commit the new patch and corresponding sources together.
CI fails if replay differs from the checked-in files.

## Update upstream or revise a patch

Start with clean GPUI directories. For upgrades, update the versions and
checksums in `upstream.txt` from the crates.io index and align Cargo dependency
versions. Edit the numbered patches to resolve conflicts or remove fixes
already included upstream. Keep the remaining numbers stable.

```sh
script/gpui-patches sync
script/gpui-patches check
cargo check --workspace
```

`sync` replays everything in a temporary directory before updating the
checked-in sources. It stops on the first failed patch or local source edits.
Review the resulting diff and lockfile before committing.
