# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.14](https://github.com/skarab42/kerm/compare/v0.1.13...v0.1.14) - 2026-12-31

### Added

- *(tui)* add dimmed backdrop scrim behind centered modals ([#346](https://github.com/skarab42/kerm/pull/346))

## [0.1.13](https://github.com/skarab42/kerm/compare/v0.1.12...v0.1.13) - 2026-12-31

### Added

- *(chat)* code block line numbers, per-block copy, and special kChat post cards ([#344](https://github.com/skarab42/kerm/pull/344))
- *(chat)* composer Markdown formatting shortcuts and docked Live Markdown Preview ([#339](https://github.com/skarab42/kerm/pull/339))
- *(chat)* Post Edit History modal (E) and one-click version restore ([#336](https://github.com/skarab42/kerm/pull/336))
- *(chat)* Move Thread (W) to another channel and render WRANGLER system posts ([#335](https://github.com/skarab42/kerm/pull/335))
- *(chat)* Forward Post (Shift+F) with channel/DM picker and private-channel restriction banner ([#333](https://github.com/skarab42/kerm/pull/333))
- *(platform)* support DEC Mode 2031 automatic dark/light theme switching ([#331](https://github.com/skarab42/kerm/pull/331))
- *(platform)* overhaul built-in theme catalog with dark/light parity and WCAG AA contrast ([#293](https://github.com/skarab42/kerm/pull/293))
- *(platform)* tonal surface elevation tokens and frameless UI chrome ([#284](https://github.com/skarab42/kerm/pull/284))

### Fixed

- *(chat)* avoid HTTP 422 on empty /browse channel queries ([#291](https://github.com/skarab42/kerm/pull/291))

### Other

- fix zbus CVE, promote keymap engine to kerm-app, and add sidebar drop helpers ([#342](https://github.com/skarab42/kerm/pull/342))
- *(tui)* unify keybinding presets (default / vim) and centralize chord routing ([#341](https://github.com/skarab42/kerm/pull/341))
- *(tui)* replace keybinds crate with native lossless key & chord matcher ([#340](https://github.com/skarab42/kerm/pull/340))
- *(platform)* migrate terminal backend from crossterm to termina ([#330](https://github.com/skarab42/kerm/pull/330))
- *(chat-core)* 4-layer hygiene pass for notify, sidebar, priority, and xtask RPC ([#290](https://github.com/skarab42/kerm/pull/290))

## [0.1.12](https://github.com/skarab42/kerm/compare/v0.1.11...v0.1.12) - 2026-12-27

### Added

- *(chat)* dynamic modal footer keycaps and interactive sidebar Move/Reorder mode ([#277](https://github.com/skarab42/kerm/pull/277))
- *(platform)* support Kitty keyboard protocol, Mode 2027, and OSC 9;4 progress bar ([#273](https://github.com/skarab42/kerm/pull/273))
- *(platform)* support NO_MOTION / REDUCED_MOTION accessibility mode ([#271](https://github.com/skarab42/kerm/pull/271))
- *(chat)* persist message priority in drafts and scheduled posts ([#266](https://github.com/skarab42/kerm/pull/266))
- *(chat)* message priority (Important/Urgent), acknowledgements, and persistent notifications ([#264](https://github.com/skarab42/kerm/pull/264))
- *(chat)* Channel Info & Members panel (Ctrl+Alt+I) ([#258](https://github.com/skarab42/kerm/pull/258))
- *(chat)* group messages, GM search, hide/close DM/GM, and convert GM to private channel ([#255](https://github.com/skarab42/kerm/pull/255))
- *(chat)* channel lifecycle — create, browse & public preview mode, edit, archive/unarchive, Public<->Private ([#254](https://github.com/skarab42/kerm/pull/254))
- *(chat)* advanced search — infinite pagination, File Search, operator autocomplete, and Recent Mentions ([#252](https://github.com/skarab42/kerm/pull/252))
- *(studio)* add offline mock servers, studio/ media pipeline, and cross-platform xtask studio runner ([#251](https://github.com/skarab42/kerm/pull/251))
- *(chat)* contextual sidebar help bar and keyboard Actions modal ([#243](https://github.com/skarab42/kerm/pull/243))
- *(chat)* manage sidebar categories from the TUI (CRUD, reorder, move, favorites, mark read, UNREADS, sort) ([#236](https://github.com/skarab42/kerm/pull/236))

### Fixed

- *(chat)* route clipboard copy by environment (local vs SSH) ([#270](https://github.com/skarab42/kerm/pull/270))
- *(chat)* resume Tokio clock before loopback HTTP in user_updated batch test ([#269](https://github.com/skarab42/kerm/pull/269))
- *(chat)* handle real kChat response payload on batch PUT update_channel_categories ([#242](https://github.com/skarab42/kerm/pull/242))

### Other

- *(kerm-app)* promote reduced-motion, current_unix_ms, and CLI update helpers to Layer 1 ([#274](https://github.com/skarab42/kerm/pull/274))
- *(chat)* share loopback HTTP test harness and Pusher channel-event helpers ([#261](https://github.com/skarab42/kerm/pull/261))
- *(chat)* headless-core hygiene, bounded text preview, boxed FileInfo, and workspace path-log privacy ([#256](https://github.com/skarab42/kerm/pull/256))
- *(core)* promote highlight range matching to kerm-app and EndpointOverrides to kerm-chat-core ([#253](https://github.com/skarab42/kerm/pull/253))
- *(platform)* make LocaleGuard fail-fast on re-entrancy and add nextest timeout ([#238](https://github.com/skarab42/kerm/pull/238))

## [0.1.11](https://github.com/skarab42/kerm/compare/v0.1.10...v0.1.11) - 2026-12-24

### Added

- *(chat)* clamp sidebar navigation at boundaries and paginate long sections ("Show more") ([#232](https://github.com/skarab42/kerm/pull/232))
- *(chat)* voice messages — inline automatic transcription and audio playback ([#229](https://github.com/skarab42/kerm/pull/229))
- *(chat)* syntax-highlighted code preview, copy content (y), and WebP support ([#226](https://github.com/skarab42/kerm/pull/226))
- *(chat)* pin/unpin posts (P, /pin) and channel Pinned Posts view (/pins, Alt+p) ([#225](https://github.com/skarab42/kerm/pull/225))
- *(chat)* core keyboard shortcuts parity ([#224](https://github.com/skarab42/kerm/pull/224))
- *(chat)* composer & Markdown parity (MaxPostSize, @all confirm, ~channel, / hints, @/#/~ highlighting) ([#222](https://github.com/skarab42/kerm/pull/222))

### Fixed

- *(chat)* render active toast/banner above modal overlays ([#233](https://github.com/skarab42/kerm/pull/233))
- *(meet)* support mouse selection in device pickers and add i18n parity tests
- *(chat)* flush realtime Lagged on heartbeat, batch user refreshes, and bound ThreadSession
- *(security)* sanitize CommonMark character references in markdown

### Other

- promote UI-agnostic foundations and chat domain logic to core crates ([#234](https://github.com/skarab42/kerm/pull/234))
- *(chat)* use paused Tokio time in runtime tests and cover sync invariants
- *(chat)* centralize /status parser, system emojis, and category update builder

## [0.1.10](https://github.com/skarab42/kerm/compare/v0.1.9...v0.1.10) - 2026-12-20

### Added

- *(chat)* post actions — mark unread (U), copy permalink (K), and copy post ID (I) ([#221](https://github.com/skarab42/kerm/pull/221))
- *(chat)* complete reconnect resync (deleted_posts) and HTTP retry/backoff on 429/5xx ([#220](https://github.com/skarab42/kerm/pull/220))
- *(chat)* classify system ephemeral authors and render localized SYSTEM badge ([#201](https://github.com/skarab42/kerm/pull/201))
- *(chat)* add message reminders (m action and /reminders modal) ([#200](https://github.com/skarab42/kerm/pull/200))
- *(chat)* show ephemeral help-bar hints and guard unread divider ([#198](https://github.com/skarab42/kerm/pull/198))
- *(chat)* render inline ephemeral posts and handle Pusher ephemeral_message ([#196](https://github.com/skarab42/kerm/pull/196))

### Fixed

- *(chat)* resolve 16 kChat parity bugs across real-time, sidebar, DMs, threads, and notifications ([#202](https://github.com/skarab42/kerm/pull/202))
- *(workspace)* resolve all 34 findings from broad code audit ([#194](https://github.com/skarab42/kerm/pull/194))

### Other

- *(infra)* fix parallel test flakes and adopt cargo-nextest ([#219](https://github.com/skarab42/kerm/pull/219))

## [0.1.9](https://github.com/skarab42/kerm/compare/v0.1.8...v0.1.9) - 2026-12-19

### Added

- *(chat)* support slash commands in thread composer ([#189](https://github.com/skarab42/kerm/pull/189))
- *(chat)* support native and custom kChat slash commands ([#188](https://github.com/skarab42/kerm/pull/188))
- *(chat)* scheduled messages and dedicated Drafts / Scheduled panel ([#180](https://github.com/skarab42/kerm/pull/180))
- *(chat)* per-channel notification preferences panel ([#176](https://github.com/skarab42/kerm/pull/176))
- *(chat)* handle wide content and Markdown tables with inline horizontal scrollbars ([#174](https://github.com/skarab42/kerm/pull/174))
- *(keymap)* named custom keymaps, full scaffold, and /keymap update ([#172](https://github.com/skarab42/kerm/pull/172))
- *(chat)* clickable OSC 8 hyperlinks, compact Markdown links & underscore URL fix ([#171](https://github.com/skarab42/kerm/pull/171))
- *(chat)* interactive post items picker and media preview gallery navigation ([#166](https://github.com/skarab42/kerm/pull/166))

### Fixed

- *(chat)* resolve code-audit findings for scheduled messages & Drafts panel ([#181](https://github.com/skarab42/kerm/pull/181))

### Other

- isolate workspace tests from host env, filesystem, stdout, and leaked threads ([#177](https://github.com/skarab42/kerm/pull/177))
- finalize ADR-0002 separation of concerns across core, app, tui, chat-core, and chat-rt ([#173](https://github.com/skarab42/kerm/pull/173))
- *(repo)* eliminate jscpd clones and purge expired ecdsa advisory ([#170](https://github.com/skarab42/kerm/pull/170))

## [0.1.8](https://github.com/skarab42/kerm/compare/v0.1.7...v0.1.8) - 2026-12-17

### Added

- *(chat)* add direct pane and composer focus shortcuts ([#163](https://github.com/skarab42/kerm/pull/163))

### Fixed

- *(chat)* fix Markdown rendering quirks, link/slug corruption & theme styling ([#160](https://github.com/skarab42/kerm/pull/160))

### Other

- isolate runtime and startup tests from host hardware, files, and network
- *(workspace)* extract kerm-app and kerm-chat-core crates

## [0.1.7](https://github.com/skarab42/kerm/compare/v0.1.6...v0.1.7) - 2026-12-15

### Added

- *(chat)* add dedicated Threads view (All / Unread) ([#29](https://github.com/skarab42/kerm/pull/29)) ([#153](https://github.com/skarab42/kerm/pull/153))
- *(chat,meet)* add authenticated /meet bridge, 10-digit meeting codes, and profile auto-nick ([#148](https://github.com/skarab42/kerm/pull/148))
- *(core,chat)* add OS keyring backend for SecretStore and /logout ([#144](https://github.com/skarab42/kerm/pull/144))

### Fixed

- *(chat)* count only root messages and mentions for CRT channel unreads ([#151](https://github.com/skarab42/kerm/pull/151))

## [0.1.6](https://github.com/skarab42/kerm/compare/v0.1.5...v0.1.6) - 2026-12-13

### Added

- *(update)* add SHA-256-verified self-updater (/update, --update, What's New modal) ([#141](https://github.com/skarab42/kerm/pull/141))

## [0.1.5](https://github.com/skarab42/kerm/compare/v0.1.4...v0.1.5) - 2026-12-13

### Added

- *(theme)* load custom user .toml themes from <config_dir>/kerm/themes/ ([#140](https://github.com/skarab42/kerm/pull/140))
- *(keymap)* offload keymap I/O to spawn_blocking and render dynamic picker footers ([#138](https://github.com/skarab42/kerm/pull/138))
- *(keymap)* configurable keybindings, presets (default/vim/vscode), and /keymap command ([#137](https://github.com/skarab42/kerm/pull/137))
- *(chat)* new DM creation, user search, and /msg picker ([#134](https://github.com/skarab42/kerm/pull/134))
- *(chat)* inline @mention and :emoji: autocomplete in composer ([#133](https://github.com/skarab42/kerm/pull/133))
- *(meet)* terminal & OS notifications, focus tracking, and shared /notify modal ([#132](https://github.com/skarab42/kerm/pull/132))
- *(chat)* terminal & OS notifications, focus tracking, and focus-aware read receipts ([#130](https://github.com/skarab42/kerm/pull/130))

## [0.1.4](https://github.com/skarab42/kerm/compare/v0.1.3...v0.1.4) - 2026-12-13

### Fixed

- *(tui)* use per-instant IANA local timezone offsets via jiff ([#128](https://github.com/skarab42/kerm/pull/128))
- *(chat)* show confirmed thread reply after returning to its workspace ([#127](https://github.com/skarab42/kerm/pull/127))
- *(chat)* make thread-composer focus test independent of NO_COLOR ([#126](https://github.com/skarab42/kerm/pull/126))
- *(chat)* keep French locale register consistent (tu vs vous) ([#125](https://github.com/skarab42/kerm/pull/125))
- *(chat)* render Markdown alerts in the selected monochrome theme ([#123](https://github.com/skarab42/kerm/pull/123))
- *(chat)* keep closed thread unread when first load arrives late ([#122](https://github.com/skarab42/kerm/pull/122))
- *(chat)* honor GIF frame disposal and per-frame durations in previews ([#120](https://github.com/skarab42/kerm/pull/120))
- *(chat)* paginate older thread pages when jumping to replies outside latest page ([#119](https://github.com/skarab42/kerm/pull/119))
- *(chat)* apply realtime post edits and deletions to older loaded history ([#118](https://github.com/skarab42/kerm/pull/118))
- *(chat)* prevent download saves from overwriting existing files ([#117](https://github.com/skarab42/kerm/pull/117))
- *(chat)* serialize bookmark toggles and fence stale rollback failures ([#116](https://github.com/skarab42/kerm/pull/116))
- *(chat)* catch up active channel posts after first realtime subscription ([#115](https://github.com/skarab42/kerm/pull/115))
- *(chat)* make failed draft deletions retryable from sidebar ([#114](https://github.com/skarab42/kerm/pull/114))
- *(chat)* isolate composer input history between accounts ([#113](https://github.com/skarab42/kerm/pull/113))
- *(chat)* keep session signed in after operation-specific HTTP 403 ([#111](https://github.com/skarab42/kerm/pull/111))
- *(chat)* preserve thread replies, attachments, and drafts until send succeeds ([#110](https://github.com/skarab42/kerm/pull/110))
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
