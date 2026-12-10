# Changelog

Each release's section opens with a summary of the release, followed by the changes generated with
git-cliff from the squash-merged pull requests of this release line.

## [26.3.1] - 2026-12-10

rtm 26.3.1 shows its version in both programs, and fixes menus in the desktop app that stayed open
after a keyboard pick. `rtmcli --version` prints the version, and the desktop app shows it in
**About**, in the menu at the left of the title bar: it is the version to give when you report a
problem. A menu or list in the desktop app now closes when an entry is picked with the keyboard,
as it does on a click.

### Changes

#### Features

- rtmcli: show the version with --version -- RTM-278 (#246)
- rtmapp: add an About dialog showing the version -- RTM-279 (#247)

#### Bug fixes

- rtmapp: close menus and lists when an entry is picked by keyboard -- RTM-284 (#255)

## [26.3.0] - 2026-11-25

rtm 26.3.0 archives done items, lets you edit an item's whole todo.txt line in the desktop app,
and keeps your files safe when a save goes wrong. It also includes every fix of 26.2.1.

- **Archive.** Done items move to the file's archive, `done.txt` next to `todo.txt` (or
  `work.done.txt` next to `work.txt`): from the desktop app's menu or automatically once they
  are a set number of days old, with `rtmcli archive`, or from an AI assistant through the MCP
  server. In a synced folder, the todo file and its archive are committed together.
- **Whole-line editing.** The desktop app's edit dialog holds the item's whole line, kept in step
  with the priority, date, recurrence, project and context fields, so a `+project` or `@context`
  can be typed anywhere in it. The list shows each line as written, with projects and contexts in
  place. Done items open read-only.
- **Desktop app.** Links in an item's text open in the browser, the start page offers New File
  and Load File while no file is open, and the sidebar lists only the projects and contexts that
  have active items. A click on one of two identical lines acts on that line, a failed save keeps
  your changes, and a config file that cannot be read is never overwritten.
- **Safer files.** The todo file and the app's config are replaced in one step, so a crash or a
  full disk never leaves them empty. `rtmcli add` refuses a todo file it cannot read and text
  with a line break. A symlinked todo file is refused, naming the file to open instead. Checking
  a Pijul repository no longer adds an untracked todo file to it.
- **Development.** CI caches the Rust and Nix builds, and the release tags are protected.

### Changes

#### Features

- rtmapp: open links in item text -- RTM-193 (#131)
- rtmapp: New File and Load File buttons on the empty page -- RTM-179 (#137)
- todotxt: refuse an item whose threshold date is after its due date -- RTM-214 (#181)
- todotxt: archive done items to the file's archive -- RTM-13 (#184)
- rtmsync: commit several files in one commit -- RTM-228 (#186)
- workspace: refuse symlinked todo files -- RTM-231 (#189)
- rtmcli: archive done items to the file's archive -- RTM-25 (#191)
- rtmapp: archive done items, automatically or from the menu -- RTM-22 (#193)
- rtmcli: name an archived item by its description in the commit message -- RTM-232 (#194)
- rtmmcp: archive done items from an MCP client -- RTM-229 (#199)
- rtmmcp: check the Claude Code and Grok logins before the MCP eval -- RTM-235 (#202)
- rtmapp: edit the whole todo.txt line and list items as written -- RTM-261 (#230)
- rtmapp: hide projects and contexts without active items -- RTM-271 (#238)

#### Bug fixes

- todotxt: calendar months and years in recurrence -- RTM-207 (#130)
- todotxt: move the threshold date with a recurring item -- RTM-177 (#138)
- todotxt: keep lines rtm cannot interpret -- RTM-203 (#141)
- todotxt: keep the line's layout when writing it back -- RTM-204 (#144)
- todotxt: read only YYYY-MM-DD words as dates -- RTM-205 (#147)
- todotxt: write a recurrence with its count -- RTM-206 (#150)
- todotxt: skip weekends in business-day recurrence -- RTM-208 (#153)
- rtmapp: show and save Windows paths without the \\?\ prefix -- RTM-217 (#156)
- rtmapp: start the app through Explorer after installing -- RTM-216 (#157)
- rtmapp: wait for a commit queued with the last sync on exit -- RTM-220 (#166)
- todotxt: recur items without a due date -- RTM-209 (#167)
- todotxt: keep the final newline when saving -- RTM-210 (#170)
- todotxt: read pri: as the priority only on done lines -- RTM-211 (#173)
- todotxt: read the head only at the start of the line -- RTM-212 (#176)
- rtmapp: decide future items by their threshold date -- RTM-222 (#185)
- todotxt: date filters read the threshold date -- RTM-230 (#195)
- site: keep older-line patches out of the latest release notice -- RTM-237 (#208)
- todotxt: read a completed item back from its line -- RTM-236 (#207)
- rtmcli: refuse to add to a todo file that cannot be read -- RTM-240 (#212)
- rtmapp: hold the archive while the edit dialog is open -- RTM-241 (#213)
- github: keep the PR description when reading it fails -- RTM-245 (#215)
- todotxt: replace the todo file and the config atomically on save -- RTM-244 (#218)
- rtmapp: keep the pending changes when a save fails -- RTM-242 (#214)
- rtmapp: never overwrite a config file that cannot be read -- RTM-243 (#216)
- rtmcli: refuse a line break in the text given to add -- RTM-246 (#219)
- github: check the PR title the workflow patched -- RTM-248 (#220)
- rtmapp: refuse edits whose line reads back as another item -- RTM-247 (#221)
- github: label a patched PR title and skip the title fix on forks -- RTM-260 (#222)
- rtmapp: act on the clicked one of two identical lines -- RTM-250 (#224)
- rtmapp: wait for the next archive only on files that can archive -- RTM-249 (#223)
- rtmapp: try a held write lock at most once per retry interval -- RTM-252 (#226)
- rtmsync: tell untracked Pijul files without adding them -- RTM-263 (#229)
- release: check every version target before writing any -- RTM-257 (#234)
- rtmapp: show the calendar at chrono's date limits -- RTM-256 (#233)

#### Refactoring

- workspace: keep only comments that give a reason -- RTM-223 (#179)
- todotxt: stop resolving symlinks in archive_path() -- RTM-234 (#201)
- rtmsync: share the repository check among the frontends -- RTM-253 (#227)
- release: run each package check from one place -- RTM-255 (#232)
- rtmapp: keep one file display name and one VCS label -- RTM-258 (#235)

#### Documentation

- site: website post for 26.2.0 -- RTM-157 (#124)
- workspace: track RTM issues in Jira -- RTM-191 (#125)
- github: describe the Jira Automation flows that link pull requests -- RTM-221 (#192)
- github: document only the flow that adds pull request links -- RTM-221 (#196)
- site: website post for 26.1.1 -- RTM-200 (#206)
- release: mark the Jira version released after each release -- RTM-238 (#209)
- site: website post for 26.2.1 -- RTM-202 (#210)
- github: describe the tag ruleset -- RTM-262 (#228)
- nix: remove the Cachix instructions for Nix users -- RTM-272 (#239)

#### Build

- workspace: update the dependencies for 26.3.0 -- RTM-239 (#217)

#### CI

- github: fall back to a mirror outside ubuntu.com for apt -- RTM-213 (#132)
- github: link each pull request description to its Jira issue -- RTM-219 (#158)
- github: update claude-code-action and the review plugin pin -- RTM-239 (#211)
- release: give the write token only to the version and publish jobs -- RTM-251 (#225)
- github: cache Cargo build output in the Rust workflow -- RTM-254 (#231)
- nix: cache the Nix builds -- RTM-264 (#236)
- nix: build and test the Nix packages without LTO in CI -- RTM-270 (#237)

#### Tests

- todotxt: specification test suite -- RTM-196 (#126)
- rtmapp: stop the exit tests assuming git finishes in time -- RTM-218 (#163)
- rtmapp: keep the re-read after a completion for pri: tags -- RTM-225 (#203)

#### Other

- workspace: remove the leftover references to the former Tauri app -- RTM-224 (#187)
- workspace: remove the stale .idea files -- RTM-233 (#200)

