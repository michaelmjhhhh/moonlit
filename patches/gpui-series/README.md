# Maintaining GPUI patches

Moonlit follows [Quiet.md's patch workflow](https://github.com/s1dashu/quiet-md/blob/3dfcda41ac218eb246b3f60d8e014aa1f4f4d15e/vendor/PATCHES.md).
Cargo builds the four checked-in GPUI directories under `patches/` directly.
Only maintainers and CI need the replay tool (Python 3.9+, Git and curl).
It leaves `block` and `taffy` alone.

`upstream.txt` pins each crates.io package by name, version and SHA-256.
The tool caches verified archives in `target/gpui-patches/`, omits package
metadata, lockfiles, examples, tests, benches and docs at the archive root,
then applies the numbered diffs in order relative to `patches/`.
Keep packaging changes in `0000-vendor-setup.patch`. It removes manifest
targets omitted from the archive, configures macOS builds and trims whitespace
in upstream documentation. Removing a feature patch leaves this setup intact.

## Record a change

Start with `script/gpui-patches check`. Edit the checked-in sources, keeping
one logical change per patch. For example, after fixing a resize issue, run

```sh
script/gpui-patches save resize -m "Keep the selected row visible after resizing."
script/gpui-patches check
```

To revise an existing change, edit the checked-in sources and run
`script/gpui-patches update 0009` using the relevant four-digit number.
The tool folds the edits into that patch using a three-way merge. It keeps
the number and description, then replays the remaining patches. It replaces
the patch only if the result matches the edited sources.

Both commands include all tracked changes and new files that Git does not
ignore across the four crates. Review and commit the patch and corresponding
sources together. CI fails if replay differs from the checked-in files.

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


## Resolve a conflict

On replay failure the tool prints a temporary directory and the Git tree ID
from before the failing patch. Open that directory, inspect the `.rej` files
and apply the rejected changes by hand. For a three-way merge, resolve the
conflict markers instead. Stage only resolved source files in this temporary
repository. Keep reject files out of the patch.

Run `git diff --cached --binary <tree-id>` there and use its output to replace
the diff below the original patch description. For a rejected patch, stage
the successfully applied hunks too. Return to Moonlit and rerun `sync` for
an upgrade or `check` for edited sources. Remove the temporary directory
once verified.
