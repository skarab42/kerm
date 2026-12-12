# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.4](https://github.com/skarab42/kerm/compare/v0.1.3...v0.1.4) - 2026-12-12

### Fixed

- *(tui)* return fallible error when terminal initialization fails ([#103](https://github.com/skarab42/kerm/pull/103))
- *(config)* preserve shared UI preferences when saving service settings ([#102](https://github.com/skarab42/kerm/pull/102))
- *(tui)* preserve legitimate Unicode when pasting into Chat and Meet ([#99](https://github.com/skarab42/kerm/pull/99))

## [0.1.3](https://github.com/skarab42/kerm/compare/v0.1.2...v0.1.3) - 2026-12-12

### Fixed

- *(core)* install rustls crypto provider across chat and meet ([#95](https://github.com/skarab42/kerm/pull/95))
- *(chat)* persist draft writes in order ([#88](https://github.com/skarab42/kerm/pull/88))
- *(chat)* preserve the active workspace when switching fails ([#86](https://github.com/skarab42/kerm/pull/86))

## [0.1.2](https://github.com/skarab42/kerm/compare/v0.1.1...v0.1.2) - 2026-12-12

### Added

- *(chat)* add global workspace search and saved/flagged posts modal ([#49](https://github.com/skarab42/kerm/pull/49))
- *(tui)* unify in-memory fuzzy search on nucleo-matcher ([#47](https://github.com/skarab42/kerm/pull/47))
- *(chat)* render unread separator line in channel stream ([#46](https://github.com/skarab42/kerm/pull/46))
- *(chat)* sync composer drafts with kChat and add sidebar DRAFTS section ([#45](https://github.com/skarab42/kerm/pull/45))
- *(chat)* add /mute, /unmute commands and sidebar m toggle for channels and categories ([#42](https://github.com/skarab42/kerm/pull/42))
- *(chat)* render custom sidebar categories and muted channels section ([#40](https://github.com/skarab42/kerm/pull/40))
- *(chat)* add message yank (y) and persistent /mouse toggle with shared kerm-tui clipboard ([#37](https://github.com/skarab42/kerm/pull/37))
- *(chat)* add in-app jump-to-post navigation and bidirectional paging ([#21](https://github.com/skarab42/kerm/pull/21))
- *(chat)* render internal kChat permalink preview cards ([#18](https://github.com/skarab42/kerm/pull/18))

### Fixed

- *(tui)* unify emoji formatting, Unicode width hygiene, and modal frame fixes ([#50](https://github.com/skarab42/kerm/pull/50))
- *(chat)* preserve single newlines as line breaks in chat markdown ([#22](https://github.com/skarab42/kerm/pull/22))

## [0.1.1](https://github.com/skarab42/kerm/compare/v0.1.0...v0.1.1) - 2026-12-11

### Fixed

- *(chat)* display webhook and bot post authors with BOT badge ([#14](https://github.com/skarab42/kerm/pull/14))
- *(chat)* render webhook props.attachments cards and media previews ([#12](https://github.com/skarab42/kerm/pull/12))
