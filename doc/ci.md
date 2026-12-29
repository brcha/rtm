# CI

- **Linux CI apt hardening (RTM-28):** GitHub-hosted Ubuntu runners resolve apt through a
  mirrorlist that tries `azure.archive.ubuntu.com` before falling back to `archive.ubuntu.com`.
  When the Azure-local mirror degrades — dropping connections rather than refusing them — apt
  retries it per index file across roughly twenty files, which can stall a job for hours with no
  bound. Any job that installs apt packages (`release.yml`'s `linux-deb` job, and `rust.yml`'s Linux
  job for pijul's libraries since RTM-18) overwrites `/etc/apt/apt-mirrors.txt` with the canonical
  archive before updating, and passes explicit `Acquire::Retries`/timeout options to both
  `apt-get update` and `apt-get install` as defence in depth. **Do not revert this for a marginally
  faster "good day" run** — it trades a small, predictable slowdown for an unbounded hang becoming
  a fast, loud failure instead.
  - **When Ubuntu's DNS fails (RTM-213):** on 2026-11-11 Canonical's nameservers for `ubuntu.com`
    were unreachable from Azure's resolver, which the runners use, so `archive.ubuntu.com` and
    `security.ubuntu.com` did not resolve. Each apt step therefore first looks up
    `archive.ubuntu.com` (`getent hosts`). When the name does not resolve, it pins
    `http://mirrors.edge.kernel.org/ubuntu/` instead, with a warning: a full Ubuntu mirror, with
    `-security`, on DNS that does not go through Canonical's. On the runners every suite goes
    through the mirror list, so the list is the only thing that changes; `linux-deb-install`'s
    `ubuntu:latest` container names both hosts directly, so there the step rewrites its
    `ubuntu.sources`. A normal day is unchanged.
  - The fallback is a lookup, not a second entry in the mirror list: apt would try the archive
    first for every file, and each failed lookup takes 20 s (about 80 s with the retries), far past
    the step timeouts for the dozens of packages `linux-deb` installs.
  - `packages.microsoft.com`, which still resolved, is no alternative: it carries only Microsoft's
    own packages, none of the Ubuntu ones these jobs install.
- **Which changes start which build (RTM-76):** Markdown alone (`**/*.md`) starts no build.
  - The ruleset "Run tests in the PR" covers `main` and `releases/**` (RTM-78). It requires the
    checks `validate` (`pr-title.yml`, which requires a scope from the list under "Commit
    subjects" in `AGENTS.md`) and `rust`, `nix` and `release`: one gate job per
    workflow, which passes when its builds passed or were skipped and fails when any failed or was
    cancelled.
  - So `rust.yml`, `nix.yml` and `release.yml` run on every pull request, never filtered by
    `paths` on the trigger: a workflow skipped by a path filter never reports its checks, and the
    required check would block the merge. Their `changes` job reads the pull request's diff and
    skips the build jobs when none of the workflow's inputs changed, Markdown always excluded
    (RTM-82):
    - Rust: the crates, `Cargo.toml`/`Cargo.lock`, the workflow.
    - Nix: the crates, `Cargo.toml`/`Cargo.lock`, `flake.nix`, `flake.lock`, `default.nix`,
      `shell.nix` (`nix flake check` evaluates the dev shells), the workflow. A pull request
      against `main` builds on macOS too only when it changes a `Cargo.toml`, `Cargo.lock`, a
      Nix file or `nix.yml`; pushes to `main` and pull requests against a release branch always
      build on both systems.
    - Release: against `main`, only what the packages alone read (`rtmapp/wix/`,
      `rtmapp/assets/`, `rtmapp/build.rs`, `LICENSE`, the build and check scripts and the
      workflow's PowerShell helpers, the workflow); against a release branch, also the crates and
      `Cargo.toml`/`Cargo.lock`.

    Keep each list in step with what its build reads (a tracked `rust-toolchain*` or `.cargo/`
    would go into Rust's and Nix's), and a new crate or Nix file goes into both of `nix.yml`'s
    lists. Release's list for `main` leaves the crates out on purpose; a new file that only the
    packages read goes into it. The website (`site/`, `scripts/site/`, `site.yml`,
    `vercel.json`; RTM-79) is in none of them.
  - What the narrower rules cost: a change to crate sources alone that breaks only the macOS Nix
    build shows in the Nix run on `main`, after the merge. A crate change that breaks only a
    package shows in the next Release run, so the release process dry-runs Release on `main`
    before a branch is cut (see [Release Process](release-process.md)).
  - Pushes to `main` start Rust and Nix unless every changed file is Markdown or part of the
    website (RTM-87): `site/**`, `scripts/site/**`, `.github/workflows/site.yml`, `vercel.json`
    (`paths-ignore`; no checks are required there). Release also runs by manual dispatch, always
    building, and never on tags (RTM-102, see [Release Process](release-process.md)).
  - The four workflows behind the required checks run on every pull request against `main` or
    `releases/**`. The required checks are not enforced when a branch is created
    (`do_not_enforce_on_create`), so a release branch can be cut by pushing a `main` commit,
    which has no PR checks. Besides the checks, the
    ruleset forbids deleting and force-pushing those branches and allows only squash-merged PRs.
  - A second ruleset, "Protect tags", covers every tag (see "Workflow token").

  A new required check needs the same shape: a gate job that always runs, not a path filter.
- **Build cache:** `rust.yml`'s `build` job restores Cargo's registry and the dependencies' build
  output with `Swatinem/rust-cache`, pinned as in `release.yml`, right after checkout.
  - The action's default key (job id, OS and architecture, rustc version, a hash of every
    `Cargo.lock`/`Cargo.toml`) gives each runner its own entry and keeps this debug build apart
    from the release jobs' caches, so no `key` is set.
  - A pull request's run restores its own cache, else `main`'s; the cache is saved only when the
    job succeeds. The workspace crates themselves still compile on every run.
  - pijul keeps its own cache (`~/.pijul-ci`), outside what the action saves.
- **Linked backend tests:** after "Run tests", `rust.yml`'s Linux job runs
  `cargo test -p rtmsync --features linked`, which switches `rtmsync` to the git2 backend that
  Android and iOS builds use.
  - It covers the local operations, the in-memory rebase and the repair after a stopped sync, not
    the network transports: the feature builds libgit2 without HTTPS and SSH.
  - It runs on Linux only; the Windows and macOS jobs skip it.
  - It needs no apt package: libgit2 builds from the crate's sources with the runner's C compiler,
    and zlib is found on the system or built from its crate. A system library that this build
    starts to need goes into the apt step and the dev shell, as the native-dependency rule in
    `AGENTS.md` says.
  - A second step runs `cargo test -p rtmapp --features linked clone_tests`, which sets
    repositories up from local remotes through the app's dialog. It names the tests because the
    app's other tests are not known to pass on this backend; a module under another name would
    run nothing and still pass.
  - The first run on a runner compiles libgit2 before the build cache holds it.
- **PR title and issue links (RTM-219):** `pr-title.yml` (job `validate`) runs when a pull request
  against `main` or `releases/**` is opened, edited, pushed to or reopened.
  - When the title lacks ` -- RTM-NN` and the branch name carries a key (`issues/RTM-27/foo`), it
    appends the key to the title. Then it checks the title: a conventional-commit type, one scope
    from the list under "Commit subjects" in `AGENTS.md`, and ` -- RTM-NN` at the end. The edit
    starts no new run and the check action reads only the event's old title, so after appending
    the key the job checks the new title in a step of its own, against the same lists (job-level
    `env` in `pr-title.yml`). That step also sets the labels the action sets for a title it
    checks: the type (`fix`, `feat`, ...), `breaking change` for a `!` title, and no other type.
  - GitHub does not render the `RTM-NN` autolink in titles, so the job also starts the
    description with `Issue: [RTM-NN](https://brcha.atlassian.net/browse/RTM-NN)`, the key taken
    from the title. It adds the line when missing, replaces it when the title's key changes, and
    changes nothing when it is already right, so there is never a second line; a line someone
    removes comes back on the next event. The rest of the description is kept as it is.
  - It uses the `pull_request` trigger with `pull-requests: write`. A fork's run gets a read-only
    token, so for forks the job does not append the key, add the description line or set the
    type label; the title check still runs and reports a key missing from the title.
    `pull_request_target` would give forks a write token, but it runs that token next to the
    fork's own title, branch and description text, for forks this repository does not get.
  - A `pull_request` run takes the workflow from the PR's merge commit. A PR against a branch
    whose `pr-title.yml` lacks the step (a release branch it has not reached) gets no line; an
    open PR gets it on its next event once its merge commit includes the step.
  - The reverse link, from the issue to the PR, comes from Jira Automation, so no Jira
    credentials go into the repository's secrets. The flow "Add pull requests to the issue's
    links" in the RTM space (Space settings → Automation) runs on "Pull request created" and
    sends a remote link to `/rest/api/3/issue/{{issue.key}}/remotelink`, so the PR shows in the
    issue's web links, which the issue view lists under Attachments, and not only in the
    Development panel. The link's `globalId` is the PR's URL, so a repeated request updates the
    link instead of adding one. A PR opened before the flow existed has no link, and when a PR's
    title later names another issue, the link stays on the first one until removed by hand.
    Marking the link resolved when the PR is merged or declined changes nothing in the issue
    view, so no flow does it; the Development panel shows the PR's state.
  - The flow authenticates with a Basic `Authorization` header built from the Atlassian email
    and an API token named "rtm automation: PR links", entered as a hidden header in its "Send
    web request" action. The token expires on 2027-11-21; tokens last at most a year. Before
    then, create a new token and paste the new header value into that hidden header. A failed
    request shows in the flow's audit log and in an email to its owner. Copying the flow does
    not copy the hidden header's value.
- **Nix cache:** `nix.yml`'s `build` job uses the public Cachix cache `rtm`
  (`cachix/cachix-action`, https://rtm.cachix.org) as a binary cache next to cache.nixos.org.
  - It downloads every derivation an earlier run built, on any branch, and pushes every
    derivation this run builds: the flake's checks (both packages built with the CI build profile,
    see [Nix Packaging](nix-packaging.md)), their `-deps` derivations, which hold the compiled
    dependencies (see "Two-stage build" there), and whatever else it builds. The packages users
    install are not built in CI, so the cache does not hold them. Paths that cache.nixos.org
    serves are not stored.
  - A run with unchanged inputs downloads both checks and compiles nothing; a change to the
    sources only downloads the `-deps` derivations and compiles the workspace crates.
  - Entries are keyed by derivation hash, so they always match the nixpkgs pin, crane and
    `Cargo.lock` of the run: after a bump the old entries are simply not asked for.
  - Pushing takes the repository secret `CACHIX_AUTH_TOKEN`, a write token for the `rtm` cache
    only, created in the cache's settings on cachix.org. Only pushes to `main` and pull requests
    from branches of this repository get it, and pushing a branch here takes write access. Fork
    pull requests get no secrets, so they only download; the action then logs "Pushing is
    disabled".
  - The free plan gives open-source caches 5 GB; when it is full, Cachix deletes the least
    recently used entries, which costs at most a cold build. One `Cargo.lock` state takes about
    400 MB of `-deps` outputs and 500 MB of unpacked crates (before Cachix's compression) per
    system.
  - Not the GitHub Actions cache: the repository's 10 GB there is already taken by the Rust
    caches, a Nix store is about 3 GiB per system, and a pull request's entries are invisible to
    `main` and other pull requests.
  - If the cache misbehaves, a failing substituter only makes the build slower: Nix builds what
    it cannot download. Bad entries can be deleted in the cache's dashboard; a leaked token is
    revoked there and replaced in the secret.
- **Website (RTM-89):** `site.yml` builds the site and checks its links with
  `scripts/site/check.sh`: Zola's check and build, the shape of `releases.json` (`jq`), then
  lychee over the built pages and `releases.json` offline, with the absolute `base_url` mapped to
  the built files, so broken templates, links, anchors and asset references fail. It is not a required check, so its trigger filters by `paths` (the site, its
  scripts, the workflow, `flake.lock`, and the screenshots and icons it copies); pull requests
  without site changes never see it. External links are checked only weekly and on manual
  dispatch (`check.sh --external`, with `GITHUB_TOKEN`), so a remote outage never blocks a merge.
  Zola, lychee and jq come from the pinned nixpkgs through `nix shell`, not the full dev shell.
  Publishing is not CI's job: Vercel's Git integration builds and deploys the site from
  `vercel.json` (RTM-90, see [the website](website.md)); its preview status on pull requests is not a
  required check.
- **Announcement (RTM-171):** `announce.yml` (named `Announce`) runs `scripts/announce.sh` for the
  release posts a change adds under `site/content/news/` (`git diff --diff-filter=A`, so editing a
  published post never announces it again).
  - On pull requests against `main` it only checks the text (`--check`) and reads no secrets.
  - On pushes to `main` it waits for the deployed post and posts to X through Buffer. On manual dispatch it does the same for a named version; that is a dry run
    unless `dry-run` is false.
  - It is not a required check, so its trigger filters by `paths`.
  - It has no `concurrency` group: a group keeps one waiting run and cancels older waiting ones,
    which could drop a release's announcement.
  - Buffer access: the repository secret `BUFFER_API_KEY` and the variable `BUFFER_CHANNEL_X`
    (RTM-168, RTM-169), passed only to the posting step. See
    "Announcement" in [Release Process](release-process.md).
- **Actions security (RTM-145):** every `uses:` names a full commit SHA, with the release it
  stands for as a comment (`actions/checkout@<sha> # v7.0.1`), so a moved or replaced tag cannot
  change what runs. The repository setting "Require actions to be pinned to a full-length commit
  SHA" enforces it: a workflow with a tag or branch reference fails.
  - Take each SHA from the action's own repository, never from a fork.
    `gh api repos/<owner>/<repo>/commits/<tag> --jq .sha` resolves an annotated tag to its commit.
  - To update an action, look up the new release's SHA and change both the SHA and the comment.
  - `dtolnay/rust-toolchain` has no releases, only branches named after toolchains. It is pinned
    to a commit of its `stable` branch. That branch's `toolchain` input defaults to `stable`; the
    workflows still pass `toolchain: stable`, so the choice shows next to the SHA.
  - Workflows from fork pull requests wait for the maintainer's approval ("Require approval for
    all external contributors"), not only those from first-time contributors.
- **Workflow token:** every workflow declares its `permissions`, `contents: read` unless a job
  needs more, so a change to the repository's default (read today) cannot widen them.
  - In `release.yml` only `version` and `publish` get `contents: write`: draft releases are
    visible only with write access (the release check in `version`), and `publish` creates the
    draft. Neither runs a build. The build jobs run dependencies' build scripts, and
    `actions/checkout` leaves the token in the git config, so they stay read-only.
  - The ruleset "Protect tags" covers every tag (`~ALL`) and restricts creating, moving and
    deleting tags. Its only bypass actor is the Repository admin role; workflow tokens are not
    in the bypass list. A job that builds or runs third-party code still never gets
    `contents: write`: draft releases and their assets are not covered by the ruleset.
  - `pr-title.yml`'s `pull-requests: write` and `claude-review.yml`'s `id-token: write` are
    described in their own entries.
- **Claude review (RTM-147):** `claude-review.yml` runs Anthropic's `claude-code-action` with the
  official `code-review` plugin. It reviews a pull request against `main` or `releases/**` and
  posts the findings as comments from `claude[bot]`.
  - It runs when a pull request is opened, reopened or marked ready for review, and again after
    every push to it. A newer push cancels a review that is still running.
  - Only pull requests from branches of this repository get a review. Pushing a branch here takes
    write access. Drafts and pull requests from forks are skipped; forks get no secrets anyway.
  - The plugin normally stops once Claude has commented on a pull request. The prompt overrides
    that, and tells it to report only issues its earlier comments have not raised. A later review
    that finds nothing new says so in one comment.
  - Each push costs a full review against the maintainer's subscription limits.
  - It only comments: it never pushes, approves or blocks. It is not a required check, so a
    failed or skipped review never holds up a merge.
  - The plugin checks the changes against `CLAUDE.md` files. The prompt tells it that rtm's are
    named `AGENTS.md`.
  - The plugin marketplace (`anthropics/claude-plugins-official`) is checked out at a pinned
    commit and passed to the action as a local path. The plugin's frontmatter grants the tools it
    may use, so the pin keeps an upstream change from widening them. To update it, change the
    commit SHA and its comment, as for an action.
  - Claude Code accepts the marketplace's own name only for copies fetched from Anthropic's
    GitHub organisation, and it rejects names that look official. The workflow therefore renames
    the local copy to `rtm-review`, and the plugin is installed as `code-review@rtm-review`.
  - The workflow token is read-only. The comments go out through the Claude GitHub App, which is
    installed on this repository only; the action gets the app's token in exchange for the run's
    OIDC token (`id-token: write`). Claude may only run the `gh` commands the plugin needs, which
    read the pull request and post the review. It may also start subagents (`Agent`, formerly
    `Task`): the plugin runs several review agents in parallel and then checks their findings.
    Without that tool it falls back to a quick single pass.
  - The action refuses to run while the workflow file differs from the copy on `main` ("Workflow
    validation failed"). So a pull request that changes `claude-review.yml` is not reviewed by
    it. The check still shows as passed, so its green status proves nothing for such a PR.
  - It authenticates with the repository secret `CLAUDE_CODE_OAUTH_TOKEN`, a token from the
    maintainer's Claude subscription. `claude setup-token` creates it, valid for one year. When
    it expires, the review fails until the secret is replaced.
  - To bill the Anthropic API instead, store an API key as `ANTHROPIC_API_KEY` and replace the
    `claude_code_oauth_token` input with `anthropic_api_key`.
