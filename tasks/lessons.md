
## The git index is shared between agents (2026-11-11)
- **What happened:** with workers editing the same checkout, I ran `git add <file> && git commit`. A plain `git commit` commits everything staged, so it took another worker's 22 staged `git mv`s into my "Tony picture" commit. `main` then had the moved files without their edits and didn't compile.
- **Rule:** in a shared checkout, always commit with explicit paths, `git commit -m "…" -- <paths>` (that's `--only`), and look at `git diff --cached --stat` first. Tell workers the same.

## Pushing from a shared checkout (2026-11-11)
- **Pushing without touching the shared tree:** when origin moved and the working tree holds other agents' unfinished files, don't `pull --rebase` (it needs a clean tree, and `--autostash` touches their files). Build the commit on origin/main with a temporary index: `GIT_INDEX_FILE=… git read-tree origin/main; git update-index --add --cacheinfo …; git commit-tree`. Push it, then `git update-ref` local main and `git reset <new> -- <paths that changed>`, so the index matches the new HEAD.
- **zsh gotcha:** `$C:refs/...` is parsed as the `:r` modifier, so write `${C}:refs/heads/main`. Unquoted `$P` holding newline-separated paths is one argument in zsh (no word splitting); use `xargs` or `${(f)P}`.
- **Commits made outside this tree:** a commit built with a temporary index (or in another worktree) lands on main but NOT in the shared working tree. Someone has to apply it to the tree, or the next commit of those files from here silently reverts it. Check `git diff HEAD -- <paths>` after moving HEAD.

## Shared checkout + migrations (2026-11-11)
- In a shared checkout, anyone's `cargo test` / server run compiles and migrates whatever files are on disk, including another worker's uncommitted migrations. That froze unfinished migrations in the shared test DB (and an edited one then broke it with VersionMismatch). **Rule:** every worker builds in its own worktree (AgentGrid create_worktree) with its own test database; verify main in a clean export (`git archive origin/main`) against a fresh DB.

## Two Rust toolchains on this machine (2026-11-11)
- **What happened:** a terminal started with `bash -lc` picked Homebrew's `/opt/homebrew/bin/cargo` (rustc 1.91), which ignores `rust-toolchain.toml`, and the build failed: sqlx 0.9 needs 1.94+.
- **Rule:** run backend builds with `~/.cargo/bin/cargo` (rustup, honours the pinned 1.96) or a shell whose PATH has `~/.cargo/bin` first. If you see "rustc 1.91.1 is not supported", it's the wrong cargo, not the code.

## Verify a worker's "all green" yourself (2026-11-11)
- The logging worker reported 104/104, but on a clean copy of main its redaction test failed 4 runs out of 5. Its capture used per-test `tracing::subscriber::set_default`, and tracing's global caches (per-site interest, max level) race when tests run in parallel. A test that only passes alone, or with `--test-threads=1`, is broken.
- **Rule:** to capture logs in tests, install ONE global subscriber (`Once`) that routes each line to a thread-local buffer, never per-test `set_default`. Before reporting a worker's work as done, run main's suite several times in a clean `git archive` copy.
