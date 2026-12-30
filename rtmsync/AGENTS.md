# AGENTS.md — rtmsync

Commits and syncs a todo.txt through its Git or Pijul repository. Git and Pijul only.

- `Change` is the only wording of rtm's commit messages; it names an item by its line without `uuid:` and `sub:`, an archived one by its description.
- `commit` and `commit_files` take a `Change`, never text; `Change` owns its items (a copy is cheap), so nothing that carries one takes a lifetime.
- Desktop builds drive VCSs through their executables (`git`, `pijul`) and link no Git or Pijul library; Android and iOS builds use git2 in `linked.rs`, Git only, chosen by the target inside `rtmsync`.
- The `linked` feature puts the git2 backend into a desktop build for tests, without HTTPS and SSH; rtmapp's `linked` feature passes it on for tests and trials, and no package enables either.
- A linked operation first removes leftover lock files and finishes a sync recorded in `rtm-sync`, so it may rewrite files: only rtm works in such a clone, one operation at a time under the write lock, and a frontend reads the file after `check`.
- Linked sync writes nothing on a conflict (histories with no common commit are one) or when an uncommitted change is in the way, waits 20 s for a silent remote, and reports every network failure as `Failed`, never `Timeout`.
- The `Access` provider answers for credentials and SSH host keys; `rtmsync` stores and logs neither, and `Credentials` never derives `Debug`.
- A linked operation refuses the second credential request, answers a host key with accept or an error (never passthrough) and any other certificate with passthrough (never accept); the host-key callback is set for non-`http(s)://` remotes only, so that libgit2 reports a bad TLS certificate by its own code.
- `set_config_home`, `default_identity`, `set_default_identity`, `clone`, `set_aside`, `has_unpushed` and `commit_removal` work on the linked backend only, and the executable backend returns `Unavailable`; `discard` works on both backends for Git and on the executable one only for Pijul; `clone` takes no lock, and refuses an address that carries a password and an existing directory.
- `set_config_home` makes one directory's `.gitconfig` the only Git configuration outside a clone and is called before the first linked operation; `set_default_identity` writes nowhere else.
- Git's exits `set_aside` and `discard` never fetch: they reset to the upstream as the last sync fetched it (the linked backend through the sync record), and `set_aside` resets only after the remote reported its side branch as accepted.
- Pijul's `discard` asks the remote (`push --dry-run`) before it changes anything, and never runs `unrecord` without a change, which would open an editor.
- git2, libgit2-sys, libssh2-sys, openssl-sys and openssl-src have exact versions in `Cargo.toml`: bump them together, after reading their advisories.
- `Error` says what went wrong, never how: program names, exit statuses and stderr stay in `executable.rs`.
- `detect` looks only at the markers `.git` and `.pijul` and runs nothing; `.git` is checked with `exists`, as it is a file in worktrees and submodules.
- `check` is the one copy of the repository rules; frontends map its result to messages, exit codes or dialogs and never re-implement them.
- `commit_files` commits only the files named and leaves the user's other staged changes staged; never `add -A` or `commit -a`.
- Executables get paths after `--` (git also `--literal-pathspecs`, except for `check-ignore`), a null stdin, and `CREATE_NO_WINDOW` on Windows.
- Parse only locale-independent output (porcelain v2, plain path lists); no `LC_ALL`.
- The executable backend's pull and push run with `GIT_TERMINAL_PROMPT=0` and a 60 s timeout, their output in private temp files, not pipes (ssh can outlive git and hold them open).
- The executable backend retries a call failing on `index.lock` for about 3 s, never removes the lock and aborts a stopped rebase only in `discard`.
- A missing file's state is unreliable: callers skip the check, and only `commit_removal` commits a deletion.
- Canonical Windows paths lose their `\\?\` prefix, which git refuses as a working directory.
- `tests/sync_pijul_tests.rs` holds exactly one test, as it sets process-wide environment variables; it skips without `pijul` unless `RTM_REQUIRE_PIJUL` is set.
- Pijul from 1.0.0-beta.15 signs only through an SSH agent, a stub on Windows, so it cannot record there; Windows CI uses the prebuilt beta.11 (pijul does not build under MSVC).
