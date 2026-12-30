# Rusty Todo Manager

[![Rust](https://github.com/brcha/rtm/actions/workflows/rust.yml/badge.svg?branch=main)](https://github.com/brcha/rtm/actions/workflows/rust.yml?query=branch%3Amain)
[![Nix](https://github.com/brcha/rtm/actions/workflows/nix.yml/badge.svg?branch=main)](https://github.com/brcha/rtm/actions/workflows/nix.yml?query=branch%3Amain)
[![Site](https://github.com/brcha/rtm/actions/workflows/site.yml/badge.svg?branch=main)](https://github.com/brcha/rtm/actions/workflows/site.yml?query=branch%3Amain)
[![Latest release](https://img.shields.io/github/v/release/brcha/rtm)](https://github.com/brcha/rtm/releases)
[![License](https://img.shields.io/github/license/brcha/rtm)](LICENSE)
[![Downloads](https://img.shields.io/github/downloads/brcha/rtm/total)](https://github.com/brcha/rtm/releases)
[![Dependency status](https://deps.rs/repo/github/brcha/rtm/status.svg)](https://deps.rs/repo/github/brcha/rtm)
[![Built with Nix](https://img.shields.io/badge/built%20with-Nix-5277C3?logo=nixos&logoColor=white)](INSTALL.md#nix-and-nixos)
[![Website](https://img.shields.io/website?url=https%3A%2F%2Frtm.brcha.com)](https://rtm.brcha.com)

A [Todo.txt](https://github.com/todotxt/todo.txt) manager written in Rust: a desktop app (`rtmapp`)
and a command-line program (`rtmcli`) for GNU/Linux, macOS and Windows.

Website: <https://rtm.brcha.com>

- Several todo.txt files open in tabs
- Filtering by projects and contexts
- Sub-items at any depth
- Archiving of done items into `done.txt`
- Sync through Git or Pijul
- An MCP server for AI assistants

<img src="screenshot_gui.png" alt="rtmapp, light theme, showing two files in tabs and the projects and contexts sidebar" title="RTM GUI, light theme" width="49%"> <img src="screenshot_gui_dark.png" alt="rtmapp, dark theme, editing an item's whole line in the edit dialog" title="RTM GUI, dark theme, edit dialog" width="49%">

![screenshot_cli](screenshot_cli.png "RTM CLI")

## Documentation

- [Installing and updating](INSTALL.md)
- [Using rtm with AI assistants (MCP)](MCP.md)
- `rtmcli --help` lists the commands.

## Syncing through Git or Pijul

Commit your todo.txt to a Git or Pijul repository and rtm syncs it: `rtmcli` pulls before every
command and commits and pushes every change, and the desktop app commits every change and syncs in
the background. rtm uses your own `git` or `pijul` and leaves conflicts for you to resolve, though
the app can instead discard your local commits. Turn syncing off with `--no-sync` or in the app's
**Settings**.

## Reporting problems and requests

Open an [issue](https://github.com/brcha/rtm/issues);
[Report a problem](https://rtm.brcha.com/report/) shows what to include.

## General plan

- [x] CLI and desktop app
- [x] Sync through Git or Pijul
- [x] MCP server
- [ ] Mobile app (Android first)
- [x] Sub-items
- [ ] Comments on items

## License

[MIT](https://brcha.mit-license.org/@2023)
