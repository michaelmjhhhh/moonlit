---
name: moonlit-ship
description: >-
  End-to-end delivery workflow for the Moonlit macOS/GPUI repository. Use when
  the user provides a Moonlit feature, UI change, bug fix, or performance
  requirement and wants the agent to work on a dedicated branch, implement the
  change, open a PR, thoroughly review and fix/optimize issues, render inline
  HTML comparisons for UI or performance changes, and stop before merging with
  a fake-data test setup ready for user verification.
---

# Moonlit Ship (`moonlit-ship`)

Deliver a Moonlit requirement to a reviewed, CI-green, user-testable PR, then **stop before merge**.

## Rules

- Follow `AGENTS.md` (concise prose, no emojis, conventional commits, update `CHANGELOG.md`, no UI unit tests, fake `/tmp/` data only).
- **Never merge automatically.** Wait for the user's explicit merge instruction.
- **Never touch real user folders or existing Moonlit windows** when testing or benchmarking.

## Workflow

1. **Isolate** on a dedicated branch based on `origin/main`. Stay in the current checkout by default and reuse the task branch if it already exists. Preserve uncommitted changes.
   - Check `t3_thread_list` for another thread actively working on the same project. Use `t3_worktree_handoff` only when another such thread is running and this task still shares its checkout. Respect an explicit request to stay in place.
   - Being on `main`, having local changes, or seeing idle threads or existing worktrees alone never requires a new worktree.
2. **Baseline (when applicable)**:
   - **UI**: Follow `docs/design-system.md` + `gpui-kit` skills; support both Moonlit Light and Dark; update `docs/design-system.md` in the same change.
   - **Performance**: Measure before-metrics first against fake `/tmp/` fixtures (`script/latency-bench`, `script/memory-bench`, or a release benchmark).
3. **Implement & Verify Locally**: Implement the change, update `CHANGELOG.md` and affected docs, and pass `script/lint-comments`, `rustfmt --edition 2024 --check` on touched files, `cargo test` on affected crates, `cargo check --workspace` (plus `script/gpui-patches` if `patches/` changed).
4. **Open PR**: Commit, push, and open via `pull_request_create`.
5. **Review, Fix & Optimize**:
   - Thoroughly review the PR diff (and delegate an independent peer review via `delegate_task` when appropriate).
   - Fix bugs, edge cases, and meaningful performance issues; re-verify locally and push until zero blocking issues remain and PR CI checks pass (`watch_pull_request(until: "checks")`, then `unwatch_pull_request` before handback).
6. **Inline HTML Comparison (UI or Performance)**:
   - **UI changes**: Render a before/after visual comparison across Moonlit Light and Dark.
   - **Performance changes**: Render before/after benchmark statistics (table + charts).
   - Always check with `html_preview` first, then display inline with `html_render`.
7. **Prepare User Test & Stop Before Merge**:
   - Build `moonlit` (`cargo build --bin moonlit`, or `--release` for perf), create a `/tmp/moonlit-demo.XXXXXX` folder with fake data covering the change, and launch Moonlit against it.
   - Hand back with PR URL, head SHA, CI/review status, and test steps; wait for explicit approval to squash-merge (`pull_request_merge(method: "squash")`) and clean up the demo folder/process.
